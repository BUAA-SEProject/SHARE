-- $5 为空时检查概览，否则首个编号是中心，其余是已选合作者。
WITH unfinished_stats AS MATERIALIZED (
    SELECT outbox_event_id FROM outbox_consumer_deliveries
    WHERE consumer_name = 'stats_projector' AND consumer_name = $7
      AND status <> 'succeeded'
), changed AS MATERIALIZED (
    -- 同时检查合并、拆分前后的对象，忽略已有投影回执的投递。
    SELECT DISTINCT e.object_kind AS kind, ids.id::uuid AS public_id
    FROM unfinished_stats d JOIN outbox_events e ON e.id = d.outbox_event_id
    CROSS JOIN LATERAL (
        SELECT e.object_public_id::text AS id
        UNION ALL
        SELECT value #>> '{}'
        FROM unnest(ARRAY['$.survivor_id[*]', '$.absorbed_ids[*]',
                          '$.original_id[*]', '$.replacement_ids[*]']::jsonpath[]) keys(path),
             jsonb_path_query(e.payload, keys.path) value
    ) ids
    WHERE e.priority = 1 AND e.priority = $6
      AND e.object_kind IN ('achievement', 'scholar')
      AND e.event_type <> 'SCHOLAR_MERGED'
      AND NOT EXISTS (
          SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
      )
      AND ids.id ~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
), papers AS NOT MATERIALIZED (
    SELECT a.id, a.public_id, a.publication_status FROM achievements a
    WHERE a.type = 'paper' AND a.data_scope = 'real'
      AND ($1::smallint IS NULL OR a.statistical_year >= $1)
      AND ($2::smallint IS NULL OR a.statistical_year <= $2)
      AND ($3::uuid[] IS NULL OR EXISTS (
          SELECT 1 FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($3)
      ))
), affected AS (
    -- 论文下架后仍需检查原署名。学者下架只影响其参与的公开论文。
    SELECT p.id AS paper_id, NULL::bigint AS changed_scholar
    FROM changed d JOIN papers p ON p.public_id = d.public_id WHERE d.kind = 'achievement'
    UNION ALL
    SELECT p.id, s.id
    FROM changed d JOIN scholars s ON s.public_id = d.public_id AND s.data_scope = 'real'
    JOIN contributions c ON c.scholar_id = s.id AND c.status = 'confirmed' AND c.role_code = 'author'
    JOIN papers p ON p.id = c.achievement_id AND p.publication_status = 'published'
    WHERE d.kind = 'scholar'
), authors AS (
    SELECT a.paper_id, a.changed_scholar, s.id,
           s.public_id = ($5::uuid[])[1] AS is_center,
           s.public_id = ANY(($5::uuid[])[2:]) AS is_partner,
           bool_or($4::bigint[] IS NULL OR c.affiliation_org_id = ANY($4)) AS matches_org
    FROM affected a
    JOIN contributions c ON c.achievement_id = a.paper_id AND c.status = 'confirmed' AND c.role_code = 'author'
    JOIN scholars s ON s.id = c.scholar_id AND s.data_scope = 'real'
    WHERE s.publication_status = 'published' OR s.id = a.changed_scholar
    GROUP BY a.paper_id, a.changed_scholar, s.id
)
SELECT EXISTS (
    -- 概览还统计独著和未展示的学者。
    SELECT 1 FROM authors a
    WHERE $5::uuid[] IS NULL AND (a.changed_scholar IS NULL OR a.id = a.changed_scholar)
      AND (a.matches_org OR EXISTS (
          SELECT 1 FROM contributions c JOIN papers p ON p.id = c.achievement_id
          WHERE c.scholar_id = a.id AND c.role_code = 'author' AND c.status = 'confirmed'
            AND p.publication_status = 'published' AND c.affiliation_org_id = ANY($4)
      ))
) OR EXISTS (
    -- 中心的直接合作会改变排名，合作者之间只检查入选的端点。
    SELECT 1 FROM authors WHERE $5::uuid[] IS NOT NULL
    GROUP BY paper_id, changed_scholar
    HAVING (bool_or(is_center) AND count(*) > 1 AND
            CASE WHEN changed_scholar IS NULL OR bool_or(is_center AND id = changed_scholar)
                 THEN bool_or(matches_org)
                 ELSE bool_or(matches_org AND (is_center OR id = changed_scholar)) END)
        OR (count(*) FILTER (WHERE is_partner) >= 2
            AND (changed_scholar IS NULL OR bool_or(is_partner AND id = changed_scholar)))
) AS rebuilding, CURRENT_TIMESTAMP AS cutoff_at,
(SELECT COALESCE(max(id), 0) FROM outbox_events
 WHERE priority = 1 AND priority = $6 AND object_kind IN ('achievement', 'scholar') AND event_type <> 'SCHOLAR_MERGED') AS visibility_version
