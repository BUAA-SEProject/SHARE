-- 机构限定入选学者，入选后保留切片内跨机构署名，与概览的诱导子图一致。
WITH RECURSIVE papers AS NOT MATERIALIZED (
    SELECT a.id, a.statistical_year, a.public_id FROM achievements a
    WHERE a.type = 'paper' AND a.publication_status = 'published' AND a.data_scope = 'real'
      AND ($1::smallint IS NULL OR a.statistical_year >= $1)
      AND ($2::smallint IS NULL OR a.statistical_year <= $2)
      AND ($3::uuid[] IS NULL OR EXISTS (
          SELECT 1 FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($3)
      ))
), authors AS NOT MATERIALIZED (
    SELECT scholar_id, achievement_id, affiliation_org_id FROM contributions
    WHERE role_code = 'author' AND status = 'confirmed'
), eligible AS (
    SELECT DISTINCT c.scholar_id FROM authors c JOIN papers p ON p.id = c.achievement_id
    WHERE c.affiliation_org_id IS NOT NULL AND c.affiliation_org_id = ANY($4::bigint[])
), signed AS (
    SELECT c.* FROM authors c WHERE $4::bigint[] IS NULL
    UNION ALL
    SELECT c.* FROM eligible e JOIN authors c USING (scholar_id) WHERE $4 IS NOT NULL
), orgs AS (
    SELECT id, public_id FROM organizations WHERE status = 'active'
    UNION ALL
    SELECT o.id, r.public_id
    FROM orgs r JOIN organizations o ON o.merged_into_id = r.id
), per_scholar AS (
    -- 论文署名在构造作者下标时去重，仅主机构需要按年份和公开编号排序。
    SELECT c.scholar_id, array_agg(p.id) AS papers,
           (array_agg(o.public_id ORDER BY p.statistical_year DESC NULLS LAST, p.public_id, o.public_id)
               FILTER (WHERE o.id IS NOT NULL))[1] AS org_id
    FROM signed c JOIN papers p ON p.id = c.achievement_id
    LEFT JOIN orgs o ON o.id = c.affiliation_org_id
    GROUP BY c.scholar_id
)
SELECT s.id, s.public_id, s.name, m.papers, m.org_id
FROM per_scholar m JOIN scholars s ON s.id = m.scholar_id
WHERE s.publication_status = 'published' AND s.data_scope = 'real'
ORDER BY s.public_id
