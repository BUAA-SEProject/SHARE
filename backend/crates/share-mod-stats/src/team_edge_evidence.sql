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
WHERE a.type = 'paper' AND a.publication_status = 'published' AND a.data_scope = 'real'
  AND ($4::smallint IS NULL OR a.statistical_year >= $4)
  AND ($5::smallint IS NULL OR a.statistical_year <= $5)
  AND ($6::uuid[] IS NULL OR EXISTS (
      SELECT 1 FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
      WHERE ac.achievement_id = a.id AND t.public_id = ANY($6)
  ))
  AND EXISTS (
      SELECT 1 FROM contributions c JOIN scholars s ON s.id = c.scholar_id
      WHERE c.achievement_id = a.id AND c.role_code = 'author' AND c.status = 'confirmed'
        AND s.publication_status = 'published' AND s.data_scope = 'real'
        -- 机构限定学者在当前切片内的入选资格，合著论文本身可以有不同的署名机构。
        AND ($7::bigint[] IS NULL OR EXISTS (
            SELECT 1 FROM contributions co JOIN achievements ap ON ap.id = co.achievement_id
            WHERE co.scholar_id = s.id AND co.role_code = 'author' AND co.status = 'confirmed'
              AND co.affiliation_org_id = ANY($7)
              AND ap.type = 'paper' AND ap.publication_status = 'published' AND ap.data_scope = 'real'
              AND ($4::smallint IS NULL OR ap.statistical_year >= $4)
              AND ($5::smallint IS NULL OR ap.statistical_year <= $5)
              AND ($6::uuid[] IS NULL OR EXISTS (
                  SELECT 1 FROM achievement_classifications ac2 JOIN topics t2 ON t2.id = ac2.topic_id
                  WHERE ac2.achievement_id = ap.id AND t2.public_id = ANY($6)
              ))
        ))
      HAVING bool_or(s.id = ANY($2::bigint[])) AND bool_or(s.id = ANY($3::bigint[]))
  )
ORDER BY wanted.position
