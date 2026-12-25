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
), authors AS MATERIALIZED (
    SELECT DISTINCT c.achievement_id, c.scholar_id, c.affiliation_org_id
    FROM contributions c JOIN papers p ON p.id = c.achievement_id
    WHERE c.role_code = 'author' AND c.status = 'confirmed'
), nodes AS MATERIALIZED (
    SELECT s.id AS internal_id, s.public_id AS id, s.name
    FROM scholars s
    WHERE s.publication_status = 'published'
      AND ($1 = 'mixed' OR s.data_scope = $1)
      AND EXISTS (
        SELECT 1 FROM authors a WHERE a.scholar_id = s.id
           AND (cardinality($5::uuid[]) = 0 OR EXISTS (
               SELECT 1 FROM selected_organizations o WHERE o.id = a.affiliation_org_id
           ))
      )
    LIMIT $6
), large_papers AS MATERIALIZED (
    -- 只传回过滤后的有效作者。单篇和跨篇的去重边数都在展开时检查。
    SELECT p.id, p.data_scope = 'real' AS is_real, array_agg(n.id ORDER BY n.id) AS authors
    FROM coauthor_large_paper_authors l
    JOIN papers p ON p.id = l.achievement_id
    JOIN nodes n ON n.internal_id = l.scholar_id
    WHERE (SELECT count(*) FROM nodes) < $6
      AND EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id = l.achievement_id
                  AND c.scholar_id = l.scholar_id AND c.role_code = 'author' AND c.status = 'confirmed')
    GROUP BY p.id, p.data_scope
    HAVING count(*) > 1
), edges AS (
    SELECT na.id AS source_id, nb.id AS target_id,
           array_agg(p.id ORDER BY p.public_id) AS paper_ids,
           count(*) FILTER (WHERE p.data_scope = 'real') AS real_count,
           count(*) FILTER (WHERE p.data_scope = 'simulated') AS simulated_count
    FROM coauthor_edge_evidences e
    JOIN papers p ON p.id = e.achievement_id
    JOIN nodes na ON na.internal_id = e.scholar_a_id
    JOIN nodes nb ON nb.internal_id = e.scholar_b_id
    WHERE (SELECT count(*) FROM nodes) < $6
      AND EXISTS (SELECT 1 FROM contributions c WHERE c.scholar_id = e.scholar_a_id
                  AND c.achievement_id = e.achievement_id AND c.role_code = 'author' AND c.status = 'confirmed')
      AND EXISTS (SELECT 1 FROM contributions c WHERE c.scholar_id = e.scholar_b_id
                  AND c.achievement_id = e.achievement_id AND c.role_code = 'author' AND c.status = 'confirmed')
    GROUP BY na.id, nb.id
    LIMIT $7
), changed AS MATERIALIZED (
    -- Visibility changes the projector has not applied, with both sides of merges and splits.
    SELECT DISTINCT e.object_kind AS kind, ids.id::uuid AS public_id
    FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id = d.outbox_event_id
    CROSS JOIN LATERAL (
        SELECT e.object_public_id::text AS id
        UNION ALL
        SELECT value #>> '{}'
        FROM unnest(ARRAY['$.survivor_id[*]', '$.absorbed_ids[*]',
                          '$.original_id[*]', '$.replacement_ids[*]']::jsonpath[]) keys(path),
             jsonb_path_query(e.payload, keys.path) value
    ) ids
    WHERE d.consumer_name = $9 AND d.status <> 'succeeded' AND e.priority = $8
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
)
SELECT
    COALESCE((SELECT jsonb_agg(jsonb_build_object('id', id, 'name', name) ORDER BY id) FROM nodes), '[]') AS nodes,
    COALESCE((SELECT jsonb_agg(to_jsonb(edges)) FROM edges), '[]') AS edges,
    COALESCE((SELECT jsonb_agg(to_jsonb(large_papers)) FROM large_papers), '[]') AS large_papers,
    -- 两类证据混合后仍按论文公开编号分页。
    COALESCE(array_agg(p.id ORDER BY p.public_id) FILTER (WHERE EXISTS (SELECT FROM large_papers)), '{}') AS paper_order,
    count(*) FILTER (WHERE p.data_scope = 'real') AS real_count,
    count(*) FILTER (WHERE p.data_scope = 'simulated') AS simulated_count,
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
        JOIN authors own ON own.scholar_id = s.id
        JOIN authors other ON other.achievement_id = own.achievement_id AND other.scholar_id <> s.id
        JOIN nodes n ON n.internal_id = other.scholar_id
        WHERE changed.kind = 'scholar'
          AND (cardinality($5::uuid[]) = 0 OR EXISTS (
              SELECT 1 FROM authors a JOIN selected_organizations o ON o.id = a.affiliation_org_id
              WHERE a.scholar_id = s.id
          ))
    ) AS rebuilding,
    (SELECT COALESCE(max(id), 0) FROM outbox_events
     WHERE priority = $8 AND object_kind IN ('achievement', 'scholar') AND event_type <> 'SCHOLAR_MERGED') AS visibility_version,
    CURRENT_TIMESTAMP AS cutoff_at
FROM papers p
WHERE EXISTS (SELECT 1 FROM authors a JOIN nodes n ON n.internal_id = a.scholar_id WHERE a.achievement_id = p.id)
