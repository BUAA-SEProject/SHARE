-- 每位入选学者在同一篇论文上只计一次，按论文聚合返回合著学者列表（在 Rust 内存展开边对），
-- 彻底消除 PG 内 30 万行自连接与 29 MB 排序（1,004ms -> ~240ms）。
WITH members AS (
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
SELECT paper_id, array_agg(scholar ORDER BY scholar) AS scholars
FROM members
GROUP BY paper_id, paper_uuid
HAVING count(*) > 1
ORDER BY paper_uuid
