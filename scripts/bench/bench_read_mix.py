#!/usr/bin/env python3
"""SHARE DI06 Read-Mix Concurrent Load & Latency Benchmark Tool.

Zero-dependency Python 3 benchmark harness supporting:
- 93k real dataset read-only production benchmarking (without mutating data)
- 1M-scale CR02 stress benchmarking (200 VU, DI06 60/20/10/10 mix + coauthor diagnostics)

Usage:
  python3 scripts/bench/bench_read_mix.py --base-url http://127.0.0.1:8000 --vus 50 --duration 30
  python3 scripts/bench/bench_read_mix.py --base-url http://127.0.0.1:8000 --vus 200 --duration 120 --scope mixed --out bench.json
"""

from __future__ import annotations

import argparse
import concurrent.futures
import http.client
import json
import math
import random
import ssl
import sys
import threading
import time
import urllib.parse
from collections import defaultdict
from typing import Any


DI06_BUDGET_MS = {
    "search": (2000.0, 5000.0),
    "detail": (1000.0, 2000.0),
    "portal": (1000.0, 2000.0),
    "stats": (3000.0, 5000.0),
    "coauthor": (2000.0, 5000.0),
}

KEYWORDS = [
    "deep learning",
    "neural network",
    "reinforcement learning",
    "autonomous",
    "aerospace",
    "materials",
    "quantum",
    "transformer",
    "optimization",
    "control",
]

SCHOLAR_KEYWORDS = ["Wang", "Zhang", "Li", "Liu", "Chen", "Yang", "Zhao", "Wu"]


class HttpPoolClient:
    """Thread-local keep-alive HTTP/HTTPS client."""

    def __init__(self, base_url: str, timeout: float = 20.0) -> None:
        parsed = urllib.parse.urlparse(base_url.rstrip("/"))
        self.scheme = parsed.scheme or "http"
        self.host = parsed.hostname or "127.0.0.1"
        self.port = parsed.port or (443 if self.scheme == "https" else 80)
        self.base_path = parsed.path.rstrip("/")
        self.timeout = timeout
        self._tls = threading.local()

    def _conn(self) -> http.client.HTTPConnection:
        conn = getattr(self._tls, "conn", None)
        if conn is None:
            if self.scheme == "https":
                ctx = ssl.create_default_context()
                conn = http.client.HTTPSConnection(
                    self.host, self.port, timeout=self.timeout, context=ctx
                )
            else:
                conn = http.client.HTTPConnection(
                    self.host, self.port, timeout=self.timeout
                )
            self._tls.conn = conn
        return conn

    def _reset(self) -> None:
        conn = getattr(self._tls, "conn", None)
        if conn is not None:
            try:
                conn.close()
            except Exception:
                pass
            self._tls.conn = None

    def request(
        self, method: str, path: str, payload: dict[str, Any] | None = None
    ) -> tuple[int, float, bytes]:
        body = json.dumps(payload).encode("utf-8") if payload is not None else None
        headers = {"Accept": "application/json", "Connection": "keep-alive"}
        if body is not None:
            headers["Content-Type"] = "application/json"
        full_path = f"{self.base_path}/api/v1{path}"
        t0 = time.perf_counter()
        for attempt in range(2):
            try:
                conn = self._conn()
                conn.request(method, full_path, body=body, headers=headers)
                resp = conn.getresponse()
                data = resp.read()
                ms = (time.perf_counter() - t0) * 1000.0
                return resp.status, ms, data
            except (http.client.HTTPException, ConnectionError, OSError):
                self._reset()
                if attempt == 1:
                    return 0, (time.perf_counter() - t0) * 1000.0, b""
        return 0, (time.perf_counter() - t0) * 1000.0, b""


def discover_samples(client: HttpPoolClient, scope: str) -> dict[str, Any]:
    work_ids: list[str] = []
    scholar_ids: list[str] = []
    scholar_pairs: list[tuple[str, str]] = []

    cursor = None
    for _ in range(4):
        q: dict[str, Any] = {
            "mode": "achievement",
            "q": "",
            "page_size": 50,
            "data_scope": scope,
        }
        if cursor:
            q["cursor"] = cursor
        status, _, raw = client.request("POST", "/search/achievements", {"search_query": q})
        if status != 200:
            break
        data = json.loads(raw)
        for item in data.get("results", []):
            wid = item.get("id")
            if wid:
                work_ids.append(wid)
            sids = item.get("confirmed_scholar_ids") or []
            for sid in sids[:4]:
                scholar_ids.append(sid)
            if len(sids) >= 2 and len(scholar_pairs) < 40:
                scholar_pairs.append((sids[0], sids[1]))
        cursor = data.get("next_cursor")
        if not cursor:
            break

    scholar_ids = list(dict.fromkeys(scholar_ids))
    work_ids = list(dict.fromkeys(work_ids))
    if not work_ids or not scholar_ids:
        raise RuntimeError(
            f"Failed to discover sample IDs (works={len(work_ids)}, scholars={len(scholar_ids)})"
        )
    return {
        "works": work_ids,
        "scholars": scholar_ids,
        "pairs": scholar_pairs,
    }


