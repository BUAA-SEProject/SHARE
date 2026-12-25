-- Wave 0: 表级 autovacuum 调优与定期清理辅助索引（幂等可重放）

-- 高周转表降低 autovacuum 触发阈值并提高回收速率，避免死元组与 Heap Fetches 累积
ALTER TABLE scholars SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_analyze_scale_factor = 0.01,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE contributions SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_analyze_scale_factor = 0.01,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE achievements SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_analyze_scale_factor = 0.01,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE outbox_consumer_deliveries SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_analyze_scale_factor = 0.01,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE outbox_events SET (
    autovacuum_vacuum_scale_factor = 0.05,
    autovacuum_analyze_scale_factor = 0.02,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE coauthor_team_members SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_analyze_scale_factor = 0.01,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE stat_keyword_yearly SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_analyze_scale_factor = 0.01,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE coauthor_edge_evidences SET (
    autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_analyze_scale_factor = 0.01,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE audit_logs SET (
    autovacuum_vacuum_scale_factor = 0.05,
    autovacuum_analyze_scale_factor = 0.02,
    autovacuum_vacuum_cost_limit = 2000
);
ALTER TABLE sessions SET (
    autovacuum_vacuum_scale_factor = 0.05,
    autovacuum_analyze_scale_factor = 0.02
);
ALTER TABLE idempotency_records SET (
    autovacuum_vacuum_scale_factor = 0.05,
    autovacuum_analyze_scale_factor = 0.02
);

DO $$
BEGIN
    IF to_regclass('public.governance_dirty_buckets') IS NOT NULL THEN
        EXECUTE 'ALTER TABLE governance_dirty_buckets SET (
            autovacuum_vacuum_scale_factor = 0.01,
            autovacuum_analyze_scale_factor = 0.01,
            autovacuum_vacuum_cost_limit = 2000
        )';
    END IF;
END $$;

-- 定期清理（Housekeeping）索引：支持小批界定删除而不全表扫描
CREATE INDEX IF NOT EXISTS ix_idempotency_expires_at
    ON idempotency_records (expires_at);

CREATE INDEX IF NOT EXISTS ix_outbox_deliveries_succeeded_processed
    ON outbox_consumer_deliveries (processed_at)
    WHERE status = 'succeeded';

CREATE INDEX IF NOT EXISTS ix_outbox_events_normal_created
    ON outbox_events (created_at)
    WHERE priority > 1;

CREATE INDEX IF NOT EXISTS ix_stat_summary_meta_event_generated
    ON stat_summary_meta (generated_at)
    WHERE summary_key LIKE 'stats:event:%';
