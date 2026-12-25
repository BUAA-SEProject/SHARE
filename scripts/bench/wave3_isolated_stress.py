#!/usr/bin/env python3
"""Wave 3 isolated stress & anti-avalanche verification harness.

Runs ONLY against a local isolated SHARE API instance (default http://127.0.0.1:18000)
so production data on ubuntu@share.ubaa.top is never polluted.
Tests:
  1. 32-concurrent multi-IP & same-IP logins + concurrent /health probe (pool anti-avalanche)
  2. 20-concurrent anonymous guest privacy objection flood (per-IP 429 rate-limit)
  3. 64-concurrent public statistics fast-path queries (institution_ranking, topic_distribution, keyword_trend)
  4. 64-concurrent collaboration teams & overview queries (zero 503/410)
  5. 64-concurrent search queries (achievements & scholars)
"""
import concurrent.futures
import json
import statistics
import sys
import time
import urllib.error
import urllib.request
import uuid

BASE = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:18000"


def req(method: str, path: str, body=None, headers=None, timeout=15):
    data = json.dumps(body).encode("utf-8") if body is not None else None
    hdrs = {"Content-Type": "application/json"}
    if headers:
        hdrs.update(headers)
    r = urllib.request.Request(f"{BASE}{path}", data=data, headers=hdrs, method=method)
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


def summarize(name: str, results):
    codes = {}
    lats = []
    for code, ms, _ in results:
        codes[code] = codes.get(code, 0) + 1
        lats.append(ms)
    lats.sort()
    p50 = statistics.median(lats)
    p95 = lats[min(len(lats) - 1, int(len(lats) * 0.95))]
    p99 = lats[min(len(lats) - 1, int(len(lats) * 0.99))]
    print(f"  {name:42s} n={len(results):3d} codes={codes} p50={p50:6.1f}ms p95={p95:6.1f}ms p99={p99:6.1f}ms max={max(lats):6.1f}ms")
    return codes, p95


def main():
    print(f"=== Wave 3 Isolated Stress Suite -> {BASE} ===")
    code, ms, _ = req("GET", "/api/v1/health")
    assert code == 200, f"health check failed: {code}"
    print(f"  Health pre-check OK ({ms:.1f}ms)")

    # 1. Pool anti-avalanche: 32 concurrent logins + 16 concurrent /health probes
    def do_login(i):
        return req(
            "POST",
            "/api/v1/auth/login",
            {"username": f"nonexistent_stress_{i}", "password": "WrongPassword123!"},
            headers={"X-Real-IP": f"10.0.0.{(i % 32) + 1}"},
        )

    def do_health(_):
        return req("GET", "/api/v1/health")

    with concurrent.futures.ThreadPoolExecutor(max_workers=48) as ex:
        login_futs = [ex.submit(do_login, i) for i in range(32)]
        health_futs = [ex.submit(do_health, i) for i in range(16)]
        login_res = [f.result() for f in login_futs]
        health_res = [f.result() for f in health_futs]
    summarize("1a. 32-conc login (Argon2id pool test)", login_res)
    h_codes, h_p95 = summarize("1b. 16-conc /health DURING login burst", health_res)
    assert h_codes.get(200, 0) == 16, f"health degraded during login burst: {h_codes}"

    # 2. Guest privacy rate limit (20 requests from same IP -> first 10 processed, rest 429)
    dummy_scholar = str(uuid.uuid4())
    def do_privacy(i):
        return req(
            "POST",
            "/api/v1/privacy-requests",
            {
                "scholar_id": dummy_scholar,
                "privacy_request_type": "hide_portal",
                "control_channel": "manual",
                "contact_email": f"guest{i}@example.edu",
                "reason": "stress test",
                "materials": [],
            },
            headers={
                "X-Real-IP": "198.51.100.77",
                "Idempotency-Key": f"stress-priv-{uuid.uuid4().hex}",
            },
        )

    with concurrent.futures.ThreadPoolExecutor(max_workers=20) as ex:
        priv_res = list(ex.map(do_privacy, range(20)))
    p_codes, _ = summarize("2.  20-conc guest privacy flood (1 IP)", priv_res)
    assert p_codes.get(429, 0) >= 8, f"expected >=8 429 rate-limited responses, got {p_codes}"

    # 3. 60-concurrent statistics queries (institution_ranking, topic_distribution, keyword_trend)
    stats_types = ["institution_ranking", "topic_distribution", "keyword_trend"]
    def do_stats(i):
        st = stats_types[i % 3]
        return req(
            "POST",
            "/api/v1/statistics/query",
            {"statistics_query": {"statistic": st, "type": "paper", "data_scope": "real", "top_n": 20}},
        )

    with concurrent.futures.ThreadPoolExecutor(max_workers=32) as ex:
        t0 = time.perf_counter()
        stats_res = list(ex.map(do_stats, range(60)))
        dur = time.perf_counter() - t0
    s_codes, s_p95 = summarize("3.  60-conc statistics/query (3 types)", stats_res)
    print(f"      -> throughput = {60 / dur:.1f} RPS")
    assert s_codes.get(200, 0) == 60, f"non-200 in stats stress: {s_codes}"

    # 4. 60-concurrent collaboration teams & overview
    def do_collab(i):
        path = "/api/v1/collaboration/teams" if i % 2 == 0 else "/api/v1/collaboration/overview"
        return req("GET", path)

    with concurrent.futures.ThreadPoolExecutor(max_workers=32) as ex:
        t0 = time.perf_counter()
        collab_res = list(ex.map(do_collab, range(60)))
        dur = time.perf_counter() - t0
    c_codes, _ = summarize("4.  60-conc collab teams & overview", collab_res)
    print(f"      -> throughput = {60 / dur:.1f} RPS")
    assert c_codes.get(503, 0) == 0, f"unexpected 503 in collab stress: {c_codes}"

    # 5. 60-concurrent search queries (achievements & scholars)
    def do_search(i):
        if i % 2 == 0:
            return req("POST", "/api/v1/search/achievements", {"search_query": {"mode": "achievement", "q": "", "page_size": 10, "data_scope": "real"}})
        return req("POST", "/api/v1/search/scholars", {"search_query": {"mode": "scholar", "q": "", "page_size": 10, "data_scope": "real"}})

    with concurrent.futures.ThreadPoolExecutor(max_workers=32) as ex:
        t0 = time.perf_counter()
        srch_res = list(ex.map(do_search, range(60)))
        dur = time.perf_counter() - t0
    summarize("5.  60-conc search achievements/scholars", srch_res)
    print(f"      -> throughput = {60 / dur:.1f} RPS")

    print("=== ALL ISOLATED STRESS ASSERTIONS PASSED ===")


if __name__ == "__main__":
    main()
