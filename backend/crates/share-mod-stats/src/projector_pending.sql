SELECT e.id AS event_id,
       CASE WHEN e.object_kind = 'achievement' THEN e.payload->>'data_scope' END AS scope
FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id = d.outbox_event_id
WHERE d.consumer_name = $1 AND d.status = 'pending' AND d.available_at <= CURRENT_TIMESTAMP
  AND NOT EXISTS (
      SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
  )
