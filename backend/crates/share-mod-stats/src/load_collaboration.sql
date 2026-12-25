-- P0-4 第一步切读：直连 contributions 自连接构建全图与边，彻底摆脱 3.35 GB coauthor_edge_evidences，
-- 并在节点数达到超限阈值 $6（5001）时立即早退跳过边展开（无筛选/大范围秒级返 422，小机构快 15x）。
WITH RECURSIVE selected_topics(id, system, system_version) AS (
    -- A topic filter covers the descendants of the same system and version.
    SELECT id, system, system_version FROM topics WHERE public_id = ANY($4::uuid[]) AND active
    UNION
    SELECT t.id, t.system, t.system_version
    FROM selected_topics parent JOIN topics t ON t.parent_id = parent.id
    WHERE t.active AND t.system = parent.system AND t.system_version = parent.system_version
), selected_organizations(id, merged_into_id) AS (
    -- Every organization merged with a selected one, in either direction.
    SELECT id, merged_into_id FROM organizations WHERE public_id = ANY($5::uuid[])
    UNION
    SELECT o.id, o.merged_into_id
    FROM selected_organizations known
    JOIN organizations o ON o.id = known.merged_into_id OR o.merged_into_id = known.id
), papers AS MATERIALIZED (
    SELECT a.id, a.public_id, a.data_scope
    FROM achievements a
    WHERE a.type = 'paper' AND a.publication_status = 'published'
      AND ($1 = 'mixed' OR a.data_scope = $1)
      AND ($2::smallint IS NULL OR a.statistical_year >= $2)
      AND ($3::smallint IS NULL OR a.statistical_year <= $3)
      AND (cardinality($4::uuid[]) = 0 OR EXISTS (
          SELECT 1 FROM achievement_classifications ac
          JOIN selected_topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id
      ))
), nodes AS MATERIALIZED (
    SELECT s.id AS internal_id, s.public_id AS id, s.name
    FROM scholars s
    WHERE s.publication_status = 'published'
      AND ($1 = 'mixed' OR s.data_scope = $1)
      AND EXISTS (
          SELECT 1 FROM contributions c
          JOIN papers p ON p.id = c.achievement_id
          WHERE c.scholar_id = s.id AND c.role_code = 'author' AND c.status = 'confirmed'
            AND (cardinality($5::uuid[]) = 0 OR c.affiliation_org_id IN (SELECT id FROM selected_organizations))
      )
    LIMIT $6
), within_node_limit AS MATERIALIZED (
    SELECT count(*) < $6 AS ok FROM nodes
), visible_paper_authors AS MATERIALIZED (
    SELECT DISTINCT p.id AS paper_id, p.public_id AS paper_public_id, p.data_scope,
                    n.internal_id, n.id AS scholar_public_id
    FROM nodes n
    JOIN contributions c ON c.scholar_id = n.internal_id AND c.role_code = 'author' AND c.status = 'confirmed'
    JOIN papers p ON p.id = c.achievement_id
    WHERE (SELECT ok FROM within_node_limit)
), paper_author_counts AS MATERIALIZED (
    SELECT paper_id, paper_public_id, data_scope, count(*) AS author_count
    FROM visible_paper_authors
    GROUP BY paper_id, paper_public_id, data_scope
    HAVING count(*) > 1
), large_papers AS MATERIALIZED (
    -- 作者数 > 50 的论文交由 Rust 端 expand_large_papers 做 633 人团剪枝与 20 万边上限校验。
    SELECT v.paper_id AS id, v.data_scope = 'real' AS is_real,
           array_agg(v.scholar_public_id ORDER BY v.scholar_public_id) AS authors
    FROM visible_paper_authors v
    JOIN paper_author_counts pc ON pc.paper_id = v.paper_id AND pc.author_count > 50
    GROUP BY v.paper_id, v.data_scope
), edges AS (
    SELECT LEAST(a.scholar_public_id, b.scholar_public_id) AS source_id,
           GREATEST(a.scholar_public_id, b.scholar_public_id) AS target_id,
           array_agg(a.paper_id ORDER BY a.paper_public_id) AS paper_ids,
           count(*) FILTER (WHERE a.data_scope = 'real') AS real_count,
           count(*) FILTER (WHERE a.data_scope = 'simulated') AS simulated_count
    FROM visible_paper_authors a
    JOIN paper_author_counts pc ON pc.paper_id = a.paper_id AND pc.author_count <= 50
    JOIN visible_paper_authors b
      ON b.paper_id = a.paper_id AND a.internal_id < b.internal_id
    GROUP BY 1, 2
    LIMIT $7
), unfinished_stats AS MATERIALIZED (
    SELECT outbox_event_id FROM outbox_consumer_deliveries
    WHERE consumer_name = 'stats_projector' AND consumer_name = $9
      AND status <> 'succeeded'
), changed AS MATERIALIZED (
    -- Visibility changes the projector has not applied, with both sides of merges and splits.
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
    WHERE e.priority = 1 AND e.priority = $8
      AND e.object_kind IN ('achievement', 'scholar')
      AND e.event_type <> 'SCHOLAR_MERGED'
      AND NOT EXISTS (
          SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
      )
      AND ids.id ~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
), changed_papers AS MATERIALIZED (
    -- The same filters as papers, whatever the publication status is now.
    SELECT a.id
    FROM changed JOIN achievements a ON a.public_id = changed.public_id
    WHERE changed.kind = 'achievement' AND a.type = 'paper'
      AND ($1 = 'mixed' OR a.data_scope = $1)
      AND ($2::smallint IS NULL OR a.statistical_year >= $2)
      AND ($3::smallint IS NULL OR a.statistical_year <= $3)
      AND (cardinality($4::uuid[]) = 0 OR EXISTS (
          SELECT 1 FROM achievement_classifications ac
          JOIN selected_topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id
      ))
), visible_papers AS (
    SELECT DISTINCT paper_id, paper_public_id, data_scope
    FROM visible_paper_authors
)
SELECT
    COALESCE((SELECT jsonb_agg(jsonb_build_object('id', id, 'name', name) ORDER BY id) FROM nodes), '[]') AS nodes,
    COALESCE((SELECT jsonb_agg(to_jsonb(edges)) FROM edges), '[]') AS edges,
    COALESCE((SELECT jsonb_agg(to_jsonb(large_papers)) FROM large_papers), '[]') AS large_papers,
    -- 两类证据混合后仍按论文公开编号分页。
    COALESCE(array_agg(vp.paper_id ORDER BY vp.paper_public_id) FILTER (WHERE EXISTS (SELECT FROM large_papers)), '{}') AS paper_order,
    count(*) FILTER (WHERE vp.data_scope = 'real') AS real_count,
    count(*) FILTER (WHERE vp.data_scope = 'simulated') AS simulated_count,
    EXISTS (
        -- A changed paper affects the graph through pairs of its authors.
        SELECT 1
        FROM changed_papers paper
        JOIN contributions c ON c.achievement_id = paper.id AND c.role_code = 'author' AND c.status = 'confirmed'
        JOIN scholars s ON s.id = c.scholar_id AND s.publication_status = 'published'
        WHERE ($1 = 'mixed' OR s.data_scope = $1)
          AND (cardinality($5::uuid[]) = 0
               OR c.affiliation_org_id IN (SELECT id FROM selected_organizations)
               OR s.id IN (SELECT internal_id FROM nodes))
        GROUP BY paper.id HAVING count(DISTINCT s.id) > 1
    ) OR EXISTS (
        -- A changed scholar affects it through papers shared with a visible node.
        SELECT 1
        FROM changed
        JOIN scholars s ON s.public_id = changed.public_id AND ($1 = 'mixed' OR s.data_scope = $1)
        JOIN contributions own ON own.scholar_id = s.id AND own.role_code = 'author' AND own.status = 'confirmed'
        JOIN visible_paper_authors other ON other.paper_id = own.achievement_id AND other.internal_id <> s.id
        WHERE changed.kind = 'scholar'
          AND (cardinality($5::uuid[]) = 0 OR EXISTS (
              SELECT 1 FROM contributions c
              JOIN papers p ON p.id = c.achievement_id
              JOIN selected_organizations o ON o.id = c.affiliation_org_id
              WHERE c.scholar_id = s.id AND c.role_code = 'author' AND c.status = 'confirmed'
          ))
    ) AS rebuilding,
    (SELECT COALESCE(max(id), 0) FROM outbox_events
     WHERE priority = 1 AND priority = $8 AND object_kind IN ('achievement', 'scholar') AND event_type <> 'SCHOLAR_MERGED') AS visibility_version,
    CURRENT_TIMESTAMP AS cutoff_at
FROM visible_papers vp
