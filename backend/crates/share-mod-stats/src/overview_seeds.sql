-- 机构决定学者是否入选，论文和合著次数按年份、领域统计，与全图的节点筛选一致。
WITH authors AS MATERIALIZED (
    SELECT s.id AS scholar_id, s.public_id, a.id AS achievement_id,
           bool_or($4::bigint[] IS NULL OR c.affiliation_org_id = ANY($4)) AS matches_org
    FROM achievements a
    JOIN contributions c ON c.achievement_id = a.id AND c.role_code = 'author' AND c.status = 'confirmed'
    JOIN scholars s ON s.id = c.scholar_id AND s.publication_status = 'published' AND s.data_scope = 'real'
    WHERE a.type = 'paper' AND a.publication_status = 'published' AND a.data_scope = 'real'
      AND ($1::smallint IS NULL OR a.statistical_year >= $1)
      AND ($2::smallint IS NULL OR a.statistical_year <= $2)
      AND ($3::uuid[] IS NULL OR EXISTS (
          SELECT 1 FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($3)
      ))
    GROUP BY s.id, a.id
), eligible AS MATERIALIZED (
    SELECT scholar_id, public_id, count(*) AS paper_count
    FROM authors GROUP BY scholar_id, public_id HAVING bool_or(matches_org)
), members AS MATERIALIZED (
    SELECT a.scholar_id, a.achievement_id, a.public_id,
           count(*) OVER (PARTITION BY a.achievement_id) AS author_count
    FROM authors a JOIN eligible e USING (scholar_id)
), projected_papers AS MATERIALIZED (
    SELECT DISTINCT achievement_id
    FROM members m
    WHERE author_count >= 2
      AND (
          EXISTS (
              SELECT 1 FROM coauthor_edge_evidences e
              WHERE e.data_scope = 'real' AND e.achievement_id = m.achievement_id
          )
          OR EXISTS (
              SELECT 1 FROM coauthor_large_paper_authors l
              WHERE l.data_scope = 'real' AND l.achievement_id = m.achievement_id
          )
      )
), seeds AS MATERIALIZED (
    SELECT m.scholar_id, m.public_id, count(*) AS activity
    FROM members m
    JOIN projected_papers p USING (achievement_id)
    GROUP BY m.scholar_id, m.public_id
    ORDER BY activity DESC, m.public_id LIMIT $5
), large_seeds AS MATERIALIZED (
    SELECT l.scholar_id, l.achievement_id FROM seeds s
    JOIN coauthor_large_paper_authors l ON l.scholar_id = s.scholar_id
    WHERE l.data_scope = 'real'
), evidence AS (
    SELECT s.scholar_id, e.scholar_b_id AS partner_id, e.achievement_id
    FROM seeds s JOIN coauthor_edge_evidences e ON e.scholar_a_id = s.scholar_id
    WHERE e.data_scope = 'real'
    UNION ALL
    SELECT s.scholar_id, e.scholar_a_id, e.achievement_id
    FROM seeds s JOIN coauthor_edge_evidences e ON e.scholar_b_id = s.scholar_id
    WHERE e.data_scope = 'real'
    UNION ALL
    SELECT x.scholar_id, y.scholar_id, x.achievement_id
    FROM large_seeds x JOIN coauthor_large_paper_authors y
      ON y.achievement_id = x.achievement_id AND y.scholar_id <> x.scholar_id
    WHERE y.data_scope = 'real'
), ranked AS (
    SELECT x.public_id AS seed, y.public_id AS partner,
           row_number() OVER (PARTITION BY x.public_id
                              ORDER BY count(DISTINCT e.achievement_id) DESC, y.public_id) AS pos
    FROM evidence e
    JOIN members x ON x.achievement_id = e.achievement_id AND x.scholar_id = e.scholar_id
    JOIN members y ON y.achievement_id = e.achievement_id AND y.scholar_id = e.partner_id
    GROUP BY x.public_id, y.public_id
), partners AS MATERIALIZED (
    SELECT * FROM ranked WHERE pos <= $6
), candidates AS (
    SELECT p.seed, s.activity, array_agg(p.partner ORDER BY p.pos) AS ids
    FROM partners p JOIN seeds s ON s.public_id = p.seed GROUP BY p.seed, s.activity
)
SELECT (SELECT count(*) FROM eligible) AS eligible_scholar_count,
       COALESCE((SELECT jsonb_agg(jsonb_build_array(seed, ids) ORDER BY activity DESC, seed)
                 FROM candidates), '[]') AS candidates,
       COALESCE((SELECT jsonb_object_agg(public_id, paper_count) FROM eligible
                 WHERE public_id IN (SELECT seed FROM partners UNION SELECT partner FROM partners)), '{}') AS paper_counts