def pct(sorted_vals: list[float], p: float) -> float:
    if not sorted_vals:
        return 0.0
    idx = min(len(sorted_vals) - 1, max(0, math.ceil(len(sorted_vals) * p / 100.0) - 1))
    return sorted_vals[idx]


def run_benchmark(
    base_url: str,
    vus: int,
    duration: int,
    scope: str,
    include_coauthor: bool,
) -> dict[str, Any]:
    client = HttpPoolClient(base_url)
    samples = discover_samples(client, scope)
    works = samples["works"]
    scholars = samples["scholars"]
    pairs = samples["pairs"]

    print(
        f"Discovered {len(works)} works, {len(scholars)} scholars, {len(pairs)} coauthor pairs "
        f"(scope={scope}). Running {vus} VUs for {duration}s against {base_url} ...",
        file=sys.stderr,
    )

    stop_at = time.perf_counter() + duration
    lock = threading.Lock()
    latencies: dict[str, list[float]] = defaultdict(list)
    errors: dict[str, int] = defaultdict(int)
    status_counts: dict[str, dict[int, int]] = defaultdict(lambda: defaultdict(int))

    def worker(wid: int) -> None:
        rng = random.Random(wid * 7919 + 42)
        local_lat: dict[str, list[float]] = defaultdict(list)
        local_err: dict[str, int] = defaultdict(int)
        local_st: dict[str, dict[int, int]] = defaultdict(lambda: defaultdict(int))

        while time.perf_counter() < stop_at:
            r = rng.random()
            if r < 0.25:
                cat, name = "search", "search_works_kw"
                st, ms, _ = client.request(
                    "POST",
                    "/search/achievements",
                    {
                        "search_query": {
                            "mode": "achievement",
                            "q": rng.choice(KEYWORDS),
                            "page_size": 20,
                            "data_scope": scope,
                        }
                    },
                )
            elif r < 0.45:
                cat, name = "search", "search_works_browse"
                st, ms, _ = client.request(
                    "POST",
                    "/search/achievements",
                    {
                        "search_query": {
                            "mode": "achievement",
                            "q": "",
                            "page_size": 20,
                            "data_scope": scope,
                        }
                    },
                )
            elif r < 0.60:
                cat, name = "search", "search_scholars_kw"
                st, ms, _ = client.request(
                    "POST",
                    "/search/scholars",
                    {
                        "search_query": {
                            "mode": "scholar",
                            "q": rng.choice(SCHOLAR_KEYWORDS),
                            "page_size": 20,
                            "data_scope": scope,
                        }
                    },
                )
            elif r < 0.80:
                cat, name = "detail", "work_detail"
                st, ms, _ = client.request(
                    "GET", f"/achievements/{rng.choice(works)}?data_scope={scope}"
                )
            elif r < 0.90:
                cat, name = "portal", "scholar_detail"
                st, ms, _ = client.request(
                    "GET", f"/scholars/{rng.choice(scholars)}?data_scope={scope}"
                )
            elif not include_coauthor or r < 0.96:
                cat, name = "stats", "stats_query"
                stat_kind = rng.choice(["institution_ranking", "keyword_trends"])
                body: dict[str, Any] = {
                    "type": rng.choice(["paper", "patent", "all"]),
                    "statistic": stat_kind,
                    "data_scope": scope,
                    "top_n": 10,
                }
                if stat_kind == "institution_ranking":
                    body["institution_role"] = "affiliation"
                st, ms, _ = client.request("POST", "/statistics/query", {"statistics_query": body})
            else:
                cat, name = "coauthor", "coauthor_ego"
                st, ms, _ = client.request(
                    "GET", f"/collaboration/scholars/{rng.choice(scholars)}?limit=30"
                )

            for key in (name, f"cat:{cat}", "ALL"):
                local_lat[key].append(ms)
                local_st[key][st] += 1
                if st < 200 or st >= 400:
                    local_err[key] += 1

        with lock:
            for k, vals in local_lat.items():
                latencies[k].extend(vals)
            for k, cnt in local_err.items():
                errors[k] += cnt
            for k, m in local_st.items():
                for code, cnt in m.items():
                    status_counts[k][code] += cnt

    t_start = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=vus) as pool:
        futs = [pool.submit(worker, i) for i in range(vus)]
        for f in futs:
            f.result()
    elapsed = time.perf_counter() - t_start

    summary: dict[str, Any] = {
        "base_url": base_url,
        "vus": vus,
        "duration_s": round(elapsed, 2),
        "scope": scope,
        "endpoints": {},
        "categories": {},
        "overall": {},
        "di06_pass": True,
    }

    for key, vals in sorted(latencies.items()):
        vals.sort()
        total = len(vals)
        err = errors.get(key, 0)
        entry = {
            "count": total,
            "errors": err,
            "err_rate_pct": round(err * 100.0 / total, 3) if total else 0.0,
            "rps": round(total / elapsed, 2),
            "p50_ms": round(pct(vals, 50), 2),
            "p95_ms": round(pct(vals, 95), 2),
            "p99_ms": round(pct(vals, 99), 2),
            "max_ms": round(vals[-1], 2) if vals else 0.0,
            "statuses": dict(status_counts[key]),
        }
        if key == "ALL":
            summary["overall"] = entry
            if entry["err_rate_pct"] >= 1.0:
                summary["di06_pass"] = False
        elif key.startswith("cat:"):
            cat = key[4:]
            p95_lim, p99_lim = DI06_BUDGET_MS.get(cat, (5000.0, 10000.0))
            entry["budget_p95_ms"] = p95_lim
            entry["budget_p99_ms"] = p99_lim
            entry["pass"] = (
                entry["err_rate_pct"] < 1.0
                and entry["p95_ms"] <= p95_lim
                and entry["p99_ms"] <= p99_lim
            )
            if not entry["pass"]:
                summary["di06_pass"] = False
            summary["categories"][cat] = entry
        else:
            summary["endpoints"][key] = entry

    return summary


