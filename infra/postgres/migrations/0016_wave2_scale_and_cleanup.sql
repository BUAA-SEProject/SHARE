-- Wave 2: 清理 456 MB 零扫描纯二级索引 + 治理/消歧热点索引（幂等可重放）

-- 1. 清理经生产实测 idx_scan=0 且非主键/非唯一约束的纯二级冗余索引（释放 ~456 MB 磁盘与写入放大）
DROP INDEX IF EXISTS ix_coauthor_edge_scope_year;
DROP INDEX IF EXISTS ix_audit_logs_request;
DROP INDEX IF EXISTS ix_contributions_confirmed_orcid;
DROP INDEX IF EXISTS ix_scholars_sorted_latin_tokens;
DROP INDEX IF EXISTS ix_source_records_pending_link;

-- 2. 消除 disambiguation_exclusions 431 seq_scan/s（runner.rs / snapshot.rs 学者对排除查询）
CREATE INDEX IF NOT EXISTS ix_disambig_excl_primary_pair
    ON disambiguation_exclusions (primary_scholar_id)
    WHERE secondary_scholar_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS ix_disambig_excl_secondary_pair
    ON disambiguation_exclusions (secondary_scholar_id)
    WHERE secondary_scholar_id IS NOT NULL;

-- 3. 治理后台高频查询索引（ownership_disputes & governance_decisions）
CREATE INDEX IF NOT EXISTS ix_ownership_disputes_scholar_status
    ON ownership_disputes (scholar_id, status);

CREATE INDEX IF NOT EXISTS ix_gov_decisions_filter_id_desc
    ON governance_decisions (decision_kind, decided_by_kind, id DESC);

CREATE INDEX IF NOT EXISTS ix_gov_decisions_active_id_desc
    ON governance_decisions (id DESC)
    WHERE undone_by_decision_id IS NULL;
