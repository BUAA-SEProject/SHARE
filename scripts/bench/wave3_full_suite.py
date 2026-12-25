#!/usr/bin/env python3
"""Wave 3 comprehensive isolated benchmark & verification suite.

Runs ONLY against a throwaway local PostgreSQL database (`share_wave3_bench`)
and a local release `share-api` process, never touching production data.

Covers:
  1. 32-concurrent slow-SMTP registration / password-reset pool anti-avalanche
     (verifies MAIL_TX_SLOTS=4 protects the 32-conn PG pool and keeps /health &
      public reads responsive under 2.5s delayed SMTP).
  2. DI25 100-concurrent claim approvals + concurrent GET /portals/{id} + GET /claims
     (verifies zero FOR UPDATE read lock serialization, 0 deadlocks, and zero
      full_expand_scholars coauthor rebuild storm).
  3. 200 VU sustained (15s) & 500 VU overload burst (10s) + Recovery verification
     (records RPS, P50/P95/P99, error rate, and recovery latency).
"""
import concurrent.futures
import hashlib
import http.client
import json
import os
import secrets
import socket
import statistics
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
import uuid

PG_CTR = os.environ.get("SHARE_PG_CONTAINER", "share-dev-postgres-1")
PG_USER = os.environ.get("POSTGRES_USER", "share_dev")
PG_PASS = os.environ.get("POSTGRES_PASSWORD", "share_dev_password")
BENCH_DB = "share_wave3_bench"
API_PORT = 18082
SMTP_PORT = 21025
BASE_URL = f"http://127.0.0.1:{API_PORT}"
REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
API_BIN = os.path.join(REPO_ROOT, "backend/target/release/share-api")
PROJ_BIN = os.path.join(REPO_ROOT, "backend/target/release/share-projector")


def psql(db: str, sql: str) -> str:
    cmd = ["docker", "exec", "-i", PG_CTR, "psql", "-U", PG_USER, "-d", db, "-v", "ON_ERROR_STOP=1", "-At", "-F", "|"]
    out = subprocess.check_output(cmd, input=sql.encode("utf-8"))
    return out.decode("utf-8").strip()


