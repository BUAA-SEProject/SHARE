SELECT jsonb_build_object(
    'id', a.public_id, 'type', 'paper', 'title', a.title,
    'statistical_year', a.statistical_year, 'date_precision', a.date_precision,
    'data_scope', a.data_scope, 'updated_at', a.updated_at,
    'type_details', jsonb_build_object(
        'type', 'paper', 'paper_kind', COALESCE(a.type_details->>'paper_kind', 'article'),
        'doi', a.doi, 'venue', a.venue,
        'published_on', a.type_details->>'published_on', 'abstract', a.type_details->>'abstract',
        'open_access_url', a.type_details->>'open_access_url'
    ),
    'identifiers', jsonb_strip_nulls(jsonb_build_object('doi', a.doi, 'primary_identifier', a.primary_identifier)),
    'authors_display', COALESCE((
        SELECT jsonb_agg(c.raw_name ORDER BY c.author_order, c.id)
        FROM contributions c
        WHERE c.achievement_id = a.id AND c.role_code = 'author' AND c.status <> 'rejected'
    ), '[]'),
    'confirmed_scholars', COALESCE((
        SELECT jsonb_agg(jsonb_build_object('id', s.public_id, 'name', s.name, 'role', 'author') ORDER BY s.public_id)
        FROM scholars s WHERE s.publication_status = 'published' AND s.data_scope = a.data_scope
          AND EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id = a.id
                      AND c.scholar_id = s.id AND c.role_code = 'author' AND c.status = 'confirmed')
    ), '[]'),
    'organization_relations', COALESCE((
        SELECT jsonb_agg(jsonb_build_object('role', ao.role_code, 'id', o.public_id,
                                           'name', COALESCE(o.canonical_name, ao.raw_organization_name)) ORDER BY ao.id)
        FROM achievement_organizations ao LEFT JOIN organizations o ON o.id = ao.organization_id
        WHERE ao.achievement_id = a.id AND ao.confirmed
    ), '[]'),
    'classifications', COALESCE((
        SELECT jsonb_agg(jsonb_build_object('system', t.system, 'version', t.system_version,
                                           'code', t.code, 'name', t.name) ORDER BY t.public_id)
        FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
        WHERE ac.achievement_id = a.id
    ), '[]'),
    'keywords', a.keywords,
    'source_refs', COALESCE((
        SELECT jsonb_agg(jsonb_build_object('public_url', sr.source_url, 'source_name', ds.name,
                                           'captured_at', sr.fetched_at) ORDER BY sr.id)
        FROM source_records sr JOIN data_sources ds ON ds.id = sr.source_id
        WHERE sr.achievement_id = a.id AND sr.data_scope = a.data_scope
          AND sr.quality_status = 'normalized' AND sr.source_url ~ '^https://[^[:space:]]+$'
          AND length(sr.source_url) <= 2048
    ), '[]')
)
FROM unnest($1::bigint[]) WITH ORDINALITY wanted(id, position)
JOIN achievements a ON a.id = wanted.id
JOIN scholars sa ON sa.public_id = $2 AND sa.publication_status = 'published'
JOIN scholars sb ON sb.public_id = $3 AND sb.publication_status = 'published'
WHERE a.type = 'paper' AND a.publication_status = 'published'
  AND (EXISTS (
          SELECT 1 FROM coauthor_edge_evidences e
          WHERE e.achievement_id = a.id AND e.scholar_a_id = LEAST(sa.id, sb.id)
            AND e.scholar_b_id = GREATEST(sa.id, sb.id)
       ) OR EXISTS (
          SELECT 1 FROM coauthor_large_paper_authors x
          JOIN coauthor_large_paper_authors y ON y.achievement_id = x.achievement_id
          WHERE x.achievement_id = a.id AND x.scholar_id = sa.id AND y.scholar_id = sb.id
       ))
  AND EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id = a.id
              AND c.scholar_id = sa.id AND c.role_code = 'author' AND c.status = 'confirmed')
  AND EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id = a.id
              AND c.scholar_id = sb.id AND c.role_code = 'author' AND c.status = 'confirmed')
ORDER BY wanted.position
