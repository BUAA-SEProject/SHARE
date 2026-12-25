#!/usr/bin/env python3
"""P0-4 A/B consistency & speedup verification: legacy coauthor_edge_evidences vs direct contributions self-join."""
import subprocess
import sys
import time

PG_CTR = sys.argv[1] if len(sys.argv) > 1 else "share-dev-postgres-1"


def psql(sql: str) -> str:
    cmd = ["docker", "exec", "-i", PG_CTR, "psql", "-U", "share_dev", "-d", "share", "-At", "-F", "|"]
    out = subprocess.check_output(cmd, input=sql.encode("utf-8"))
    return out.decode("utf-8").strip()


def main():
    # Pick 10 prolific scholars + 5 scholars on >50-author papers + 10 random published real scholars
    scholars = psql("""
        WITH prolific AS (
            SELECT s.public_id, count(*) AS cnt
            FROM contributions c JOIN scholars s ON s.id = c.scholar_id
            JOIN achievements a ON a.id = c.achievement_id
            WHERE c.status='confirmed' AND c.role_code='author'
              AND s.publication_status='published' AND s.data_scope='real'
              AND a.publication_status='published' AND a.type='paper' AND a.data_scope='real'
            GROUP BY s.public_id ORDER BY cnt DESC LIMIT 10
        ), large_p AS (
            SELECT DISTINCT s.public_id
            FROM coauthor_large_paper_authors l JOIN scholars s ON s.id = l.scholar_id
            WHERE l.data_scope='real' AND s.publication_status='published'
            LIMIT 5
        ), sample_s AS (
            SELECT s.public_id
            FROM scholars s
            WHERE s.publication_status='published' AND s.data_scope='real'
              AND EXISTS (SELECT 1 FROM contributions c WHERE c.scholar_id=s.id AND c.status='confirmed' AND c.role_code='author')
            ORDER BY s.id DESC LIMIT 10
        )
        SELECT DISTINCT public_id FROM (
            SELECT public_id FROM prolific
            UNION ALL SELECT public_id FROM large_p
            UNION ALL SELECT public_id FROM sample_s
        ) u;
    """).splitlines()

    print(f"=== P0-4 A/B Consistency Check ({len(scholars)} scholars: prolific + >50-author + sample) ===")
    old_total_ms = 0.0
    new_total_ms = 0.0
    mismatches = 0

    for sid in scholars:
        if not sid:
            continue
        old_sql = f"""
            SELECT DISTINCT dst.public_id, a.public_id
            FROM scholars src
            CROSS JOIN LATERAL (
                SELECT scholar_b_id AS partner_id, achievement_id FROM coauthor_edge_evidences WHERE data_scope='real' AND scholar_a_id=src.id
                UNION ALL
                SELECT scholar_a_id, achievement_id FROM coauthor_edge_evidences WHERE data_scope='real' AND scholar_b_id=src.id
                UNION ALL
                SELECT partner.scholar_id, own.achievement_id
                FROM coauthor_large_paper_authors own
                JOIN coauthor_large_paper_authors partner ON partner.achievement_id=own.achievement_id AND partner.scholar_id<>own.scholar_id
                WHERE own.data_scope='real' AND own.scholar_id=src.id
            ) e
            JOIN achievements a ON a.id=e.achievement_id
            JOIN scholars dst ON dst.id=e.partner_id
            WHERE src.public_id='{sid}' AND src.publication_status='published' AND dst.publication_status='published'
              AND a.publication_status='published' AND a.type='paper'
              AND src.data_scope='real' AND dst.data_scope='real' AND a.data_scope='real'
              AND EXISTS (
                  SELECT 1 FROM contributions own JOIN contributions other ON other.achievement_id=own.achievement_id
                  WHERE own.achievement_id=a.id AND own.scholar_id=src.id AND other.scholar_id=dst.id
                    AND own.status='confirmed' AND own.role_code='author'
                    AND other.status='confirmed' AND other.role_code='author'
              )
            ORDER BY 1, 2;
        """
        new_sql = f"""
            SELECT DISTINCT dst.public_id, a.public_id,
                   (EXISTS(SELECT 1 FROM coauthor_edge_evidences e WHERE e.achievement_id=a.id AND e.data_scope='real')
                    OR EXISTS(SELECT 1 FROM coauthor_large_paper_authors l WHERE l.achievement_id=a.id AND l.data_scope='real'))::text
            FROM scholars src
            JOIN contributions own ON own.scholar_id=src.id AND own.status='confirmed' AND own.role_code='author'
            JOIN achievements a ON a.id=own.achievement_id
            JOIN contributions other ON other.achievement_id=a.id AND other.status='confirmed' AND other.role_code='author' AND other.scholar_id<>src.id
            JOIN scholars dst ON dst.id=other.scholar_id
            WHERE src.public_id='{sid}' AND src.publication_status='published' AND dst.publication_status='published'
              AND a.publication_status='published' AND a.type='paper'
              AND src.data_scope='real' AND dst.data_scope='real' AND a.data_scope='real'
            ORDER BY 1, 2;
        """
        t0 = time.perf_counter()
        old_rows = set(filter(None, psql(old_sql).splitlines()))
        old_ms = (time.perf_counter() - t0) * 1000.0
        t0 = time.perf_counter()
        new_raw = list(filter(None, psql(new_sql).splitlines()))
        new_ms = (time.perf_counter() - t0) * 1000.0
        new_rows = set()
        settled_new_rows = set()
        for line in new_raw:
            parts = line.split("|")
            key = f"{parts[0]}|{parts[1]}"
            new_rows.add(key)
            if len(parts) > 2 and parts[2] == "t":
                settled_new_rows.add(key)
        old_total_ms += old_ms
        new_total_ms += new_ms
        only_old = len(old_rows - new_rows)
        only_new_settled = len(settled_new_rows - old_rows)
        only_new_unprojected = len(new_rows - settled_new_rows - old_rows)
        if only_old or only_new_settled:
            mismatches += 1
            print(f"  DIFF {sid}: old={len(old_rows)} new={len(new_rows)} only_old={only_old} only_new_settled={only_new_settled} lag_unproj={only_new_unprojected} ({old_ms:.1f}ms -> {new_ms:.1f}ms)")
        else:
            lag_note = f" (+{only_new_unprojected} fresher unprojected)" if only_new_unprojected else ""
            print(f"  OK   {sid}: edges={len(new_rows):6d}  old={old_ms:7.1f}ms  new={new_ms:6.1f}ms  speedup={old_ms/max(new_ms,0.1):5.1f}x{lag_note}")

    print(f"=== SUMMARY: checked={len(scholars)} mismatches={mismatches} old_total={old_total_ms:.1f}ms new_total={new_total_ms:.1f}ms overall_speedup={old_total_ms/max(new_total_ms,0.1):.1f}x ===")
    sys.exit(0 if mismatches == 0 else 1)


if __name__ == "__main__":
    main()
