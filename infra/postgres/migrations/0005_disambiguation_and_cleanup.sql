BEGIN;

CREATE TABLE IF NOT EXISTS disambiguation_exclusions (
    id BIGSERIAL PRIMARY KEY,
    pair_kind VARCHAR(32) NOT NULL CHECK (pair_kind IN ('scholar_merge', 'contribution_link')),
    primary_scholar_id BIGINT NOT NULL REFERENCES scholars(id) ON DELETE CASCADE,
    secondary_scholar_id BIGINT REFERENCES scholars(id) ON DELETE CASCADE,
    organization_id BIGINT REFERENCES organizations(id) ON DELETE CASCADE,
    raw_name VARCHAR(256),
    reason TEXT NOT NULL DEFAULT '',
    decided_by BIGINT REFERENCES accounts(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX IF NOT EXISTS ux_disambig_excl_merge
    ON disambiguation_exclusions (LEAST(primary_scholar_id, secondary_scholar_id),
                                 GREATEST(primary_scholar_id, secondary_scholar_id))
    WHERE pair_kind = 'scholar_merge' AND secondary_scholar_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS ux_disambig_excl_contrib
    ON disambiguation_exclusions (primary_scholar_id, organization_id, lower(btrim(raw_name)))
    WHERE pair_kind = 'contribution_link' AND organization_id IS NOT NULL AND raw_name IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_contributions_unresolved_ach
    ON contributions (achievement_id, raw_name) WHERE status = 'unresolved' AND scholar_id IS NULL;
CREATE INDEX IF NOT EXISTS ix_contributions_unresolved_name
    ON contributions (raw_name, achievement_id) WHERE status = 'unresolved' AND scholar_id IS NULL;
-- 与拼音召回使用相同的紧凑姓名表达式，避免逐个扫描学者。
CREATE INDEX IF NOT EXISTS ix_scholars_pinyin_key
    ON scholars (regexp_replace(lower(name COLLATE "C"), '[^a-z]', '', 'g'))
    WHERE data_scope = 'real' AND publication_status IN ('published', 'candidate');
CREATE INDEX IF NOT EXISTS ix_review_cases_open_contribution
    ON review_cases (target_public_id) WHERE status = 'open' AND target_type = 'contribution';

-- 结案必须记录复核人。没有可回避提交人的管理员时保留原单，供下次部署处理。
WITH cleanup AS (
    SELECT r.id, (SELECT id FROM accounts WHERE is_admin AND id IS DISTINCT FROM r.submitter_account_id
                  ORDER BY id LIMIT 1) AS reviewer
    FROM review_cases r
    WHERE status = 'open' AND (
        (case_type = 'identity_unknown' AND severity = 'S3'
         AND quarantine_reason = 'unresolved_contributor' AND jsonb_array_length(candidates) = 0)
        OR (case_type = 'field_missing' AND quarantine_reason IN ('invalid_project', 'missing_project_title'))
    )
)
UPDATE review_cases r SET status = 'resolved', reviewer_account_id = cleanup.reviewer,
    decision = CASE WHEN case_type = 'identity_unknown' THEN 'retain_separate' ELSE 'quarantine' END,
    reason = CASE WHEN case_type = 'identity_unknown'
        THEN '系统规则升级：无候选冲突的待归并署名改由聚合 AI 消歧处理，不再占用人工复核队列'
        ELSE '系统规则升级：源站未公开项目标题的记录仅保留隔离统计，不再占用人工复核队列' END,
    resolved_at = now(), version = version + 1
FROM cleanup WHERE r.id = cleanup.id AND cleanup.reviewer IS NOT NULL AND r.status = 'open';

COMMIT;
