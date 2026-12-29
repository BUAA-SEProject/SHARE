-- AI 自动治理决策流默认按 confidence ASC NULLS LAST, id DESC 排序；
-- 补充部分与全量索引，配合显式 SQL 过滤条件消除 29 万行全表顺序扫描与 top-N 排序。
CREATE INDEX IF NOT EXISTS ix_gov_decisions_active_conf_id
    ON governance_decisions (confidence ASC NULLS LAST, id DESC)
    WHERE undone_by_decision_id IS NULL;

CREATE INDEX IF NOT EXISTS ix_gov_decisions_conf_id
    ON governance_decisions (confidence ASC NULLS LAST, id DESC);

CREATE INDEX IF NOT EXISTS ix_gov_decisions_filter_conf_id
    ON governance_decisions (decision_kind, decided_by_kind, confidence ASC NULLS LAST, id DESC)
    WHERE undone_by_decision_id IS NULL;
