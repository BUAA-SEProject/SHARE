-- 小论文每对作者只存一个方向。大论文先缩小到已选学者，再在同一篇内配对。
WITH selected AS MATERIALIZED (
    SELECT id, public_id FROM scholars
    WHERE public_id = ANY($1::uuid[]) AND data_scope = 'real' AND publication_status = 'published'
), small_evidence AS (
    SELECT x.id AS left_id, y.id AS right_id, x.public_id AS left_uuid, y.public_id AS right_uuid,
           e.achievement_id
    FROM selected x
    JOIN coauthor_edge_evidences e ON e.scholar_a_id = x.id AND e.data_scope = 'real'
    JOIN selected y ON y.id = e.scholar_b_id
), large_members AS MATERIALIZED (
    SELECT l.achievement_id, l.scholar_id, s.public_id
    FROM selected s JOIN coauthor_large_paper_authors l ON l.scholar_id = s.id
    WHERE l.data_scope = 'real'
), large_evidence AS (
    SELECT x.scholar_id, y.scholar_id, x.public_id, y.public_id, x.achievement_id
    FROM large_members x JOIN large_members y
      ON y.achievement_id = x.achievement_id AND x.scholar_id < y.scholar_id
), verified AS (
    SELECT DISTINCT LEAST(e.left_uuid, e.right_uuid) AS source_id,
           GREATEST(e.left_uuid, e.right_uuid) AS target_id, a.id AS paper_id, a.public_id AS paper_uuid
    FROM (SELECT * FROM small_evidence UNION ALL SELECT * FROM large_evidence) e
    JOIN achievements a ON a.id = e.achievement_id
    WHERE a.type = 'paper' AND a.publication_status = 'published' AND a.data_scope = 'real'
      AND ($2::smallint IS NULL OR a.statistical_year >= $2)
      AND ($3::smallint IS NULL OR a.statistical_year <= $3)
      AND ($4::uuid[] IS NULL OR EXISTS (
          SELECT 1 FROM achievement_classifications ac
          JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($4)
      ))
      AND EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id = a.id
                  AND c.scholar_id = e.left_id AND c.role_code = 'author' AND c.status = 'confirmed')
      AND EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id = a.id
                  AND c.scholar_id = e.right_id AND c.role_code = 'author' AND c.status = 'confirmed')
)
SELECT source_id, target_id, count(*) AS weight, array_agg(paper_id ORDER BY paper_uuid) AS paper_ids
FROM verified GROUP BY source_id, target_id ORDER BY source_id, target_id
