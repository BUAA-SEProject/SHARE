-- P0-2 写侧分区增量重算：仅重算脏 (data_scope, achievement_type, stat_year) 分区，
-- 避免每次小批成果写入/下架都全删全插 65.5 万热词（消除 36s/323MB 溢盘与 12.5 亿行周转）。
WITH RECURSIVE eligible AS MATERIALIZED (
    SELECT a.id, a.type, a.data_scope, a.statistical_year, a.keywords,
           CASE WHEN cardinality(a.keywords) = 0 THEN false
                WHEN char_length(btrim(a.keywords[1])) BETWEEN 1 AND 100 THEN true
                ELSE EXISTS (
                    SELECT 1 FROM unnest(a.keywords) words(word)
                    WHERE char_length(btrim(word)) BETWEEN 1 AND 100
                )
           END AS has_keyword
    FROM achievements a
    WHERE a.publication_status = 'published'
      AND a.data_scope = ANY($1::text[])
      AND a.type = ANY($3::text[])
      AND (a.statistical_year = ANY($4::smallint[])
           OR (0 = ANY($4::smallint[]) AND a.statistical_year IS NULL))
      AND (a.statistical_year IS NULL OR a.statistical_year <= EXTRACT(YEAR FROM CURRENT_DATE))
      AND (a.type <> 'award' OR a.type_details->>'release_status' = 'official')
      AND (a.type <> 'patent' OR a.type_details->>'granted_on' IS NOT NULL OR EXISTS (
          SELECT 1 FROM patent_publication_versions pv
          WHERE pv.achievement_id = a.id AND pv.is_grant AND pv.published_on IS NOT NULL
      ))
), yearly_totals_refresh AS (
    INSERT INTO stat_yearly_totals
        (data_scope, achievement_type, stat_year, year_total, covered_count, data_version)
    SELECT data_scope, type, COALESCE(statistical_year, 0), count(*),
           count(*) FILTER (WHERE has_keyword), $2
    FROM eligible
    GROUP BY data_scope, type, COALESCE(statistical_year, 0)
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
), distinct_keywords AS MATERIALIZED (
    -- 按单篇成果局部去重后再聚合词频，彻底消除百万级全局 (id, keyword) 哈希/外排溢盘。
    SELECT a.id, a.data_scope, COALESCE(a.statistical_year, 0) AS year, a.type, k.keyword
    FROM eligible a
    CROSS JOIN LATERAL (
        SELECT DISTINCT btrim(word) AS keyword
        FROM unnest(a.keywords) words(word)
        WHERE char_length(btrim(word)) BETWEEN 1 AND 100
    ) k
), dimensions AS MATERIALIZED (
    -- 同一机构兼具申请人和权利人身份时只计一次。学科沿用上方按祖先去重的结果。
    SELECT DISTINCT id, 'org' AS dimension, organization_id AS dimension_id, '' AS system_version
    FROM organization_memberships WHERE year > 0 AND organization_id <> 0
    UNION ALL
    SELECT a.id, 'topic', a.topic_id, a.system_version
    FROM assigned_topics a JOIN topics t ON t.id = a.topic_id
    WHERE a.year > 0 AND t.system = 'topic' AND t.parent_id IS NULL
), dimension_totals AS (
    INSERT INTO stat_keyword_dimension_totals
        (data_scope, achievement_type, dimension, dimension_id, stat_year, year_total, covered_count, data_version)
    SELECT a.data_scope, a.type, d.dimension, d.dimension_id, a.statistical_year,
           count(*), count(*) FILTER (WHERE a.has_keyword), $2
    FROM dimensions d JOIN eligible a USING (id)
    GROUP BY a.data_scope, a.type, d.dimension, d.dimension_id, a.statistical_year
), org_keywords AS (
    INSERT INTO stat_keyword_org_yearly
        (data_scope, achievement_type, organization_id, stat_year, normalized_keyword, achievement_count, data_version)
    SELECT k.data_scope, k.type, d.dimension_id, k.year, k.keyword, count(*), $2
    FROM dimensions d JOIN distinct_keywords k USING (id)
    WHERE d.dimension = 'org'
    GROUP BY k.data_scope, k.type, d.dimension_id, k.year, k.keyword
), topic_keywords AS (
    INSERT INTO stat_keyword_topic_yearly
        (data_scope, achievement_type, system_version, topic_id, stat_year, normalized_keyword, achievement_count, data_version)
    SELECT k.data_scope, k.type, d.system_version, d.dimension_id, k.year, k.keyword, count(*), $2
    FROM dimensions d JOIN distinct_keywords k USING (id)
    WHERE d.dimension = 'topic'
    GROUP BY k.data_scope, k.type, d.system_version, d.dimension_id, k.year, k.keyword
)
INSERT INTO stat_keyword_yearly
    (data_scope, stat_year, achievement_type, normalized_keyword, achievement_count, year_total, data_version)
SELECT k.data_scope, k.year, k.type, k.keyword, count(*), total.total, $2
FROM distinct_keywords k JOIN keyword_totals total USING (data_scope, year, type)
GROUP BY k.data_scope, k.year, k.type, k.keyword, total.total
