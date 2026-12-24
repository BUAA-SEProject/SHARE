WITH entity AS (
    SELECT id, version, title, publication_status AS status,
           concat_ws(' · ', type, statistical_year, venue) AS summary, '{}'::text[] AS aliases
    FROM achievements WHERE $1::text = 'achievement' AND public_id = $2
    UNION ALL
    SELECT id, version, name, publication_status, biography, aliases
    FROM scholars WHERE $1 = 'scholar' AND public_id = $2
    UNION ALL
    SELECT id, version, canonical_name, status, coalesce(country_code, ''), aliases
    FROM organizations WHERE $1 = 'organization' AND public_id = $2
), links AS (
    SELECT c.id, c.public_id, c.achievement_id, c.version, c.raw_name, c.scholar_id,
           c.affiliation_org_id, c.raw_affiliation, c.role_code, c.status, c.author_order
    FROM entity e JOIN contributions c ON
        ($1 = 'achievement' AND c.achievement_id = e.id)
        OR ($1 = 'scholar' AND c.scholar_id = e.id AND c.status = 'confirmed')
        OR ($1 = 'organization' AND c.affiliation_org_id = e.id)
), relations AS (
    SELECT ao.public_id, ao.achievement_id, ao.organization_id,
           ao.raw_organization_name, ao.role_code, ao.confirmed
    FROM entity e JOIN achievement_organizations ao ON
        ($1 = 'achievement' AND ao.achievement_id = e.id)
        OR ($1 = 'organization' AND ao.organization_id = e.id)
), works AS (
    SELECT id FROM entity WHERE $1 = 'achievement'
    UNION SELECT achievement_id FROM links
    UNION SELECT achievement_id FROM relations
), orgs AS (
    SELECT public_id AS relation_id, organization_id, raw_organization_name AS name,
           role_code AS role, confirmed FROM relations
    UNION
    SELECT NULL, affiliation_org_id, raw_affiliation, 'affiliation', affiliation_org_id IS NOT NULL
    FROM links WHERE affiliation_org_id IS NOT NULL OR raw_affiliation IS NOT NULL
)
SELECT jsonb_build_object(
    'entity_type', $1, 'id', $2::uuid, 'version', e.version, 'title', e.title,
    'status', e.status, 'summary', e.summary, 'aliases', e.aliases,
    'organizations', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
            'id', o.public_id, 'name', coalesce(o.canonical_name, r.name),
            'relation_id', r.relation_id, 'role', r.role, 'confirmed', r.confirmed
        ) ORDER BY o.canonical_name, r.name, r.relation_id)
        FROM orgs r LEFT JOIN organizations o ON o.id = r.organization_id
    ), '[]'),
    -- 与拆分接口 source_person_mapping_id 使用同一来源和外部作者键。
    'source_person_mapping_ids', ARRAY(
        SELECT substr(encode(sha256(convert_to('scholar_source_mapping:' || d.public_id::text || ':' ||
                   m.external_author_key, 'UTF8')), 'hex'), 1, 32)::uuid
        FROM scholar_source_mappings m JOIN data_sources d ON d.id=m.source_id
        WHERE $1='scholar' AND m.scholar_id=e.id AND m.status='active'
        ORDER BY m.source_id,m.external_author_key
    ),
    'source_records', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
            'id', r.public_id, 'version', r.content_version, 'source_name', d.name,
            'title', a.title, 'quality_status', r.quality_status
        ) ORDER BY r.fetched_at DESC, r.id DESC)
        FROM works w JOIN achievements a ON a.id = w.id
        JOIN source_records r ON r.achievement_id = w.id
        JOIN data_sources d ON d.id = r.source_id
    ), '[]'),
    'contributions', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
            'id', c.public_id, 'version', c.version, 'raw_name', c.raw_name,
            'scholar_id', s.public_id, 'scholar_name', s.name,
            'affiliation_name', coalesce(o.canonical_name, c.raw_affiliation),
            'role', c.role_code, 'confirmed', c.status = 'confirmed'
        ) ORDER BY c.achievement_id, c.author_order, c.id)
        FROM links c LEFT JOIN scholars s ON s.id = c.scholar_id
        LEFT JOIN organizations o ON o.id = c.affiliation_org_id
    ), '[]'),
    'field_decisions', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
            'field_name', f.field_name, 'source_type', f.value_kind, 'value', f.field_value
        ) ORDER BY f.field_name)
        FROM field_decisions f WHERE f.target_type = $1 AND f.target_public_id = $2 AND f.active
    ), '[]')
) FROM entity e
