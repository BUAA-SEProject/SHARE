WITH RECURSIVE eligible AS MATERIALIZED (
    SELECT a.id, a.type, a.data_scope, a.statistical_year, a.keywords
    FROM achievements a
    WHERE a.publication_status = 'published' AND a.data_scope = ANY($1::text[])
      AND (a.statistical_year IS NULL OR a.statistical_year <= EXTRACT(YEAR FROM CURRENT_DATE))
      AND (a.type <> 'award' OR a.type_details->>'release_status' = 'official')
      AND (a.type <> 'patent' OR a.type_details->>'granted_on' IS NOT NULL OR EXISTS (
          SELECT 1 FROM patent_publication_versions pv
          WHERE pv.achievement_id = a.id AND pv.is_grant AND pv.published_on IS NOT NULL
      ))
), organization_path(original_id, current_id, next_id, seen) AS (
    SELECT id, id, merged_into_id, ARRAY[id] FROM organizations
    UNION ALL
    SELECT path.original_id, o.id, o.merged_into_id, path.seen || o.id
    FROM organization_path path JOIN organizations o ON o.id = path.next_id
    WHERE NOT o.id = ANY(path.seen)
), organization_resolution AS (
    SELECT original_id, current_id FROM organization_path WHERE next_id IS NULL
), applicable_roles AS (
    SELECT a.*, role
    FROM eligible a CROSS JOIN LATERAL unnest(CASE a.type
        WHEN 'paper' THEN ARRAY['affiliation']
        WHEN 'patent' THEN ARRAY['rightsholder','applicant']
        WHEN 'project' THEN ARRAY['host']
        WHEN 'award' THEN ARRAY['completing_organization']
    END) roles(role)
), organization_memberships AS (
    SELECT DISTINCT a.id, a.data_scope, COALESCE(a.statistical_year, 0) AS year, a.type, a.role,
                    COALESCE(org.organization_id, 0) AS organization_id
    FROM applicable_roles a
    LEFT JOIN LATERAL (
        SELECT r.current_id AS organization_id
        FROM achievement_organizations ao JOIN organization_resolution r ON r.original_id = ao.organization_id
        WHERE ao.achievement_id = a.id AND ao.role_code = a.role AND ao.confirmed
    ) org ON true
), org_refresh AS (
    INSERT INTO stat_org_yearly
        (data_scope, stat_year, achievement_type, organization_role, organization_id, achievement_count, data_version)
    SELECT data_scope, year, type, role, organization_id, count(*), $2
    FROM organization_memberships GROUP BY data_scope, year, type, role, organization_id
), topic_path(child_id, ancestor_id, parent_id, system, system_version, seen) AS (
    SELECT id, id, parent_id, system, system_version, ARRAY[id] FROM topics WHERE active
    UNION ALL
    SELECT path.child_id, t.id, t.parent_id, path.system, path.system_version, path.seen || t.id
    FROM topic_path path JOIN topics t ON t.id = path.parent_id
    WHERE t.active AND t.system = path.system AND t.system_version = path.system_version
      AND NOT t.id = ANY(path.seen)
), assigned_topics AS MATERIALIZED (
    SELECT DISTINCT a.id, a.data_scope, COALESCE(a.statistical_year, 0) AS year, a.type,
                    path.system_version, path.ancestor_id AS topic_id
    FROM eligible a JOIN achievement_classifications ac ON ac.achievement_id = a.id
    JOIN topic_path path ON path.child_id = ac.topic_id
), topic_versions AS (
    SELECT DISTINCT system_version FROM topics WHERE active
    UNION SELECT 'topic-v1'
), topic_memberships AS (
    SELECT * FROM assigned_topics
    UNION ALL
    SELECT a.id, a.data_scope, COALESCE(a.statistical_year, 0), a.type, version.system_version, 0::bigint
    FROM eligible a CROSS JOIN topic_versions version
    WHERE NOT EXISTS (
        SELECT 1 FROM assigned_topics t WHERE t.id = a.id AND t.system_version = version.system_version
    )
), topic_refresh AS (
    INSERT INTO stat_topic_yearly
        (data_scope, stat_year, achievement_type, system_version, topic_id, achievement_count, data_version)
    SELECT data_scope, year, type, system_version, topic_id, count(*), $2
    FROM topic_memberships GROUP BY data_scope, year, type, system_version, topic_id
), keyword_totals AS (
    SELECT data_scope, COALESCE(statistical_year, 0) AS year, type, count(*) AS total
    FROM eligible GROUP BY data_scope, COALESCE(statistical_year, 0), type
), distinct_keywords AS (
    SELECT DISTINCT a.id, a.data_scope, COALESCE(a.statistical_year, 0) AS year, a.type, btrim(word) AS keyword
    FROM eligible a CROSS JOIN LATERAL unnest(a.keywords) words(word)
    -- The projection column holds 100 characters, so one longer keyword would fail the rebuild.
    WHERE char_length(btrim(word)) BETWEEN 1 AND 100
), keyword_refresh AS (
    INSERT INTO stat_keyword_yearly
        (data_scope, stat_year, achievement_type, normalized_keyword, achievement_count, year_total, data_version)
    SELECT k.data_scope, k.year, k.type, k.keyword, count(*), total.total, $2
    FROM distinct_keywords k JOIN keyword_totals total USING (data_scope, year, type)
    GROUP BY k.data_scope, k.year, k.type, k.keyword, total.total
), authors AS MATERIALIZED (
    SELECT a.id AS achievement_id, s.id AS scholar_id,
           COALESCE(array_agg(DISTINCT c.affiliation_org_id)
               FILTER (WHERE c.affiliation_org_id IS NOT NULL), '{}') AS org_ids
    FROM eligible a JOIN contributions c ON c.achievement_id = a.id
    JOIN scholars s ON s.id = c.scholar_id
    WHERE a.type = 'paper' AND s.publication_status = 'published'
      AND c.role_code = 'author' AND c.status = 'confirmed'
    GROUP BY a.id, s.id
), paper_topics AS (
    SELECT ac.achievement_id, array_agg(DISTINCT t.public_id) AS ids
    FROM eligible a JOIN achievement_classifications ac ON ac.achievement_id = a.id
    JOIN topics t ON t.id = ac.topic_id
    WHERE a.type = 'paper' AND t.active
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