def print_table(res: dict[str, Any]) -> None:
    ov = res["overall"]
    print(
        f"\n=== SHARE Benchmark ({res['vus']} VUs, {res['duration_s']}s, scope={res['scope']}) ==="
    )
    print(
        f"OVERALL: {ov['count']} reqs | {ov['rps']} RPS | err={ov['err_rate_pct']}% | "
        f"P50={ov['p50_ms']}ms | P95={ov['p95_ms']}ms | P99={ov['p99_ms']}ms | max={ov['max_ms']}ms"
    )
    print(
        f"\n{'Endpoint / Category':24s} {'Count':>7s} {'RPS':>7s} {'Err%':>6s} {'P50ms':>8s} {'P95ms':>8s} {'P99ms':>8s} {'Maxms':>8s} {'DI06':>6s}"
    )
    print("-" * 92)
    for name, e in res["endpoints"].items():
        print(
            f"{name:24s} {e['count']:7d} {e['rps']:7.1f} {e['err_rate_pct']:6.2f} "
            f"{e['p50_ms']:8.1f} {e['p95_ms']:8.1f} {e['p99_ms']:8.1f} {e['max_ms']:8.1f}"
        )
    print("-" * 92)
    for cat, e in res["categories"].items():
        flag = "PASS" if e["pass"] else "FAIL"
        print(
            f"[cat] {cat:18s} {e['count']:7d} {e['rps']:7.1f} {e['err_rate_pct']:6.2f} "
            f"{e['p50_ms']:8.1f} {e['p95_ms']:8.1f} {e['p99_ms']:8.1f} {e['max_ms']:8.1f} {flag:>6s}"
        )


def main() -> None:
    ap = argparse.ArgumentParser(description="SHARE read-mix concurrent benchmark")
    ap.add_argument("--base-url", default="http://127.0.0.1:8000")
    ap.add_argument("--vus", type=int, default=50)
    ap.add_argument("--duration", type=int, default=30)
    ap.add_argument("--scope", default="real", choices=["real", "simulated", "mixed"])
    ap.add_argument("--no-coauthor", action="store_true")
    ap.add_argument("--out", default="", help="Optional JSON output path")
    args = ap.parse_args()

    res = run_benchmark(args.base_url, args.vus, args.duration, args.scope, not args.no_coauthor)
    print_table(res)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(res, f, indent=2, ensure_ascii=False)
        print(f"\nSaved JSON report to {args.out}")


if __name__ == "__main__":
    main()
