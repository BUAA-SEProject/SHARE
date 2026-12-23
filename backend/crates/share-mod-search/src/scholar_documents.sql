SELECT target.public_id, CASE WHEN s.id IS NOT NULL THEN jsonb_build_object(
    'public_id', s.public_id, 'name', s.name, 'normalized_name', s.normalized_name, 'orcid', s.orcid,
    'aliases', s.aliases, 'aliases_exact', s.aliases, 'publication_status', s.publication_status,
    'data_scope', s.data_scope, 'source_version', s.version, 'updated_at', s.updated_at,
    'claim_state', CASE WHEN EXISTS (SELECT 1 FROM ownership_bindings b
        WHERE b.scholar_id = s.id AND b.status = 'active') THEN 'claimed' ELSE 'unclaimed' END,
    'research_directions', works.directions,
    'affiliation_names', works.names, 'source_affiliation_and_years', works.years,
    'latest_year', works.latest, 'achievement_count', works.total, 'confirmed_works', works.docs
) END
FROM unnest($1::uuid[]) target(public_id)
LEFT JOIN scholars s ON s.public_id = target.public_id AND s.publication_status = 'published'
LEFT JOIN LATERAL (
    WITH signed AS MATERIALIZED (
        SELECT a.id, a.statistical_year, org.public_id AS org_id, org.canonical_name, c.raw_affiliation
        FROM contributions c JOIN achievements a ON a.id = c.achievement_id
        LEFT JOIN organizations org ON org.id = c.affiliation_org_id
        WHERE c.scholar_id = s.id AND c.status = 'confirmed' AND a.publication_status = 'published'
    ), grouped AS (
        SELECT id, array_agg(DISTINCT org_id) FILTER (WHERE org_id IS NOT NULL) AS affiliations
        FROM signed GROUP BY id
    )
    SELECT count(*) AS total, max(a.statistical_year) AS latest,
           ARRAY(SELECT t.name FROM topics t WHERE t.public_id = ANY(s.display_topic_ids) AND t.active
                 UNION
                 SELECT t.name FROM grouped g JOIN achievement_classifications ac ON ac.achievement_id = g.id
                 JOIN topics t ON t.id = ac.topic_id WHERE t.active AND cardinality(s.display_topic_ids) = 0
           ) AS directions,
           ARRAY(SELECT canonical_name FROM signed WHERE canonical_name IS NOT NULL
                 UNION SELECT raw_affiliation FROM signed WHERE raw_affiliation IS NOT NULL) AS names,
           ARRAY(SELECT DISTINCT concat_ws('/', COALESCE(raw_affiliation, canonical_name), statistical_year)
                 FROM signed WHERE raw_affiliation IS NOT NULL OR canonical_name IS NOT NULL ORDER BY 1) AS years,
           COALESCE(jsonb_agg(jsonb_build_object(
               'achievement_id', a.public_id, 'title', a.title, 'type', a.type, 'statistical_year', a.statistical_year,
               'topic_ids', ARRAY(SELECT t.public_id FROM achievement_classifications ac
                                  JOIN topics t ON t.id = ac.topic_id WHERE ac.achievement_id = a.id),
               'organization_ids', ARRAY(SELECT DISTINCT o.public_id FROM achievement_organizations ao
                                         JOIN organizations o ON o.id = ao.organization_id WHERE ao.achievement_id = a.id),
               'affiliation_org_id', CASE WHEN cardinality(g.affiliations) = 1 THEN to_jsonb(g.affiliations[1])
                                          ELSE to_jsonb(g.affiliations) END
           ) ORDER BY a.statistical_year DESC NULLS LAST, a.public_id), '[]') AS docs
    FROM grouped g JOIN achievements a ON a.id = g.id
) works ON true
