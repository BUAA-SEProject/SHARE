-- 未公开或已不存在的目标保留请求 ID，空文档表示删除。
SELECT target.public_id, CASE WHEN a.id IS NOT NULL THEN jsonb_build_object(
    'public_id', a.public_id, 'type', a.type, 'data_scope', a.data_scope,
    'publication_status', a.publication_status, 'statistical_year', a.statistical_year,
    'has_year', a.statistical_year IS NOT NULL, 'doi', a.doi,
    'primary_identifier', ARRAY(
        SELECT a.primary_identifier::text WHERE a.primary_identifier IS NOT NULL
        UNION SELECT a.type_details->>'application_number' WHERE a.type = 'patent'
        UNION SELECT a.type_details->>'approval_number' WHERE a.type = 'project'
        UNION SELECT a.type_details->>'official_entry_id' WHERE a.type = 'award'
        UNION SELECT jsonb_array_elements_text(a.type_details->'publication_numbers')
              WHERE a.type = 'patent' AND jsonb_typeof(a.type_details->'publication_numbers') = 'array'
        UNION SELECT pv.publication_number FROM patent_publication_versions pv WHERE pv.achievement_id = a.id
    ),
    'normalized_title', a.normalized_title, 'title', a.title, 'keywords', a.keywords, 'venue', a.venue,
    'author_names', ARRAY(SELECT raw_name FROM contributions WHERE achievement_id = a.id
                          ORDER BY author_order NULLS LAST, id),
    'scholar_ids', ARRAY(SELECT DISTINCT s.public_id FROM contributions c JOIN scholars s ON s.id = c.scholar_id
                         WHERE c.achievement_id = a.id AND c.status = 'confirmed' AND s.publication_status = 'published'),
    'topic_ids', ARRAY(SELECT t.public_id FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
                       WHERE ac.achievement_id = a.id),
    'organization_ids', org.ids, 'organization_roles', org.roles,
    'source_names', ARRAY(SELECT DISTINCT d.name FROM source_records r JOIN data_sources d ON d.id = r.source_id
                          WHERE r.achievement_id = a.id ORDER BY d.name),
    'source_version', a.version, 'updated_at', a.updated_at
) END
FROM unnest($1::uuid[]) target(public_id)
LEFT JOIN achievements a ON a.public_id = target.public_id AND a.publication_status = 'published'
LEFT JOIN LATERAL (
    SELECT COALESCE(array_agg(o.public_id) FILTER (WHERE o.public_id IS NOT NULL), '{}') AS ids,
           COALESCE(jsonb_agg(jsonb_build_object('organization_id', o.public_id, 'role', ao.role_code,
               'name', COALESCE(o.canonical_name, ao.raw_organization_name)) ORDER BY ao.id), '[]') AS roles
    FROM achievement_organizations ao LEFT JOIN organizations o ON o.id = ao.organization_id
    WHERE ao.achievement_id = a.id
) org ON true