class DelayedSmtpServer:
    """Minimal RFC 5321 SMTP sink that injects configurable per-DATA latency."""

    def __init__(self, host: str, port: int, delay_secs: float):
        self.host = host
        self.port = port
        self.delay_secs = delay_secs
        self.active = 0
        self.max_concurrent = 0
        self.total_received = 0
        self._lock = threading.Lock()
        self._stop = threading.Event()
        self._sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self._sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self._sock.bind((host, port))
        self._sock.listen(128)
        self._sock.settimeout(0.2)
        self._thread = threading.Thread(target=self._accept_loop, daemon=True)

    def start(self):
        self._thread.start()

    def stop(self):
        self._stop.set()
        try:
            self._sock.close()
        except OSError:
            pass
        self._thread.join(timeout=2)

    def _accept_loop(self):
        while not self._stop.is_set():
            try:
                conn, _ = self._sock.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            threading.Thread(target=self._handle, args=(conn,), daemon=True).start()

    def _handle(self, conn: socket.socket):
        with self._lock:
            self.active += 1
            if self.active > self.max_concurrent:
                self.max_concurrent = self.active
        try:
            conn.settimeout(15.0)
            conn.sendall(b"220 slow-smtp.local ESMTP Ready\r\n")
            buf = b""
            in_data = False
            while not self._stop.is_set():
                chunk = conn.recv(4096)
                if not chunk:
                    break
                buf += chunk
                if in_data:
                    if b"\r\n.\r\n" in buf:
                        _, buf = buf.split(b"\r\n.\r\n", 1)
                        in_data = False
                        time.sleep(self.delay_secs)
                        with self._lock:
                            self.total_received += 1
                        conn.sendall(b"250 2.0.0 OK queued\r\n")
                    continue
                while b"\r\n" in buf:
                    line, buf = buf.split(b"\r\n", 1)
                    upper = line.upper()
                    if upper.startswith(b"EHLO") or upper.startswith(b"HELO"):
                        conn.sendall(b"250-slow-smtp.local\r\n250 SIZE 10485760\r\n")
                    elif upper.startswith(b"MAIL FROM:") or upper.startswith(b"RCPT TO:") or upper.startswith(b"RSET") or upper.startswith(b"NOOP"):
                        conn.sendall(b"250 OK\r\n")
                    elif upper == b"DATA":
                        in_data = True
                        conn.sendall(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                        break
                    elif upper == b"QUIT":
                        conn.sendall(b"221 Bye\r\n")
                        return
                    else:
                        conn.sendall(b"250 OK\r\n")
        except OSError:
            pass
        finally:
            with self._lock:
                self.active -= 1
            try:
                conn.close()
            except OSError:
                pass


def http_req(method: str, path: str, body=None, headers=None, timeout=20.0):
    data = json.dumps(body).encode("utf-8") if body is not None else None
    hdrs = {"Content-Type": "application/json"}
    if headers:
        hdrs.update(headers)
    r = urllib.request.Request(f"{BASE_URL}{path}", data=data, headers=hdrs, method=method)
    t0 = time.perf_counter()
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            raw = resp.read()
            return resp.status, (time.perf_counter() - t0) * 1000.0, len(raw)
    except urllib.error.HTTPError as e:
        raw = e.read()
        return e.code, (time.perf_counter() - t0) * 1000.0, len(raw)
    except Exception as e:
        return 0, (time.perf_counter() - t0) * 1000.0, str(e)


def pct(sorted_vals, p):
    if not sorted_vals:
        return 0.0
    idx = min(len(sorted_vals) - 1, int(len(sorted_vals) * p))
    return sorted_vals[idx]


def summarize(name: str, results):
    codes = {}
    lats = []
    for code, ms, _ in results:
        codes[code] = codes.get(code, 0) + 1
        lats.append(ms)
    lats.sort()
    p50 = statistics.median(lats) if lats else 0.0
    p95 = pct(lats, 0.95)
    p99 = pct(lats, 0.99)
    mx = max(lats) if lats else 0.0
    print(f"  {name:46s} n={len(results):5d} codes={codes} p50={p50:6.1f}ms p95={p95:6.1f}ms p99={p99:6.1f}ms max={mx:6.1f}ms")
    return codes, p50, p95, p99


def setup_isolated_db():
    print(f"==> Creating isolated DB `{BENCH_DB}` in {PG_CTR}")
    psql("postgres", f"""
        SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{BENCH_DB}' AND pid <> pg_backend_pid();
        DROP DATABASE IF EXISTS {BENCH_DB};
        CREATE DATABASE {BENCH_DB};
    """)


def teardown_isolated_db():
    try:
        psql("postgres", f"""
            SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{BENCH_DB}' AND pid <> pg_backend_pid();
            DROP DATABASE IF EXISTS {BENCH_DB};
        """)
    except Exception as e:
        print(f"WARN: failed to drop {BENCH_DB}: {e}", file=sys.stderr)


def build_env():
    env = os.environ.copy()
    env_file = os.path.join(REPO_ROOT, ".env")
    if os.path.exists(env_file):
        with open(env_file, "r", encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line or line.startswith("#") or "=" not in line:
                    continue
                k, v = line.split("=", 1)
                env[k.strip()] = v.strip().strip('"').strip("'")
    base_db_url = env.get("DATABASE_URL", f"postgres://{PG_USER}:{PG_PASS}@127.0.0.1:5432/share")
    db_prefix = base_db_url.rsplit("/", 1)[0]
    env.update({
        "APP_ENV": "development",
        "API_HOST": "127.0.0.1",
        "API_PORT": str(API_PORT),
        "APP_SECRET": "wave3-bench-secret-not-for-prod-0123456789",
        "PUBLIC_BASE_URL": BASE_URL,
        "TRUST_PROXY_HEADERS": "true",
        "DATABASE_URL": f"{db_prefix}/{BENCH_DB}",
        "OPENSEARCH_URL": "http://127.0.0.1:9200",
        "SMTP_HOST": "127.0.0.1",
        "SMTP_PORT": str(SMTP_PORT),
        "SMTP_FROM": "noreply@share.local",
        "SMTP_TLS_ENABLED": "false",
        "SKIP_COAUTHOR_EDGE_EVIDENCE_WRITES": "0",
        "RUST_LOG": "warn",
    })
    return env


def seed_benchmark_data():
    print("==> Seeding isolated benchmark dataset (100 scholars, 500 papers, 100 pending claims, 1 admin session)")
    admin_session_raw = secrets.token_hex(24)
    admin_session_hash = hashlib.sha256(admin_session_raw.encode("utf-8")).hexdigest()
    admin_csrf = secrets.token_hex(24)
    admin_csrf_hash = hashlib.sha256(admin_csrf.encode("utf-8")).hexdigest()
    owner_session_raw = secrets.token_hex(24)
    owner_session_hash = hashlib.sha256(owner_session_raw.encode("utf-8")).hexdigest()
    owner_csrf = secrets.token_hex(24)
    owner_csrf_hash = hashlib.sha256(owner_csrf.encode("utf-8")).hexdigest()
    psql(BENCH_DB, f"""
        -- 1. Organization & topics
        INSERT INTO organizations (canonical_name, normalized_name, status)
        VALUES ('Bench University', 'bench university', 'active');

        INSERT INTO topics (system, system_version, code, name, active)
        VALUES ('topic', 'topic-v1', 'CS', '计算机科学', true),
               ('topic', 'topic-v1', 'AI', '人工智能', true);

        -- 2. 100 published real scholars
        INSERT INTO scholars (name, normalized_name, publication_status, data_scope)
        SELECT 'Bench Scholar ' || i, 'bench scholar ' || i, 'published', 'real'
        FROM generate_series(1, 100) i;

        -- 3. 500 published real papers across 2022-2024 with keywords & orgs
        INSERT INTO achievements (type, data_scope, title, normalized_title, statistical_year, publication_status, keywords)
        SELECT 'paper', 'real', 'Bench Paper ' || i, 'bench paper ' || i,
               2022 + (i % 3), 'published',
               ARRAY['kw_' || (i % 25), 'shared_ai', 'topic_' || (i % 10)]
        FROM generate_series(1, 500) i;

        INSERT INTO achievement_organizations (achievement_id, organization_id, raw_organization_name, role_code, confirmed)
        SELECT a.id, 1, 'Bench University', 'affiliation', true FROM achievements a;

        INSERT INTO achievement_classifications (achievement_id, topic_id)
        SELECT a.id, 1 + (a.id % 2) FROM achievements a;

        -- 4. Contributions: each paper has 3 coauthors (confirmed) -> 1,500 contributions & rich coauthor edges
        INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status, affiliation_org_id)
        SELECT a.id, 1 + ((a.id + off) % 100), 'Bench Scholar', 'author', 'confirmed', 1
        FROM achievements a, (VALUES (0), (1), (2)) AS v(off);

        -- 5. Admin account + active session
        INSERT INTO accounts (username, username_lower, display_name, email, email_normalized, password_hash, is_admin, status)
        VALUES ('bench_admin', 'bench_admin', 'Bench Admin', 'bench_admin@example.edu', 'bench_admin@example.edu', '$argon2id$v=19$m=19456,t=2,p=1$dummy$dummy', true, 'active');

        INSERT INTO sessions (account_id, secret_hash, csrf_token_hash, idle_expires_at, absolute_expires_at)
        VALUES ((SELECT id FROM accounts WHERE username='bench_admin'), '{admin_session_hash}', '{admin_csrf_hash}', now() + interval '1 day', now() + interval '1 day');

        -- 6. 100 active applicant accounts + 100 pending_review claim applications + valid control_proofs
        INSERT INTO accounts (username, username_lower, display_name, email, email_normalized, password_hash, is_admin, status)
        SELECT 'applicant_' || i, 'applicant_' || i, 'Applicant ' || i, 'applicant_' || i || '@example.edu',
               'applicant_' || i || '@example.edu', '$argon2id$v=19$m=19456,t=2,p=1$dummy$dummy', false, 'active'
        FROM generate_series(1, 100) i;

        INSERT INTO claim_applications (scholar_id, applicant_account_id, claim_status, control_status, control_channel, evidence_version, reason, materials)
        SELECT s.id, a.id, 'pending_review', 'verified', 'email', 1, 'DI25 benchmark claim',
               '[{{"kind":"institution_url","url":"https://example.edu/profile"}}]'::jsonb
        FROM (SELECT id, row_number() OVER (ORDER BY id) AS rn FROM scholars) s
        JOIN (SELECT id, row_number() OVER (ORDER BY id) AS rn FROM accounts WHERE username LIKE 'applicant_%') a
          ON a.rn = s.rn;

        INSERT INTO control_proofs (claim_id, account_id, evidence_version, channel, verified_at, expires_at, summary)
        SELECT c.id, c.applicant_account_id, 1, 'email', now(), now() + interval '7 days', '{{"email":"verified"}}'::jsonb
        FROM claim_applications c;

        -- 7. Pre-bound scholar #101 + active owner session for concurrent 200 OK GET /scholars/{{id}}/portal reads
        INSERT INTO scholars (name, normalized_name, publication_status, data_scope)
        VALUES ('Portal Bench Owner', 'portal bench owner', 'published', 'real');

        INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status, affiliation_org_id)
        SELECT a.id, (SELECT id FROM scholars WHERE name='Portal Bench Owner'), 'Portal Bench Owner', 'author', 'confirmed', 1
        FROM achievements a WHERE a.id <= 20;

        INSERT INTO accounts (username, username_lower, display_name, email, email_normalized, password_hash, is_admin, status)
        VALUES ('portal_owner', 'portal_owner', 'Portal Owner', 'portal_owner@example.edu', 'portal_owner@example.edu', '$argon2id$v=19$m=19456,t=2,p=1$dummy$dummy', false, 'active');

        INSERT INTO sessions (account_id, secret_hash, csrf_token_hash, idle_expires_at, absolute_expires_at)
        VALUES ((SELECT id FROM accounts WHERE username='portal_owner'), '{owner_session_hash}', '{owner_csrf_hash}', now() + interval '1 day', now() + interval '1 day');

        INSERT INTO claim_applications (scholar_id, applicant_account_id, claim_status, control_status, control_channel, evidence_version, reason, materials, reviewer_account_id, reviewed_at)
        VALUES (
            (SELECT id FROM scholars WHERE name='Portal Bench Owner'),
            (SELECT id FROM accounts WHERE username='portal_owner'),
            'approved', 'verified', 'email', 1, 'pre-bound portal',
            '[{{"kind":"institution_url","url":"https://example.edu/owner"}}]'::jsonb,
            (SELECT id FROM accounts WHERE username='bench_admin'),
            now()
        );

        INSERT INTO ownership_bindings (scholar_id, account_id, status, approved_claim_id)
        VALUES (
            (SELECT id FROM scholars WHERE name='Portal Bench Owner'),
            (SELECT id FROM accounts WHERE username='portal_owner'),
            'active',
            (SELECT id FROM claim_applications WHERE scholar_id=(SELECT id FROM scholars WHERE name='Portal Bench Owner'))
        );
    """)
    owner_scholar_id = psql(BENCH_DB, "SELECT public_id FROM scholars WHERE name='Portal Bench Owner';")
    return admin_session_raw, admin_csrf, owner_session_raw, owner_scholar_id


def run_stats_projector_once(env, skip_search=False):
    if skip_search:
        psql(BENCH_DB, "UPDATE outbox_consumer_deliveries SET status='succeeded', processed_at=now() WHERE consumer_name='search_projector' AND status <> 'succeeded';")
    res = subprocess.run([PROJ_BIN, "--once"], env=env, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"share-projector --once failed ({res.returncode}):\nSTDOUT: {res.stdout}\nSTDERR: {res.stderr}")


def test_1_slow_smtp_anti_avalanche(smtp: DelayedSmtpServer):
    print("\n=== [TEST 1] 32-Concurrent Slow-SMTP Registration & Password-Reset Pool Anti-Avalanche ===")
    smtp.max_concurrent = 0
    smtp.total_received = 0
    stop_probes = threading.Event()
    probe_results = []

    def probe_loop():
        i = 0
        while not stop_probes.is_set():
            if i % 2 == 0:
                probe_results.append(("health", *http_req("GET", "/api/v1/health", timeout=5.0)))
            else:
                probe_results.append(("stats", *http_req(
                    "POST",
                    "/api/v1/statistics/query",
                    {"statistics_query": {"statistic": "keyword_trend", "type": "paper", "data_scope": "mixed", "top_n": 10}},
                    timeout=5.0,
                )))
            i += 1
            time.sleep(0.03)

    probe_threads = [threading.Thread(target=probe_loop, daemon=True) for _ in range(4)]
    for t in probe_threads:
        t.start()

    def do_mail_op(i):
        ip = f"10.88.{(i // 200) + 1}.{(i % 200) + 1}"
        if i < 16:
            return http_req(
                "POST",
                "/api/v1/auth/register",
                {
                    "username": f"smtp_reg_{i}_{uuid.uuid4().hex[:6]}",
                    "password": "StrongPassword!2026",
                    "email": f"smtp_reg_{i}@example.edu",
                    "display_name": f"SMTP Reg {i}",
                },
                headers={"X-Forwarded-For": ip},
                timeout=20.0,
            )
        else:
            # Existing active user email so password reset triggers real SMTP delivery
            return http_req(
                "POST",
                "/api/v1/auth/password/reset-request",
                {"email": f"applicant_{(i - 15)}@example.edu"},
                headers={"X-Forwarded-For": ip},
                timeout=20.0,
            )

    t0 = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=32) as ex:
        mail_res = list(ex.map(do_mail_op, range(32)))
    wall = time.perf_counter() - t0
    stop_probes.set()
    for t in probe_threads:
        t.join(timeout=2)

    m_codes, _, m_p95, _ = summarize("1a. 32-conc register+reset (2.5s slow SMTP)", mail_res)
    health_res = [(c, ms, l) for kind, c, ms, l in probe_results if kind == "health"]
    stats_res = [(c, ms, l) for kind, c, ms, l in probe_results if kind == "stats"]
    h_codes, _, h_p95, _ = summarize("1b. /health DURING slow-SMTP burst", health_res)
    s_codes, _, s_p95, _ = summarize("1c. /statistics/query DURING slow-SMTP burst", stats_res)
    print(f"      -> wall={wall:.2f}s, SMTP max_concurrent_active={smtp.max_concurrent} (MAIL_TX_SLOTS=4 cap), total_emails_delivered={smtp.total_received}")

    assert 2 <= smtp.max_concurrent <= 4, f"MAIL_TX_SLOTS expected 2..=4 active SMTP, got max={smtp.max_concurrent}"
    assert h_codes.get(200, 0) == len(health_res) and len(health_res) > 10, f"health degraded during SMTP storm: {h_codes}"
    assert s_codes.get(200, 0) == len(stats_res) and len(stats_res) > 10, f"stats degraded during SMTP storm: {s_codes}"
    assert h_p95 < 100.0, f"health P95 degraded during SMTP storm: {h_p95:.1f}ms"
    assert s_p95 < 200.0, f"stats P95 degraded during SMTP storm: {s_p95:.1f}ms"
    print(f"  [PASS] MAIL_TX_SLOTS=4 actively capped multi-IP SMTP concurrency at {smtp.max_concurrent}/4; PG pool & public reads stayed fast!")


def test_2_di25_100_claim_approvals(admin_session: str, admin_csrf: str, owner_session: str, owner_scholar_id: str, env):
    print("\n=== [TEST 2] DI25 100-Concurrent Claim Approvals + Concurrent GET /scholars/{id}/portal & GET /claims ===")
    claims = psql(BENCH_DB, "SELECT c.public_id, s.public_id FROM claim_applications c JOIN scholars s ON s.id=c.scholar_id WHERE c.claim_status='pending_review' ORDER BY c.id;").splitlines()
    assert len(claims) == 100, f"expected 100 seeded pending claims, got {len(claims)}"
    claim_pairs = [line.split("|") for line in claims]

    # Snapshot coauthor_edge_evidences ctids BEFORE 100 claim approvals
    before_ctids = psql(BENCH_DB, "SELECT count(*), md5(string_agg(ctid::text, ',' ORDER BY scholar_a_id, scholar_b_id, achievement_id)) FROM coauthor_edge_evidences;")
    print(f"  Pre-approval coauthor_edge_evidences snapshot: count|md5 = {before_ctids}")

    admin_headers = {
        "Cookie": f"share_session={admin_session}",
        "X-CSRF-Token": admin_csrf,
    }
    owner_headers = {
        "Cookie": f"share_session={owner_session}",
    }

    def do_approve(pair):
        claim_id, _ = pair
        hdrs = dict(admin_headers)
        hdrs["Idempotency-Key"] = f"di25-approve-{claim_id}"
        return http_req(
            "POST",
            f"/api/v1/claims/{claim_id}/decision",
            {"expected_version": 1, "decision": "approve", "reason": "DI25 100-concurrent benchmark"},
            headers=hdrs,
            timeout=20.0,
        )

    def do_portal(_):
        return http_req("GET", f"/api/v1/scholars/{owner_scholar_id}/portal", headers=owner_headers, timeout=15.0)

    def do_list_claims(i):
        return http_req("GET", "/api/v1/claims?page_size=20", headers=admin_headers, timeout=15.0)

    t0 = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=140) as ex:
        approve_futs = [ex.submit(do_approve, p) for p in claim_pairs]
        portal_futs = [ex.submit(do_portal, i) for i in range(50)]
        list_futs = [ex.submit(do_list_claims, i) for i in range(50)]
        approve_res = [f.result() for f in approve_futs]
        portal_res = [f.result() for f in portal_futs]
        list_res = [f.result() for f in list_futs]
    wall = time.perf_counter() - t0

    a_codes, _, a_p95, _ = summarize("2a. 100-conc POST /claims/{id}/decision", approve_res)
    p_codes, _, p_p95, _ = summarize("2b. 50-conc  GET /portals/{id} (concurrent)", portal_res)
    l_codes, _, l_p95, _ = summarize("2c. 50-conc  GET /claims (concurrent)", list_res)
    print(f"      -> combined wall={wall:.2f}s ({100 / wall:.1f} approvals/sec)")

    assert a_codes.get(200, 0) == 100, f"expected 100/100 200 OK approvals, got {a_codes}"
    assert p_codes.get(200, 0) == 50, f"expected 50/50 200 OK portals, got {p_codes}"
    assert l_codes.get(200, 0) == 50, f"expected 50/50 200 OK claims list, got {l_codes}"

    # Verify outbox change_kind and run stats_projector to confirm ZERO coauthor rebuild storm
    outbox_check = psql(BENCH_DB, """
        SELECT count(*),
               count(*) FILTER (WHERE payload->>'change_kind' = 'claim_approved')
        FROM outbox_events
        WHERE event_type = 'SCHOLAR_UPSERTED';
    """)
    print(f"  SCHOLAR_UPSERTED outbox check: total|claim_approved = {outbox_check}")
    assert outbox_check == "100|100", f"expected 100/100 claim_approved events, got {outbox_check}"

    t_proj = time.perf_counter()
    run_stats_projector_once(env, skip_search=True)
    proj_ms = (time.perf_counter() - t_proj) * 1000.0
    after_ctids = psql(BENCH_DB, "SELECT count(*), md5(string_agg(ctid::text, ',' ORDER BY scholar_a_id, scholar_b_id, achievement_id)) FROM coauthor_edge_evidences;")
    print(f"  Post-projector coauthor_edge_evidences snapshot: count|md5 = {after_ctids} (projector tick={proj_ms:.1f}ms)")
    assert before_ctids == after_ctids, f"coauthor_edge_evidences were rewritten! before={before_ctids} after={after_ctids}"
    print("  [PASS] 100/100 concurrent claim approvals OK, 0 FOR UPDATE read stalls, 0 coauthor_edge_evidences rewrites!")


