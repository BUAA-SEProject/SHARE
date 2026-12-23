CREATE INDEX IF NOT EXISTS idx_outbox_unfinished
    ON outbox_consumer_deliveries (consumer_name, outbox_event_id)
    INCLUDE (status, available_at)
    WHERE status <> 'succeeded';
