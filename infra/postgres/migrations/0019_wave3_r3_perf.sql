-- Wave 3 Round 3 性能补齐：
-- 为 AI 治理总览当日自动决策计数补充部分索引，消除 governance_decisions 385ms 全表并行扫。
CREATE INDEX IF NOT EXISTS ix_governance_decisions_auto_created
    ON governance_decisions (created_at)
    WHERE decided_by_kind IN ('ai', 'rule');
