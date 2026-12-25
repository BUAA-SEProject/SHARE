-- AI 治理、外键反查与脏桶调度核心性能索引（消除全表扫描与锁竞争）。
CREATE INDEX IF NOT EXISTS ix_scholar_source_mappings_ext_key
    ON scholar_source_mappings (external_author_key);

CREATE INDEX IF NOT EXISTS ix_scholar_name_keys_pattern
    ON scholar_name_keys (name_key varchar_pattern_ops, scholar_id)
    WHERE key_kind IN ('canonical', 'initial');

CREATE INDEX IF NOT EXISTS ix_gov_dirty_buckets_claim
    ON governance_dirty_buckets (priority_tier ASC, COALESCE(next_retry_at, updated_at) ASC, id ASC)
    WHERE attempts < 5 AND (claimed_version IS NULL OR claimed_version < evidence_version);

CREATE INDEX IF NOT EXISTS ix_gov_dirty_buckets_active_lease
    ON governance_dirty_buckets (lease_until)
    WHERE lease_until IS NOT NULL;

CREATE INDEX IF NOT EXISTS ix_gov_case_members_public
    ON governance_case_members (member_kind, member_public_id, case_id);

CREATE INDEX IF NOT EXISTS ix_disambig_excl_contrib_id
    ON disambiguation_exclusions (contribution_id)
    WHERE contribution_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS ix_gov_cases_org_key_active
    ON governance_cases (organization_id, name_key)
    WHERE state IN ('awaiting_evidence', 'needs_human_review');
