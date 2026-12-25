-- Wave 3 Round 2 性能补齐：
-- 1. coauthor_team_atlas 预计算 overview_seeds（消除冷启 / 缓存失效 5.14s overview_seeds 慢查）
-- 2. 非公开/非真实学者与非公开真实论文微索引（~1.6 MB，加速 large_orgs <150ms 与 overview_seeds 0 溢盘流式扫描）
-- 3. 审批收件箱待办部分索引（消除 inbox.sql 五表历史行全扫）

ALTER TABLE coauthor_team_atlas
    ADD COLUMN IF NOT EXISTS overview_seeds jsonb;

CREATE INDEX IF NOT EXISTS ix_scholars_non_public_real_id
    ON scholars (id)
    WHERE NOT (data_scope = 'real' AND publication_status = 'published');

CREATE INDEX IF NOT EXISTS ix_achievements_non_public_real_paper_id
    ON achievements (id)
    WHERE NOT (type = 'paper' AND data_scope = 'real' AND publication_status = 'published');

CREATE INDEX IF NOT EXISTS ix_claim_apps_pending_created
    ON claim_applications (created_at DESC)
    WHERE claim_status IN ('submitted', 'verifying', 'needs_supplement', 'pending_review');

CREATE INDEX IF NOT EXISTS ix_submissions_submitted_created
    ON submissions (created_at DESC)
    WHERE status = 'submitted';

CREATE INDEX IF NOT EXISTS ix_corrections_submitted_created
    ON corrections (created_at DESC)
    WHERE status = 'submitted';

CREATE INDEX IF NOT EXISTS ix_privacy_requests_submitted_created
    ON privacy_requests (created_at DESC)
    WHERE status = 'submitted';

CREATE INDEX IF NOT EXISTS ix_ownership_disputes_open_created
    ON ownership_disputes (created_at DESC)
    WHERE status = 'open';
