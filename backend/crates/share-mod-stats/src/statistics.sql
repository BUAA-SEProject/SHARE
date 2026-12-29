WITH RECURSIVE metadata AS (
    SELECT data_version, generated_at, cutoff_at, status FROM stat_summary_meta
    WHERE summary_key = 'stats:' || $1
), unfinished_takedowns AS MATERIALIZED (
    -- 仅追踪尚未完成的硬下架/可见性收紧投递（priority = 1，非 SCHOLAR_MERGED），
    -- 走 ix_outbox_events_hard_takedown × ix_outbox_deliveries_stats_unfinished 纯索引合并，
    -- 避免普通 priority = 10 批量写入积压时反选大表回表或击穿预聚合表。
    SELECT e.id AS outbox_event_id
    FROM outbox_events e
    JOIN outbox_consumer_deliveries d ON d.outbox_event_id = e.id
    WHERE e.priority = 1 AND e.priority = $12
      AND e.object_kind IN ('achievement', 'scholar')
      AND e.event_type <> 'SCHOLAR_MERGED'
      AND d.consumer_name = 'stats_projector' AND d.consumer_name = $13
      AND d.status <> 'succeeded'
), projection_ready AS MATERIALIZED (
    -- 无筛选时仅做 O(1) 索引探针（ix_achievements_published_type_updated LIMIT 1 + unfinished_takedowns）：
    -- 1. 下架投递（priority = 1）未完成前严禁使用预聚合；
    -- 2. 普通异步写入（存在 stats_projector 待消费投递）由下一版汇总吸收，不击穿预聚合；
    -- 3. 绕过 outbox 的裸 SQL 改表（无待消费投递但 achievements 存在 updated_at > cutoff_at）仍回退主表实时扫描。
    SELECT cardinality($5::uuid[]) = 0 AND cardinality($6::uuid[]) = 0
       AND (
           EXISTS (
               SELECT 1 FROM stat_yearly_totals yt
               WHERE ($1 = 'mixed' OR yt.data_scope = $1) AND yt.achievement_type = $2
           )
           OR NOT EXISTS (
               SELECT 1 FROM stat_org_yearly y
               WHERE ($1 = 'mixed' OR y.data_scope = $1) AND y.achievement_type = $2
           )
       )
       AND EXISTS (
           SELECT 1 FROM metadata m
           WHERE m.status = 'ready' AND EXTRACT(YEAR FROM m.cutoff_at) = EXTRACT(YEAR FROM CURRENT_DATE)
             AND (
                 EXISTS (
                     SELECT 1 FROM outbox_consumer_deliveries d
                     WHERE d.consumer_name = 'stats_projector' AND d.consumer_name = $13
                       AND d.status <> 'succeeded'
                 )
                 OR NOT EXISTS (
                     SELECT 1 FROM unnest(
                         CASE WHEN $1 = 'mixed' THEN ARRAY['real','simulated'] ELSE ARRAY[$1] END
                     ) s(scope)
                     WHERE (
                         SELECT a.updated_at FROM achievements a
                         WHERE a.type = $2 AND a.data_scope = s.scope
                           AND a.publication_status = 'published'
                         ORDER BY a.updated_at DESC
                         LIMIT 1
                     ) > m.cutoff_at
                 )
             )
       )
       AND NOT EXISTS (
           SELECT 1 FROM unfinished_takedowns d JOIN outbox_events e ON e.id = d.outbox_event_id
           WHERE e.object_kind <> 'scholar'
             AND COALESCE(e.payload->>'change_kind', '') NOT IN ('contribution_link','identity_undo')
             AND ($1 = 'mixed' OR (e.payload->>'data_scope') IS NULL
                  OR (e.payload->>'data_scope') NOT IN ('real','simulated') OR (e.payload->>'data_scope') = $1)
             AND NOT EXISTS (
                 SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
             )
       ) AS ready
), projection_modes AS MATERIALIZED (
    SELECT ready AND NOT EXISTS (
               SELECT 1 FROM stat_org_yearly y JOIN organizations o ON o.id = y.organization_id
               WHERE o.status = 'merged' AND ($1 = 'mixed' OR y.data_scope = $1)
           ) AS institutions,
           ready AND $10 = 'topic' AND $11 = 'topic-v1' AND NOT EXISTS (
               SELECT 1 FROM topics WHERE system <> $10 AND system_version = $11
           ) AS topics,
           ready AS keywords
    FROM projection_ready
), need_published AS (
    SELECT NOT (SELECT ready FROM projection_ready)
        OR NOT (SELECT institutions FROM projection_modes)
        OR ($8 = 'topic_distribution' AND NOT (SELECT topics FROM projection_modes))
        OR ($8 = 'keyword_trend' AND NOT (SELECT keywords FROM projection_modes)) AS needed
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
    -- 仅在预聚合不可用且无筛选时回退扫描主表计算年度分母与覆盖数。
    SELECT statistical_year AS year, count(*) AS year_total, count(*) FILTER (WHERE has_keyword) AS covered,
           count(*) FILTER (WHERE data_scope = 'real') AS real_count
    FROM eligible
    WHERE NOT (SELECT ready FROM projection_ready)
      AND publication_status = 'published'
      AND cardinality($5::uuid[]) = 0 AND cardinality($6::uuid[]) = 0
    GROUP BY statistical_year
), organization_path(original_id, current_id, next_id, seen) AS (
    SELECT id, id, merged_into_id, ARRAY[id] FROM organizations
    WHERE public_id = ANY($6::uuid[])
       OR (cardinality($6::uuid[]) = 0 AND NOT (SELECT institutions FROM projection_modes))
    UNION ALL
    SELECT path.original_id, o.id, o.merged_into_id, path.seen || o.id
    FROM organization_path path JOIN organizations o ON o.id = path.next_id
    WHERE NOT o.id = ANY(path.seen)
), selected_organizations AS (
    SELECT DISTINCT current_id FROM organization_path
    WHERE next_id IS NULL AND cardinality($6::uuid[]) > 0
), organization_resolution(original_id, current_id) AS (
    -- 有机构筛选时，从选定的最终机构反查所有并入的旧机构。
    SELECT original_id, current_id FROM organization_path
    WHERE next_id IS NULL AND cardinality($6::uuid[]) = 0
    UNION ALL
    SELECT current_id, current_id FROM selected_organizations
    UNION ALL
    SELECT o.id, r.current_id FROM organization_resolution r
    JOIN organizations o ON o.merged_into_id = r.original_id
    WHERE cardinality($6::uuid[]) > 0
), topic_path(child_id, ancestor_id, parent_id, system, system_version, seen) AS (
    SELECT id, id, parent_id, system, system_version, ARRAY[id] FROM topics
    WHERE active AND system = $10 AND system_version = $11
      AND $8 = 'topic_distribution' AND NOT (SELECT topics FROM projection_modes)
    UNION ALL
    SELECT path.child_id, t.id, t.parent_id, path.system, path.system_version, path.seen || t.id
    FROM topic_path path JOIN topics t ON t.id = path.parent_id
    WHERE t.active AND t.system = path.system AND t.system_version = path.system_version
      AND NOT t.id = ANY(path.seen)
), selected_topic_descendants AS (
    -- 筛选用的学科可以与分布统计的分类体系不同，沿所选学科向下展开。
    SELECT id, system, system_version FROM topics WHERE active AND public_id = ANY($5::uuid[])
    UNION
    SELECT t.id, t.system, t.system_version FROM topics t
    JOIN selected_topic_descendants p ON t.parent_id = p.id
      AND t.system = p.system AND t.system_version = p.system_version
    WHERE t.active
), topic_ids AS (
    SELECT ac.achievement_id FROM achievement_classifications ac
    WHERE ac.topic_id = ANY(ARRAY(SELECT id FROM selected_topic_descendants))
), filtered_ids AS MATERIALIZED (
    SELECT ao.achievement_id FROM achievement_organizations ao
    WHERE cardinality($6::uuid[]) > 0 AND ao.confirmed AND ao.role_code = $7
      AND ao.organization_id IS NOT NULL
      AND ao.organization_id = ANY(ARRAY(SELECT original_id FROM organization_resolution))
      AND (cardinality($5::uuid[]) = 0 OR ao.achievement_id IN (SELECT achievement_id FROM topic_ids))
    UNION
    SELECT achievement_id FROM topic_ids
    WHERE cardinality($6::uuid[]) = 0 AND cardinality($5::uuid[]) > 0
), candidates AS NOT MATERIALIZED (
    SELECT a.* FROM eligible a
    WHERE cardinality($5::uuid[]) = 0 AND cardinality($6::uuid[]) = 0
    UNION ALL
    SELECT a.* FROM filtered_ids f JOIN eligible a ON a.id = f.achievement_id
    WHERE cardinality($5::uuid[]) > 0 OR cardinality($6::uuid[]) > 0
), published AS MATERIALIZED (
    SELECT id, data_scope, statistical_year, has_keyword,
           CASE WHEN $8 = 'keyword_trend' AND NOT (SELECT keywords FROM projection_modes)
                THEN keywords END AS keywords
    FROM candidates
    WHERE (SELECT needed FROM need_published) AND publication_status = 'published'
), yearly_totals AS MATERIALIZED (
    SELECT NULLIF(yt.stat_year, 0) AS year,
           sum(yt.year_total)::bigint AS year_total,
           sum(yt.covered_count)::bigint AS covered,
           COALESCE(sum(yt.year_total) FILTER (WHERE yt.data_scope = 'real'), 0)::bigint AS real_count
    FROM stat_yearly_totals yt
    WHERE (SELECT ready FROM projection_ready)
      AND ($1 = 'mixed' OR yt.data_scope = $1) AND yt.achievement_type = $2
      AND ($3 IS NULL OR yt.stat_year >= $3) AND ($4 IS NULL OR yt.stat_year BETWEEN 1000 AND $4)
    GROUP BY NULLIF(yt.stat_year, 0)
    UNION ALL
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
    WHERE (cardinality($6::uuid[]) = 0 OR $8 = 'institution_ranking')
      AND NOT (SELECT institutions FROM projection_modes) AND ao.confirmed AND ao.role_code = $7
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
    -- 单一数据域（real / simulated）或 mixed 中仅单侧有数据的年份：走 ix_stat_keyword_yearly_topk 按年 LATERAL Top-(N+1) 索引快路径，0 溢盘。
    SELECT yt.year, topk.normalized_keyword, topk.achievement_count::bigint
    FROM yearly_totals yt
    CROSS JOIN LATERAL (
        SELECT k.normalized_keyword, k.achievement_count
        FROM stat_keyword_yearly k
        WHERE k.data_scope = CASE
                WHEN $1 <> 'mixed' THEN $1
                WHEN yt.real_count = yt.year_total THEN 'real'
                ELSE 'simulated'
              END
          AND k.achievement_type = $2 AND k.stat_year = yt.year AND k.stat_year > 0
        ORDER BY k.achievement_count DESC, k.normalized_keyword COLLATE "C"
        LIMIT $9 + 1
    ) topk
    WHERE $8 = 'keyword_trend' AND (SELECT keywords FROM projection_modes)
      AND yt.year IS NOT NULL
      AND ($1 <> 'mixed' OR yt.real_count = yt.year_total OR yt.real_count = 0)
    UNION ALL
    -- mixed 域且该年同时含 real 与 simulated：基于 ix_stat_keyword_yearly_topk 的精确阈值算法（TA / 上界剪枝），
    -- 仅在双侧均达 N+1 条且未见词理论上界 tau_r + tau_s >= T_{N+1} 时，从较小域索引前缀补扫跨界候选，
    -- 数学严格等价全表 GROUP BY（含 rank / has_more / COLLATE "C" 平局序）。
    SELECT yt.year, mixed_topk.normalized_keyword, mixed_topk.total
    FROM yearly_totals yt
    CROSS JOIN LATERAL (
        WITH seed_r AS MATERIALIZED (
            SELECT k.normalized_keyword, k.achievement_count::bigint AS cnt
            FROM stat_keyword_yearly k
            WHERE k.data_scope = 'real' AND k.achievement_type = $2
              AND k.stat_year = yt.year AND k.stat_year > 0
            ORDER BY k.achievement_count DESC, k.normalized_keyword COLLATE "C"
            LIMIT $9 + 1
        ), seed_s AS MATERIALIZED (
            SELECT k.normalized_keyword, k.achievement_count::bigint AS cnt
            FROM stat_keyword_yearly k
            WHERE k.data_scope = 'simulated' AND k.achievement_type = $2
              AND k.stat_year = yt.year AND k.stat_year > 0
            ORDER BY k.achievement_count DESC, k.normalized_keyword COLLATE "C"
            LIMIT $9 + 1
        ), seed_keys AS MATERIALIZED (
            SELECT normalized_keyword FROM seed_r
            UNION
            SELECT normalized_keyword FROM seed_s
        ), seed_scored AS MATERIALIZED (
            SELECT sk.normalized_keyword,
                   (COALESCE(kr.achievement_count, 0) + COALESCE(ks.achievement_count, 0))::bigint AS total
            FROM seed_keys sk
            LEFT JOIN stat_keyword_yearly kr
              ON kr.data_scope = 'real' AND kr.stat_year = yt.year
             AND kr.achievement_type = $2 AND kr.normalized_keyword = sk.normalized_keyword
            LEFT JOIN stat_keyword_yearly ks
              ON ks.data_scope = 'simulated' AND ks.stat_year = yt.year
             AND ks.achievement_type = $2 AND ks.normalized_keyword = sk.normalized_keyword
        ), bounds AS MATERIALIZED (
            SELECT (SELECT count(*) FROM seed_r) AS r_cnt,
                   COALESCE((SELECT min(cnt) FROM seed_r), 0)::bigint AS tau_r,
                   (SELECT count(*) FROM seed_s) AS s_cnt,
                   COALESCE((SELECT min(cnt) FROM seed_s), 0)::bigint AS tau_s,
                   COALESCE((
                       SELECT total FROM seed_scored
                       ORDER BY total DESC, normalized_keyword COLLATE "C"
                       OFFSET $9 LIMIT 1
                   ), 0)::bigint AS t_m
        ), extra AS (
            -- 严格按较高阈值侧驱动（tau_r >= tau_s 时扫 real 的高位窄带 [t_m - tau_s, tau_r]），
            -- 避免在非对称 Zipf 分布下误扫低频长尾，同时以上界 <= tau 跳过已入种子的高频词。
            SELECT kr.normalized_keyword,
                   (kr.achievement_count + ks.achievement_count)::bigint AS total
            FROM bounds b
            JOIN stat_keyword_yearly kr
              ON b.r_cnt = $9 + 1 AND b.s_cnt = $9 + 1 AND b.t_m <= b.tau_r + b.tau_s
             AND b.tau_r >= b.tau_s
             AND kr.data_scope = 'real' AND kr.achievement_type = $2
             AND kr.stat_year = yt.year AND kr.stat_year > 0
             AND kr.achievement_count >= GREATEST(1, b.t_m - b.tau_s)
             AND kr.achievement_count <= b.tau_r
            JOIN stat_keyword_yearly ks
              ON ks.data_scope = 'simulated' AND ks.stat_year = yt.year
             AND ks.achievement_type = $2 AND ks.normalized_keyword = kr.normalized_keyword
             AND ks.achievement_count >= GREATEST(1, b.t_m - b.tau_r)
             AND ks.achievement_count <= b.tau_s
            UNION ALL
            SELECT ks.normalized_keyword,
                   (kr.achievement_count + ks.achievement_count)::bigint AS total
            FROM bounds b
            JOIN stat_keyword_yearly ks
              ON b.r_cnt = $9 + 1 AND b.s_cnt = $9 + 1 AND b.t_m <= b.tau_r + b.tau_s
             AND b.tau_r < b.tau_s
             AND ks.data_scope = 'simulated' AND ks.achievement_type = $2
             AND ks.stat_year = yt.year AND ks.stat_year > 0
             AND ks.achievement_count >= GREATEST(1, b.t_m - b.tau_r)
             AND ks.achievement_count <= b.tau_s
            JOIN stat_keyword_yearly kr
              ON kr.data_scope = 'real' AND kr.stat_year = yt.year
             AND kr.achievement_type = $2 AND kr.normalized_keyword = ks.normalized_keyword
             AND kr.achievement_count >= GREATEST(1, b.t_m - b.tau_s)
             AND kr.achievement_count <= b.tau_r
        ), combined AS (
            SELECT normalized_keyword, total FROM seed_scored
            UNION
            SELECT normalized_keyword, total FROM extra
        )
        SELECT normalized_keyword, total
        FROM combined
        ORDER BY total DESC, normalized_keyword COLLATE "C"
        LIMIT $9 + 1
    ) mixed_topk
    WHERE $8 = 'keyword_trend' AND (SELECT keywords FROM projection_modes)
      AND $1 = 'mixed' AND yt.year IS NOT NULL
      AND yt.real_count > 0 AND yt.real_count < yt.year_total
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
        SELECT 1 FROM unfinished_takedowns d
        JOIN outbox_events e ON e.id = d.outbox_event_id
        JOIN candidates a ON a.public_id = e.object_public_id
        WHERE e.object_kind = $14 AND e.priority = $12
          AND COALESCE(e.payload->>'change_kind', '') NOT IN ('contribution_link','identity_undo')
          AND NOT EXISTS (
              SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
          )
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
        'unknown_organization_count', CASE WHEN cardinality($6::uuid[]) > 0 THEN 0
            WHEN (SELECT institutions FROM projection_modes)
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