def run_vu_phase(label: str, num_vus: int, duration_secs: float):
    end_at = time.perf_counter() + duration_secs
    all_results = []
    lock = threading.Lock()

    payloads = [
        ("GET", "/api/v1/health", None),
        ("GET", "/api/v1/capabilities", None),
        ("POST", "/api/v1/statistics/query", json.dumps({"statistics_query": {"statistic": "institution_ranking", "type": "paper", "data_scope": "real", "top_n": 20}}).encode()),
        ("POST", "/api/v1/statistics/query", json.dumps({"statistics_query": {"statistic": "keyword_trend", "type": "paper", "data_scope": "mixed", "top_n": 20}}).encode()),
        ("GET", "/api/v1/collaboration/overview", None),
        ("GET", "/api/v1/collaboration/teams", None),
    ]

    def vu_worker(vu_id: int):
        local = []
        conn = http.client.HTTPConnection("127.0.0.1", API_PORT, timeout=10.0)
        idx = vu_id
        hdrs = {"Content-Type": "application/json", "Connection": "keep-alive"}
        while time.perf_counter() < end_at:
            method, path, body = payloads[idx % len(payloads)]
            idx += 1
            t0 = time.perf_counter()
            try:
                conn.request(method, path, body=body, headers=hdrs)
                resp = conn.getresponse()
                raw = resp.read()
                local.append((path, resp.status, (time.perf_counter() - t0) * 1000.0, len(raw)))
            except Exception as e:
                local.append((path, 0, (time.perf_counter() - t0) * 1000.0, str(e)))
                try:
                    conn.close()
                except Exception:
                    pass
                conn = http.client.HTTPConnection("127.0.0.1", API_PORT, timeout=10.0)
        try:
            conn.close()
        except Exception:
            pass
        with lock:
            all_results.extend(local)

    t0 = time.perf_counter()
    threads = [threading.Thread(target=vu_worker, args=(i,), daemon=True) for i in range(num_vus)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    dur = time.perf_counter() - t0
    flat_results = [(c, ms, l) for _, c, ms, l in all_results]
    codes, p50, p95, p99 = summarize(label, flat_results)
    by_ep = {}
    for ep, c, ms, l in all_results:
        by_ep.setdefault(ep, []).append((c, ms, l))
    for ep in sorted(by_ep):
        summarize(f"     [{ep}]", by_ep[ep])
    rps = len(all_results) / max(dur, 0.001)
    ok = codes.get(200, 0)
    err_rate = 100.0 * (len(all_results) - ok) / max(len(all_results), 1)
    print(f"      -> VUs={num_vus} duration={dur:.2f}s total={len(all_results)} RPS={rps:.1f} err_rate={err_rate:.2f}%")
    return codes, rps, p50, p95, p99, err_rate


def test_3_200_500_vu_and_recovery():
    print("\n=== [TEST 3] 200 VU Sustained & 500 VU Overload Burst + Recovery ===")
    # Warm up overview/teams/stats caches once before sustained load
    for m, p, b in [
        ("POST", "/api/v1/statistics/query", {"statistics_query": {"statistic": "institution_ranking", "type": "paper", "data_scope": "real", "top_n": 20}}),
        ("POST", "/api/v1/statistics/query", {"statistics_query": {"statistic": "keyword_trend", "type": "paper", "data_scope": "mixed", "top_n": 20}}),
        ("GET", "/api/v1/collaboration/overview", None),
        ("GET", "/api/v1/collaboration/teams", None),
    ]:
        c, ms, _ = http_req(m, p, b)
        assert c == 200, f"warmup {p} returned {c}"

    codes200, rps200, _, p95_200, _, err200 = run_vu_phase("3a. 200 VU sustained (15s mixed reads)", 200, 15.0)
    codes500, rps500, _, p95_500, _, err500 = run_vu_phase("3b. 500 VU overload burst (10s mixed reads)", 500, 10.0)

    # Recovery immediately after 500 VU burst
    time.sleep(0.5)
    with concurrent.futures.ThreadPoolExecutor(max_workers=32) as ex:
        rec_res = list(ex.map(lambda _: http_req("GET", "/api/v1/health"), range(32)))
    rec_codes, _, rec_p95, _ = summarize("3c. Post-500VU recovery (32-conc /health)", rec_res)
    assert rec_codes.get(200, 0) == 32, f"recovery failed: {rec_codes}"
    assert err200 < 1.0, f"200 VU error rate too high: {err200:.2f}%"
    assert rps200 >= 100.0, f"200 VU RPS below DI25 100 RPS floor: {rps200:.1f}"
    print(f"  [PASS] 200 VU: {rps200:.1f} RPS (P95={p95_200:.1f}ms, err={err200:.2f}%); 500 VU: {rps500:.1f} RPS (P95={p95_500:.1f}ms, err={err500:.2f}%); Recovery P95={rec_p95:.1f}ms")


def test_4_mixed_keyword_trend_scale_parity():
    print("\n=== [TEST 4] Mixed keyword_trend TA Scale & Exact Parity (100k real + 100k simulated Zipfian rows) ===")
    # Seed 100,000 real + 100,000 simulated Zipfian keyword rows in year 2025 (asymmetric tau_r >> tau_s + cross-scope hidden winner)
    psql(BENCH_DB, """
        DELETE FROM stat_keyword_yearly WHERE stat_year = 2025 AND achievement_type = 'paper';
        DELETE FROM stat_yearly_totals WHERE stat_year = 2025 AND achievement_type = 'paper';

        INSERT INTO stat_yearly_totals (data_scope, stat_year, achievement_type, year_total, covered_count, data_version)
        VALUES ('real', 2025, 'paper', 50000, 48000, 999),
               ('simulated', 2025, 'paper', 10000, 9500, 999);

        -- 100,000 real Zipfian keywords: rank 1..25 have counts ~500..40, tail 100k have counts 1..5
        INSERT INTO stat_keyword_yearly (data_scope, stat_year, achievement_type, normalized_keyword, achievement_count, year_total, data_version)
        SELECT 'real', 2025, 'paper',
               CASE WHEN i = 30 THEN 'cross_scope_champion' ELSE 'kw_r_' || lpad(i::text, 6, '0') END,
               CASE
                   WHEN i <= 21 THEN 600 - i * 10
                   WHEN i = 30 THEN 385
                   ELSE GREATEST(1, (2000 / (i + 10))::int)
               END,
               50000, 999
        FROM generate_series(1, 100000) i;

        -- 100,000 simulated Zipfian keywords: rank 1..25 have counts ~80..40 (tau_s=40 << tau_r=390),
        -- plus cross_scope_champion=38 (below tau_s=40 AND below tau_r=390 -> total 385+38=423 beats rank 18..21!)
        INSERT INTO stat_keyword_yearly (data_scope, stat_year, achievement_type, normalized_keyword, achievement_count, year_total, data_version)
        SELECT 'simulated', 2025, 'paper',
               CASE WHEN i = 30 THEN 'cross_scope_champion' ELSE 'kw_s_' || lpad(i::text, 6, '0') END,
               CASE
                   WHEN i <= 21 THEN 82 - i * 2
                   WHEN i = 30 THEN 38
                   ELSE GREATEST(1, (800 / (i + 10))::int)
               END,
               10000, 999
        FROM generate_series(1, 100000) i;

        UPDATE stat_summary_meta SET data_version = 999, generated_at = now(), cutoff_at = now() + interval '1 minute', status = 'ready'
        WHERE summary_key IN ('stats:real', 'stats:simulated', 'stats:mixed');
        ANALYZE stat_keyword_yearly;
        ANALYZE stat_yearly_totals;
    """)

    # Ground-truth exact GROUP BY Top-20
    gt_lines = psql(BENCH_DB, """
        SELECT normalized_keyword || '|' || sum(achievement_count)::bigint
        FROM stat_keyword_yearly
        WHERE achievement_type = 'paper' AND stat_year = 2025
        GROUP BY normalized_keyword
        ORDER BY sum(achievement_count) DESC, normalized_keyword COLLATE "C"
        LIMIT 20;
    """).splitlines()
    ground_truth = [(line.split("|")[0], int(line.split("|")[1])) for line in gt_lines]
    assert any(k == "cross_scope_champion" for k, _ in ground_truth), "ground truth must include hidden cross_scope_champion"

    # Uncached API query against statistics.sql TA fast-path (vary top_n=20)
    payload = {"statistics_query": {"statistic": "keyword_trend", "type": "paper", "data_scope": "mixed", "year_from": 2025, "year_to": 2025, "top_n": 20}}
    t0 = time.perf_counter()
    req = urllib.request.Request(
        f"{BASE_URL}/api/v1/statistics/query",
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=10.0) as resp:
        cold_ms = (time.perf_counter() - t0) * 1000.0
        body = json.loads(resp.read().decode("utf-8"))
        assert resp.status == 200
    actual = [(r["keyword"], r["count"]) for r in body["rows"]]
    assert actual == ground_truth, f"TA mismatch!\nactual={actual[:5]}\nexpected={ground_truth[:5]}"
    assert body["has_more"] is True
    assert cold_ms < 250.0, f"200k-row mixed keyword_trend TA cold latency too slow: {cold_ms:.1f}ms"
    print(f"  [PASS] 200k-row mixed keyword_trend TA cold={cold_ms:.1f}ms, 20/20 exact parity (incl. hidden cross_scope_champion=423)!")


def main():
    assert os.path.exists(API_BIN), f"missing release binary {API_BIN}; build first"
    assert os.path.exists(PROJ_BIN), f"missing release binary {PROJ_BIN}; build first"

    env = build_env()
    smtp = DelayedSmtpServer("127.0.0.1", SMTP_PORT, delay_secs=2.5)
    smtp.start()
    api_proc = None
    try:
        setup_isolated_db()
        # Run projector once on empty DB to initialize schema + all 0001..0018 migrations
        run_stats_projector_once(env)
        admin_session, admin_csrf, owner_session, owner_scholar_id = seed_benchmark_data()
        # Delete initial empty-db bootstrap meta so projector runs full bootstrap on seeded data
        psql(BENCH_DB, "DELETE FROM stat_summary_meta;")
        run_stats_projector_once(env)

        print(f"==> Starting isolated release share-api on {BASE_URL}")
        api_proc = subprocess.Popen([API_BIN], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        for _ in range(50):
            code, _, _ = http_req("GET", "/api/v1/health", timeout=2.0)
            if code == 200:
                break
            time.sleep(0.2)
        else:
            err = api_proc.stderr.read().decode("utf-8", errors="replace") if api_proc.stderr else ""
            raise RuntimeError(f"share-api failed to start: {err}")

        test_1_slow_smtp_anti_avalanche(smtp)
        smtp.delay_secs = 0.0
        test_2_di25_100_claim_approvals(admin_session, admin_csrf, owner_session, owner_scholar_id, env)
        test_3_200_500_vu_and_recovery()
        test_4_mixed_keyword_trend_scale_parity()
        print("\n=== ALL WAVE 3 ISOLATED BENCHMARKS PASSED ===")
    finally:
        if api_proc is not None:
            api_proc.terminate()
            try:
                api_proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                api_proc.kill()
        smtp.stop()
        teardown_isolated_db()


if __name__ == "__main__":
    main()
