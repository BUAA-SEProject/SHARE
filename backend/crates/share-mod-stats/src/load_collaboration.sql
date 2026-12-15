WITH papers AS MATERIALIZED (
    SELECT a.id, a.public_id, a.data_scope
    FROM achievements a
    WHERE a.type = 'paper' AND a.publication_status = 'published'
      AND ($1 = 'mixed' OR a.data_scope = $1)
      AND ($2::smallint IS NULL OR a.statistical_year >= $2)
      AND ($3::smallint IS NULL OR a.statistical_year <= $3)
      AND (cardinality($4::uuid[]) = 0 OR EXISTS (
          SELECT 1 FROM achievement_classifications ac
          JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($4)
      ))
), authors AS MATERIALIZED (
    SELECT DISTINCT c.achievement_id, c.scholar_id, c.affiliation_org_id
    FROM contributions c JOIN papers p ON p.id = c.achievement_id
    WHERE c.role_code = 'author' AND c.status = 'confirmed'
), nodes AS MATERIALIZED (
    SELECT s.id AS internal_id, s.public_id AS id, s.name
    FROM scholars s
    WHERE s.publication_status = 'published'
      AND ($1 = 'mixed' OR s.data_scope = $1)
      AND EXISTS (
        SELECT 1 FROM authors a WHERE a.scholar_id = s.id
           AND (cardinality($5::uuid[]) = 0 OR EXISTS (
               SELECT 1 FROM organizations o
               WHERE o.id = a.affiliation_org_id AND o.public_id = ANY($5)
           ))
      )
    LIMIT $6
), edges AS (
    SELECT na.id AS source_id, nb.id AS target_id,
           array_agg(p.id ORDER BY p.public_id) AS paper_ids,
           count(*) FILTER (WHERE p.data_scope = 'real') AS real_count,
           count(*) FILTER (WHERE p.data_scope = 'simulated') AS simulated_count
    FROM coauthor_edge_evidences e
    JOIN papers p ON p.id = e.achievement_id
    JOIN nodes na ON na.internal_id = e.scholar_a_id
    JOIN nodes nb ON nb.internal_id = e.scholar_b_id
    WHERE (SELECT count(*) FROM nodes) < $6
      AND EXISTS (SELECT 1 FROM authors a WHERE a.achievement_id = p.id AND a.scholar_id = e.scholar_a_id)
      AND EXISTS (SELECT 1 FROM authors a WHERE a.achievement_id = p.id AND a.scholar_id = e.scholar_b_id)
    GROUP BY na.id, nb.id
    LIMIT $7
)
SELECT
    COALESCE((SELECT jsonb_agg(jsonb_build_object('id', id, 'name', name) ORDER BY id) FROM nodes), '[]') AS nodes,
    COALESCE((SELECT jsonb_agg(to_jsonb(edges)) FROM edges), '[]') AS edges,
    count(*) FILTER (WHERE p.data_scope = 'real') AS real_count,
    count(*) FILTER (WHERE p.data_scope = 'simulated') AS simulated_count,
    (SELECT COALESCE(max(id), 0) FROM outbox_events
     WHERE priority = $8 AND object_kind IN ('achievement', 'scholar')) AS visibility_version,
    CURRENT_TIMESTAMP AS cutoff_at
FROM papers p
WHERE EXISTS (SELECT 1 FROM authors a JOIN nodes n ON n.internal_id = a.scholar_id WHERE a.achievement_id = p.id)
