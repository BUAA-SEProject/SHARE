SELECT d.id,
       CASE
           WHEN EXISTS (
               SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
           ) THEN NULL
           WHEN e.object_kind = 'achievement' AND e.payload->>'data_scope' IN ('real', 'simulated')
               THEN e.payload->>'data_scope'
           ELSE 'mixed'
       END AS rebuild_scope
FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id = d.outbox_event_id
WHERE d.consumer_name = $1 AND d.status = 'pending' AND d.available_at <= CURRENT_TIMESTAMP
FOR UPDATE OF d SKIP LOCKED
