WITH catalog AS (
    SELECT count(*) AS total_achievements,
           count(*) FILTER (WHERE type = 'paper') AS papers,
           count(*) FILTER (WHERE type = 'patent') AS patents,
           count(*) FILTER (WHERE type = 'project') AS projects,
           count(*) FILTER (WHERE type = 'award') AS awards,
           (SELECT count(*) FROM scholars
            WHERE data_scope = 'real' AND publication_status = 'published') AS total_scholars,
           (SELECT count(*) FROM organizations o
            WHERE o.status = 'active' AND (
                EXISTS (SELECT FROM achievement_organizations ao
                        JOIN achievements a ON a.id = ao.achievement_id
                        WHERE ao.organization_id = o.id AND ao.confirmed
                          AND a.data_scope = 'real' AND a.publication_status = 'published')
                OR EXISTS (SELECT FROM contributions c JOIN achievements a ON a.id = c.achievement_id
                           WHERE c.affiliation_org_id = o.id
                             AND a.data_scope = 'real' AND a.publication_status = 'published')
            )) AS total_organizations
    FROM achievements WHERE data_scope = 'real' AND publication_status = 'published'
), pending_queues AS (
    SELECT (SELECT count(*) FROM claim_applications WHERE claim_status IN ('submitted','verifying','needs_supplement','pending_review')) AS claims,
           (SELECT count(*) FROM submissions WHERE status = 'submitted') +
           (SELECT count(*) FROM corrections WHERE status = 'submitted') AS changes,
           (SELECT count(*) FROM privacy_requests WHERE status = 'submitted') AS privacy,
           (SELECT count(*) FROM governance_cases WHERE state = 'needs_human_review') AS reviews,
           (SELECT count(*) FROM ownership_disputes WHERE status = 'open') AS disputes,
           (SELECT count(*) FROM notification_delivery_attempts WHERE is_latest AND status = 'dead') AS dead_letters
), pipeline AS (
    SELECT (SELECT count(*) FROM collection_tasks WHERE status IN ('queued','running','retrying')) AS active_tasks,
           (SELECT count(*) FROM collection_tasks WHERE status = 'failed'
            AND finished_at >= now() - interval '24 hours') AS failed_tasks_24h,
           (SELECT count(*) FROM outbox_consumer_deliveries
            WHERE consumer_name = 'search_projector' AND status = 'pending') AS pending_search_events,
           (SELECT count(*) FROM outbox_consumer_deliveries
            WHERE consumer_name = 'stats_projector' AND status = 'pending') AS pending_stats_events,
           count(*) FILTER (WHERE status = 'enabled') AS enabled_sources,
           count(*) AS total_sources
    FROM data_sources
), recent_tasks AS (
    SELECT t.public_id AS id, s.public_id AS source_id, s.name AS source_name,
           t.status, t.processed_count, t.new_count, t.created_at
    FROM collection_tasks t JOIN data_sources s ON s.id = t.source_id
    ORDER BY t.created_at DESC, t.id DESC LIMIT 5
), sources AS (
    SELECT s.public_id AS id, s.name, s.acquisition_method AS kind, s.status, t.last_success_at
    FROM data_sources s LEFT JOIN (
        SELECT source_id, max(finished_at) AS last_success_at
        FROM collection_tasks WHERE status = 'succeeded' GROUP BY source_id
    ) t ON t.source_id = s.id
    ORDER BY s.name, s.id
)
SELECT jsonb_build_object(
    'catalog', catalog, 'pending_queues', pending_queues, 'pipeline', pipeline,
    'recent_tasks', coalesce((SELECT jsonb_agg(t) FROM recent_tasks t), '[]'),
    'sources', coalesce((SELECT jsonb_agg(s) FROM sources s), '[]')
) FROM catalog, pending_queues, pipeline
