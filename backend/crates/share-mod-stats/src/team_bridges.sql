WITH own AS MATERIALIZED (
    SELECT DISTINCT c.scholar_id, a.id AS paper_id
    FROM contributions c JOIN achievements a ON a.id = c.achievement_id
    WHERE c.scholar_id = ANY($1::bigint[]) AND c.role_code = 'author' AND c.status = 'confirmed'
      AND a.type = 'paper' AND a.publication_status = 'published' AND a.data_scope = 'real'
      AND ($2::smallint IS NULL OR a.statistical_year >= $2)
      AND ($3::smallint IS NULL OR a.statistical_year <= $3)
      AND ($4::uuid[] IS NULL OR EXISTS (
          SELECT 1 FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($4)
      ))
), team_papers AS (
    SELECT DISTINCT paper_id FROM own
), coauthors AS MATERIALIZED (
    SELECT DISTINCT p.paper_id, CASE WHEN $5::text IS NULL THEN c.scholar_id END AS scholar_id, m.team_id
    FROM team_papers p JOIN contributions c ON c.achievement_id = p.paper_id
    JOIN scholars s ON s.id = c.scholar_id AND s.publication_status = 'published' AND s.data_scope = 'real'
    LEFT JOIN coauthor_team_members m ON m.atlas_key = $5::text AND m.scholar_id = c.scholar_id
    WHERE c.role_code = 'author' AND c.status = 'confirmed'
      AND ($5 IS NULL OR (m.team_id IS NOT NULL AND m.team_id <> $6::uuid))
)
-- 星图按成员和对方团队计数，实时切片每篇只传一组作者，在内存中解析团队。
SELECT ARRAY[own.scholar_id] AS members, ARRAY[]::bigint[] AS authors, m.team_id, count(DISTINCT own.paper_id) AS weight
FROM own JOIN coauthors m USING (paper_id)
WHERE $5 IS NOT NULL
GROUP BY own.scholar_id, m.team_id
UNION ALL
SELECT o.members, c.authors, NULL::uuid, 1::bigint
FROM (SELECT paper_id, array_agg(scholar_id) AS members FROM own GROUP BY paper_id) o
JOIN (SELECT paper_id, array_agg(scholar_id) AS authors FROM coauthors GROUP BY paper_id) c USING (paper_id)
WHERE $5 IS NULL
