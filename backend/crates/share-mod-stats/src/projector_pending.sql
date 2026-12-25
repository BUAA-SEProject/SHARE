WITH due AS MATERIALIZED (
    SELECT d.id, d.outbox_event_id
    FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id=d.outbox_event_id
    WHERE consumer_name = $1 AND status = 'pending' AND available_at <= CURRENT_TIMESTAMP
    ORDER BY e.priority,d.id LIMIT 5000
    FOR UPDATE OF d SKIP LOCKED
)
SELECT d.id,
       CASE
           WHEN EXISTS (
               SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
           ) THEN NULL
           -- 门户修改和重新公开使用相同的事件与载荷，按同版本发布记录区分。
           WHEN e.event_type = $3 AND e.priority <> $2
                AND COALESCE(e.payload->>'change_kind', '') NOT IN ('contribution_link','identity_undo')
                AND NOT (e.payload ?| ARRAY['before_scholar_ids','after_scholar_ids','affected_scholar_ids','affected_achievement_ids',
                                                'survivor_id','absorbed_ids'])
                AND NOT EXISTS (
               SELECT 1 FROM audit_logs l
               WHERE l.target_kind = 'scholar' AND l.target_public_id = e.object_public_id
                 AND l.operation_id = 'set_publication' AND l.after_version = e.object_version
           ) THEN NULL
           WHEN e.object_kind NOT IN ('achievement', 'scholar', 'topic', 'organization') THEN NULL
           WHEN e.payload->>'data_scope' IN ('real', 'simulated') THEN e.payload->>'data_scope'
           ELSE COALESCE(
               (SELECT a.data_scope FROM achievements a
                WHERE e.object_kind = 'achievement' AND a.public_id = e.object_public_id),
               (SELECT s.data_scope FROM scholars s
                WHERE e.object_kind = 'scholar' AND s.public_id = e.object_public_id),
               'mixed')
       END AS rebuild_scope,
       e.object_kind,
       e.object_public_id,
       e.object_version,
       e.event_type, e.payload
FROM due d JOIN outbox_events e ON e.id = d.outbox_event_id
