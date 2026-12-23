WITH eligible AS MATERIALIZED (
    SELECT a.id, a.data_scope, a.statistical_year
    FROM achievements a
    WHERE a.public_id = ANY($2::uuid[])
      AND a.type = 'paper'
      AND a.publication_status = 'published'
      AND a.data_scope = ANY($1::text[])
      AND (a.statistical_year IS NULL OR a.statistical_year <= EXTRACT(YEAR FROM CURRENT_DATE))
), authors AS MATERIALIZED (
    SELECT a.id AS achievement_id, s.id AS scholar_id,
           COALESCE(array_agg(DISTINCT c.affiliation_org_id)
               FILTER (WHERE c.affiliation_org_id IS NOT NULL), '{}') AS org_ids
    FROM eligible a JOIN contributions c ON c.achievement_id = a.id
    JOIN scholars s ON s.id = c.scholar_id
    WHERE s.publication_status = 'published'
      AND c.role_code = 'author' AND c.status = 'confirmed'
    GROUP BY a.id, s.id
), paper_topics AS (
    SELECT ac.achievement_id, array_agg(DISTINCT t.public_id) AS ids
    FROM eligible a JOIN achievement_classifications ac ON ac.achievement_id = a.id
    JOIN topics t ON t.id = ac.topic_id
    WHERE t.active
    GROUP BY ac.achievement_id
)
INSERT INTO coauthor_edge_evidences
    (scholar_a_id, scholar_b_id, achievement_id, data_scope, stat_year, topic_ids, org_ids_a, org_ids_b)
SELECT left_author.scholar_id, right_author.scholar_id, a.id, a.data_scope, a.statistical_year,
       COALESCE(topics.ids, '{}'), left_author.org_ids, right_author.org_ids
FROM eligible a JOIN authors left_author ON left_author.achievement_id = a.id
JOIN authors right_author ON right_author.achievement_id = a.id
                         AND left_author.scholar_id < right_author.scholar_id
LEFT JOIN paper_topics topics ON topics.achievement_id = a.id
ON CONFLICT (scholar_a_id, scholar_b_id, achievement_id) DO UPDATE
SET data_scope = EXCLUDED.data_scope, stat_year = EXCLUDED.stat_year, topic_ids = EXCLUDED.topic_ids,
    org_ids_a = EXCLUDED.org_ids_a, org_ids_b = EXCLUDED.org_ids_b, updated_at = CURRENT_TIMESTAMP
