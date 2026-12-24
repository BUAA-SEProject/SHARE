WITH RECURSIVE metadata AS (
    SELECT data_version, generated_at, cutoff_at, status FROM stat_summary_meta
    WHERE summary_key = 'stats:' || $1
), pending_events AS MATERIALIZED (
    SELECT e.object_kind, e.object_public_id, e.priority, e.payload
    FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id = d.outbox_event_id
    WHERE d.consumer_name = $13 AND d.status <> 'succeeded' AND e.object_kind <> 'scholar'
      AND COALESCE(e.payload->>'change_kind', '') NOT IN ('contribution_link','identity_undo')
      AND NOT EXISTS (
          SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
      )
), eligible AS NOT MATERIALIZED (
    SELECT a.id, a.public_id, a.data_scope, a.publication_status, a.statistical_year, a.keywords, a.updated_at,
           CASE WHEN cardinality(keywords) = 0 THEN false
                WHEN char_length(btrim(keywords[1])) BETWEEN 1 AND 100 THEN true
                ELSE EXISTS (
                    SELECT 1 FROM unnest(keywords) words(word)
                    WHERE char_length(btrim(word)) BETWEEN 1 AND 100
                )
           END AS has_keyword
    FROM achievements a
    WHERE a.type = $2 AND ($1 = 'mixed' OR a.data_scope = $1)
      AND (a.statistical_year IS NULL OR a.statistical_year <= EXTRACT(YEAR FROM CURRENT_DATE))
      AND ($3::smallint IS NULL OR a.statistical_year >= $3)
      AND ($4::smallint IS NULL OR a.statistical_year <= $4)
      AND (a.type <> 'award' OR a.type_details->>'release_status' = 'official')
      AND (a.type <> 'patent' OR a.type_details->>'granted_on' IS NOT NULL OR EXISTS (
          SELECT 1 FROM patent_publication_versions pv
          WHERE pv.achievement_id = a.id AND pv.is_grant AND pv.published_on IS NOT NULL
      ))
), unfiltered_years AS MATERIALIZED (
    -- 多机构、多领域和多关键词都会重复计数。按年一次计算准确的分母、覆盖数和最新更新时间。
    SELECT statistical_year AS year, count(*) AS year_total, count(*) FILTER (WHERE has_keyword) AS covered,
           count(*) FILTER (WHERE data_scope = 'real') AS real_count, max(updated_at) AS latest
    FROM eligible
    WHERE publication_status = 'published' AND cardinality($5::uuid[]) = 0 AND cardinality($6::uuid[]) = 0
    GROUP BY statistical_year
), projection_ready AS (
    SELECT cardinality($5::uuid[]) = 0 AND cardinality($6::uuid[]) = 0
       AND EXISTS (
           SELECT 1 FROM metadata m
           WHERE m.status = 'ready' AND EXTRACT(YEAR FROM m.cutoff_at) = EXTRACT(YEAR FROM CURRENT_DATE)
             AND NOT EXISTS (
                 SELECT 1 FROM unfiltered_years WHERE latest > m.cutoff_at
             )
       )
       AND NOT EXISTS (
           SELECT 1 FROM pending_events e
           WHERE $1 = 'mixed' OR (e.payload->>'data_scope') IS NULL
              OR (e.payload->>'data_scope') NOT IN ('real','simulated') OR (e.payload->>'data_scope') = $1
       ) AS ready
), projection_modes AS (
    SELECT ready AND NOT EXISTS (
               SELECT 1 FROM stat_org_yearly y JOIN organizations o ON o.id = y.organization_id
               WHERE o.status = 'merged' AND ($1 = 'mixed' OR y.data_scope = $1)
           ) AS institutions,
           ready AND $10 = 'topic' AND $11 = 'topic-v1' AND NOT EXISTS (
               SELECT 1 FROM topics WHERE system <> $10 AND system_version = $11
           ) AS topics,
           ready AS keywords
    FROM projection_ready
), organization_path(original_id, current_id, next_id, seen) AS (
    SELECT id, id, merged_into_id, ARRAY[id] FROM organizations
    WHERE cardinality($6::uuid[]) > 0 OR NOT (SELECT institutions FROM projection_modes)
    UNION ALL
    SELECT path.original_id, o.id, o.merged_into_id, path.seen || o.id
    FROM organization_path path JOIN organizations o ON o.id = path.next_id
    WHERE NOT o.id = ANY(path.seen)
), organization_resolution AS MATERIALIZED (
    SELECT original_id, current_id FROM organization_path WHERE next_id IS NULL
), selected_organizations AS (
    SELECT DISTINCT r.current_id
    FROM organizations o JOIN organization_resolution r ON r.original_id = o.id
    WHERE o.public_id = ANY($6::uuid[])
), topic_path(child_id, ancestor_id, parent_id, system, system_version, seen) AS (
    SELECT id, id, parent_id, system, system_version, ARRAY[id] FROM topics
    WHERE active AND (cardinality($5::uuid[]) > 0
        OR ($8 = 'topic_distribution' AND NOT (SELECT topics FROM projection_modes)))
    UNION ALL
    SELECT path.child_id, t.id, t.parent_id, path.system, path.system_version, path.seen || t.id
    FROM topic_path path JOIN topics t ON t.id = path.parent_id
    WHERE t.active AND t.system = path.system AND t.system_version = path.system_version
      AND NOT t.id = ANY(path.seen)
), selected_topic_descendants AS (
    SELECT DISTINCT path.child_id
    FROM topic_path path JOIN topics t ON t.id = path.ancestor_id
    WHERE t.public_id = ANY($5::uuid[])
), candidates AS NOT MATERIALIZED (
    SELECT a.* FROM eligible a
    WHERE (cardinality($5::uuid[]) = 0 OR EXISTS (
          SELECT 1 FROM achievement_classifications ac JOIN selected_topic_descendants t ON t.child_id = ac.topic_id
          WHERE ac.achievement_id = a.id
      ))
      AND (cardinality($6::uuid[]) = 0 OR EXISTS (
          SELECT 1 FROM achievement_organizations ao
          JOIN organization_resolution r ON r.original_id = ao.organization_id
          JOIN selected_organizations selected ON selected.current_id = r.current_id
          WHERE ao.achievement_id = a.id AND ao.confirmed AND ao.role_code = $7
      ))
), published AS MATERIALIZED (
    SELECT id, data_scope, statistical_year, has_keyword,
           CASE WHEN $8 = 'keyword_trend' AND NOT (SELECT keywords FROM projection_modes)
                THEN keywords END AS keywords
    FROM candidates WHERE publication_status = 'published'
), yearly_totals AS (
    SELECT year, year_total, covered, real_count FROM unfiltered_years
    UNION ALL
    SELECT statistical_year, count(*), count(*) FILTER (WHERE has_keyword),
           count(*) FILTER (WHERE data_scope = 'real')
    FROM published WHERE cardinality($5::uuid[]) > 0 OR cardinality($6::uuid[]) > 0
    GROUP BY statistical_year
), totals AS (
    SELECT COALESCE(sum(year_total), 0)::bigint AS total,
           COALESCE(sum(real_count), 0)::bigint AS real_count,
           COALESCE(sum(year_total) FILTER (WHERE year IS NULL), 0)::bigint AS unknown_years,
           sum(covered)::double precision / NULLIF(sum(year_total), 0) AS coverage
    FROM yearly_totals
), organization_memberships AS MATERIALIZED (
    SELECT DISTINCT p.id AS achievement_id, r.current_id AS organization_id
    FROM published p JOIN achievement_organizations ao ON ao.achievement_id = p.id
    JOIN organization_resolution r ON r.original_id = ao.organization_id
    WHERE NOT (SELECT institutions FROM projection_modes) AND ao.confirmed AND ao.role_code = $7
), projected_organizations AS (
    SELECT y.organization_id, sum(y.achievement_count)::bigint AS n
    FROM stat_org_yearly y
    WHERE (SELECT institutions FROM projection_modes)
      AND ($8 = 'institution_ranking' OR y.organization_id = 0)
      AND ($1 = 'mixed' OR y.data_scope = $1) AND y.achievement_type = $2 AND y.organization_role = $7
      AND ($3 IS NULL OR y.stat_year >= $3) AND ($4 IS NULL OR y.stat_year BETWEEN 1000 AND $4)
    GROUP BY y.organization_id
), institution_counts AS (
    SELECT o.public_id, o.canonical_name, count(*) AS n
    FROM organization_memberships m JOIN organizations o ON o.id = m.organization_id
    WHERE $8 = 'institution_ranking' AND NOT (SELECT institutions FROM projection_modes) AND
          (cardinality($6::uuid[]) = 0 OR o.id IN (SELECT current_id FROM selected_organizations))
    GROUP BY o.public_id, o.canonical_name
    UNION ALL
    SELECT o.public_id, o.canonical_name, y.n
    FROM projected_organizations y JOIN organizations o ON o.id = y.organization_id
    WHERE $8 = 'institution_ranking'
), institutions AS (
    SELECT *, rank() OVER (ORDER BY n DESC) AS standing,
           row_number() OVER (ORDER BY n DESC, public_id) AS position
    FROM institution_counts
), topic_memberships AS MATERIALIZED (
    SELECT DISTINCT p.id AS achievement_id, path.ancestor_id AS topic_id
    FROM published p JOIN achievement_classifications ac ON ac.achievement_id = p.id
    JOIN topic_path path ON path.child_id = ac.topic_id
    WHERE $8 = 'topic_distribution' AND NOT (SELECT topics FROM projection_modes)
      AND path.system = $10 AND path.system_version = $11
), topic_counts AS (
    SELECT t.public_id, t.name, count(*) AS n
    FROM topic_memberships m JOIN topics t ON t.id = m.topic_id
    GROUP BY t.public_id, t.name
    UNION ALL
    SELECT NULL::uuid, '未分类', count(*)
    FROM published p
    WHERE $8 = 'topic_distribution' AND NOT (SELECT topics FROM projection_modes) AND NOT EXISTS (
        SELECT 1 FROM topic_memberships m WHERE m.achievement_id = p.id
    )
    HAVING count(*) > 0
    UNION ALL
    SELECT t.public_id, COALESCE(t.name, '未分类'), sum(y.achievement_count)::bigint
    FROM stat_topic_yearly y LEFT JOIN topics t ON t.id = y.topic_id
    WHERE $8 = 'topic_distribution' AND (SELECT topics FROM projection_modes)
      AND ($1 = 'mixed' OR y.data_scope = $1) AND y.achievement_type = $2 AND y.system_version = $11
      AND ($3 IS NULL OR y.stat_year >= $3) AND ($4 IS NULL OR y.stat_year BETWEEN 1000 AND $4)
      AND (y.topic_id = 0 OR t.system = $10)
    GROUP BY t.public_id, t.name
), ranked_topics AS (
    -- 父领域已按成果去重。只比较根领域，避免子领域与父领域重复上榜。
    SELECT c.*, row_number() OVER (ORDER BY c.n DESC, c.public_id NULLS LAST) AS position
    FROM topic_counts c LEFT JOIN topics t ON t.public_id = c.public_id
    WHERE NOT EXISTS (
        SELECT 1 FROM topics parent WHERE parent.id = t.parent_id AND parent.active
        AND parent.system = t.system AND parent.system_version = t.system_version
    )
), keyword_counts AS (
    -- 仅在热词投影不可用时按成果去重计算词频。
    SELECT p.statistical_year AS year, btrim(word) AS keyword, count(DISTINCT p.id) AS n
    FROM published p CROSS JOIN LATERAL unnest(p.keywords) words(word)
    WHERE $8 = 'keyword_trend' AND NOT (SELECT keywords FROM projection_modes)
      AND p.statistical_year IS NOT NULL AND p.has_keyword
      AND char_length(btrim(word)) BETWEEN 1 AND 100
    GROUP BY p.statistical_year, btrim(word)
    UNION ALL
    SELECT stat_year, normalized_keyword, sum(achievement_count)::bigint
    FROM stat_keyword_yearly y
    WHERE $8 = 'keyword_trend' AND (SELECT keywords FROM projection_modes)
      AND ($1 = 'mixed' OR y.data_scope = $1) AND y.achievement_type = $2 AND y.stat_year > 0
      AND ($3 IS NULL OR y.stat_year >= $3) AND ($4 IS NULL OR y.stat_year <= $4)
    GROUP BY stat_year, normalized_keyword
), keywords AS (
    SELECT k.*, y.year_total, y.covered,
           rank() OVER (PARTITION BY k.year ORDER BY k.n DESC) AS standing,
           row_number() OVER (PARTITION BY k.year ORDER BY k.n DESC, k.keyword COLLATE "C") AS position
    FROM keyword_counts k JOIN yearly_totals y USING (year)
)
SELECT
    (SELECT count(*) FROM topics WHERE public_id = ANY($5)) = cardinality($5)
    AND (SELECT count(*) FROM organizations WHERE public_id = ANY($6)) = cardinality($6) AS references_valid,
    EXISTS (
        SELECT 1 FROM pending_events e JOIN candidates a ON a.public_id = e.object_public_id
        WHERE e.object_kind = $14 AND e.priority = $12
    ) AS rebuilding,
    jsonb_build_object(
        'statistic', $8::text,
        'rows', COALESCE(CASE $8
            WHEN 'institution_ranking' THEN (
                SELECT jsonb_agg(jsonb_build_object('kind', $8, 'organization_id', public_id,
                    'name', canonical_name, 'role', $7::text, 'count', n, 'rank', standing) ORDER BY position)
                FROM institutions WHERE position <= $9
            )
            WHEN 'topic_distribution' THEN (
                SELECT jsonb_agg(jsonb_build_object('kind', $8, 'topic_id', public_id,
                    'name', name, 'system', $10::text, 'system_version', $11::text, 'count', n)
                    ORDER BY position)
                FROM ranked_topics WHERE position <= $9
            )
            WHEN 'keyword_trend' THEN (
                SELECT jsonb_agg(jsonb_build_object('kind', $8, 'keyword', keyword, 'year', year,
                    'count', n, 'rank', standing, 'year_total', year_total,
                    'keyword_coverage', covered::double precision / year_total)
                    ORDER BY year, position)
                FROM keywords WHERE position <= $9
            )
        END, '[]'::jsonb),
        'total_achievements', total,
        'real_count', real_count,
        'simulated_count', total - real_count,
        'unknown_year_count', unknown_years,
        'unknown_organization_count', CASE WHEN (SELECT institutions FROM projection_modes)
            THEN COALESCE((SELECT n FROM projected_organizations WHERE organization_id = 0), 0)
            ELSE total - (SELECT count(DISTINCT achievement_id) FROM organization_memberships)
        END,
        'keyword_coverage', coverage,
        'has_more', CASE $8
            WHEN 'institution_ranking' THEN EXISTS (SELECT 1 FROM institutions WHERE position > $9)
            WHEN 'topic_distribution' THEN EXISTS (SELECT 1 FROM ranked_topics WHERE position > $9)
            WHEN 'keyword_trend' THEN EXISTS (SELECT 1 FROM keywords WHERE position > $9)
        END,
        'data_scope', $1::text,
        'data_version', COALESCE((SELECT data_version FROM metadata), 1),
        'generated_at', COALESCE((SELECT generated_at FROM metadata), CURRENT_TIMESTAMP),
        'cutoff_at', COALESCE((SELECT cutoff_at FROM metadata), CURRENT_TIMESTAMP),
        'affected_partitions_rebuilt_at', (SELECT generated_at FROM metadata WHERE status = 'ready')
    ) AS response
FROM totals
