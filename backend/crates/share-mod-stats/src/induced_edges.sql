-- 每位入选学者在同一篇论文上只计一次，按公开编号的顺序配对。
WITH members AS MATERIALIZED (
    SELECT s.public_id AS scholar, a.id AS paper_id, a.public_id AS paper_uuid
    FROM scholars s
    CROSS JOIN LATERAL (
        SELECT DISTINCT c.achievement_id
        FROM contributions c
        WHERE c.scholar_id = s.id AND c.role_code = 'author' AND c.status = 'confirmed'
    ) own
    JOIN achievements a ON a.id = own.achievement_id
    WHERE s.public_id = ANY($1::uuid[]) AND s.data_scope = 'real' AND s.publication_status = 'published'
      AND a.type = 'paper' AND a.publication_status = 'published' AND a.data_scope = 'real'
      AND ($2::smallint IS NULL OR a.statistical_year >= $2)
      AND ($3::smallint IS NULL OR a.statistical_year <= $3)
      AND ($4::uuid[] IS NULL OR EXISTS (
          SELECT 1 FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($4)
      ))
)
SELECT x.scholar AS source_id, y.scholar AS target_id, count(*) AS weight,
       array_agg(x.paper_id ORDER BY x.paper_uuid) AS paper_ids
FROM members x JOIN members y ON x.paper_id = y.paper_id AND x.scholar < y.scholar
GROUP BY x.scholar, y.scholar ORDER BY x.scholar, y.scholar
