-- 集合化批量装配成果检索文档：消除 5 处逐行关联 SubPlan，未公开或不存在的目标返回 NULL 表示删除。
WITH target_works AS MATERIALIZED (
    SELECT target.public_id, a.id, a.type, a.data_scope, a.publication_status,
           a.statistical_year, a.doi, a.primary_identifier, a.type_details,
           a.normalized_title, a.title, a.keywords, a.venue, a.version, a.updated_at
    FROM unnest($1::uuid[]) target(public_id)
    LEFT JOIN achievements a ON a.public_id = target.public_id AND a.publication_status = 'published'
), work_authors AS MATERIALIZED (
    SELECT c.achievement_id,
           array_agg(c.raw_name ORDER BY c.author_order NULLS LAST, c.id) AS author_names,
           COALESCE(array_agg(DISTINCT s.public_id) FILTER (
               WHERE c.status = 'confirmed' AND s.publication_status = 'published'
           ), '{}'::uuid[]) AS scholar_ids
    FROM target_works tw
    JOIN contributions c ON c.achievement_id = tw.id
    LEFT JOIN scholars s ON s.id = c.scholar_id
    WHERE tw.id IS NOT NULL
    GROUP BY c.achievement_id
), work_topics AS MATERIALIZED (
    SELECT ac.achievement_id, array_agg(t.public_id) AS topic_ids
    FROM target_works tw
    JOIN achievement_classifications ac ON ac.achievement_id = tw.id
    JOIN topics t ON t.id = ac.topic_id
    WHERE tw.id IS NOT NULL
    GROUP BY ac.achievement_id
), work_orgs AS MATERIALIZED (
    SELECT ao.achievement_id,
           COALESCE(array_agg(o.public_id) FILTER (WHERE o.public_id IS NOT NULL), '{}'::uuid[]) AS ids,
           COALESCE(jsonb_agg(jsonb_build_object(
               'organization_id', o.public_id,
               'role', ao.role_code,
               'name', COALESCE(o.canonical_name, ao.raw_organization_name)
           ) ORDER BY ao.id), '[]'::jsonb) AS roles
    FROM target_works tw
    JOIN achievement_organizations ao ON ao.achievement_id = tw.id
    LEFT JOIN organizations o ON o.id = ao.organization_id
    WHERE tw.id IS NOT NULL
    GROUP BY ao.achievement_id
), work_sources AS MATERIALIZED (
    SELECT r.achievement_id,
           array_agg(DISTINCT d.name ORDER BY d.name) AS source_names
    FROM target_works tw
    JOIN source_records r ON r.achievement_id = tw.id
    JOIN data_sources d ON d.id = r.source_id
    WHERE tw.id IS NOT NULL
    GROUP BY r.achievement_id
), work_patent_pubs AS MATERIALIZED (
    SELECT pv.achievement_id, array_agg(DISTINCT pv.publication_number) AS pub_nums
    FROM target_works tw
    JOIN patent_publication_versions pv ON pv.achievement_id = tw.id
    WHERE tw.id IS NOT NULL AND tw.type = 'patent'
    GROUP BY pv.achievement_id
)
SELECT tw.public_id,
       CASE WHEN tw.id IS NOT NULL THEN jsonb_build_object(
           'public_id', tw.public_id,
           'type', tw.type,
           'data_scope', tw.data_scope,
           'publication_status', tw.publication_status,
           'statistical_year', tw.statistical_year,
           'has_year', tw.statistical_year IS NOT NULL,
           'doi', tw.doi,
           'primary_identifier', ARRAY(
               SELECT val FROM (
                   SELECT tw.primary_identifier::text AS val WHERE tw.primary_identifier IS NOT NULL
                   UNION SELECT tw.type_details->>'application_number' WHERE tw.type = 'patent' AND tw.type_details->>'application_number' IS NOT NULL
                   UNION SELECT tw.type_details->>'approval_number' WHERE tw.type = 'project' AND tw.type_details->>'approval_number' IS NOT NULL
                   UNION SELECT tw.type_details->>'official_entry_id' WHERE tw.type = 'award' AND tw.type_details->>'official_entry_id' IS NOT NULL
                   UNION SELECT jsonb_array_elements_text(tw.type_details->'publication_numbers')
                         WHERE tw.type = 'patent' AND jsonb_typeof(tw.type_details->'publication_numbers') = 'array'
                   UNION SELECT unnest(wpp.pub_nums) WHERE wpp.pub_nums IS NOT NULL
               ) ids WHERE val IS NOT NULL
           ),
           'normalized_title', tw.normalized_title,
           'title', tw.title,
           'keywords', tw.keywords,
           'venue', tw.venue,
           'author_names', COALESCE(wa.author_names, '{}'::text[]),
           'scholar_ids', COALESCE(wa.scholar_ids, '{}'::uuid[]),
           'topic_ids', COALESCE(wt.topic_ids, '{}'::uuid[]),
           'organization_ids', COALESCE(wo.ids, '{}'::uuid[]),
           'organization_roles', COALESCE(wo.roles, '[]'::jsonb),
           'source_names', COALESCE(ws.source_names, '{}'::text[]),
           'source_version', tw.version,
           'updated_at', tw.updated_at
       ) END
FROM target_works tw
LEFT JOIN work_authors wa ON wa.achievement_id = tw.id
LEFT JOIN work_topics wt ON wt.achievement_id = tw.id
LEFT JOIN work_orgs wo ON wo.achievement_id = tw.id
LEFT JOIN work_sources ws ON ws.achievement_id = tw.id
LEFT JOIN work_patent_pubs wpp ON wpp.achievement_id = tw.id
