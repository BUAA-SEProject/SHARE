BEGIN;

-- 1. 扩展 scholar_name_keys.key_kind，支持 Plan B v3 的 canonical 与 initial 规范键
ALTER TABLE scholar_name_keys
    DROP CONSTRAINT IF EXISTS scholar_name_keys_key_kind_check;
ALTER TABLE scholar_name_keys
    ADD CONSTRAINT scholar_name_keys_key_kind_check
    CHECK (key_kind IN ('exact', 'sorted_latin', 'pinyin', 'alias', 'canonical', 'initial'));

-- 2. 为未消歧署名增加规范姓名键列与部分索引，避免全表扫描与借用 governance_cases 当索引
ALTER TABLE contributions
    ADD COLUMN IF NOT EXISTS canonical_name_key varchar(200);
CREATE INDEX IF NOT EXISTS ix_contributions_unresolved_canonical
    ON contributions (canonical_name_key, id)
    WHERE status = 'unresolved' AND scholar_id IS NULL;

-- 3. 为 governance_dirty_buckets 补齐分层优先级与退避重试/死信可观测字段
ALTER TABLE governance_dirty_buckets
    ADD COLUMN IF NOT EXISTS priority_tier smallint NOT NULL DEFAULT 2,
    ADD COLUMN IF NOT EXISTS next_retry_at timestamptz,
    ADD COLUMN IF NOT EXISTS last_error text;
CREATE INDEX IF NOT EXISTS ix_gov_dirty_buckets_schedule
    ON governance_dirty_buckets (priority_tier ASC, COALESCE(next_retry_at, updated_at) ASC, id ASC)
    WHERE claimed_version IS NULL OR claimed_version < evidence_version;

-- 4. 将 scholars.orcid 唯一约束改为按 data_scope 隔离，避免 simulated 基准集与 real 碰撞（保留正则 CHECK）
ALTER TABLE scholars
    DROP CONSTRAINT IF EXISTS scholars_orcid_key;
CREATE UNIQUE INDEX IF NOT EXISTS ux_scholars_scope_orcid
    ON scholars (data_scope, orcid)
    WHERE orcid IS NOT NULL;

-- 5. Layer 0 同 ORCID 全局汇聚与学者合并事务专用部分索引（避免全表扫描 125 万行 contributions）
CREATE INDEX IF NOT EXISTS ix_contributions_confirmed_orcid
    ON contributions ((evidence->0->>'orcid'), scholar_id)
    WHERE status = 'confirmed' AND evidence->0->>'orcid' IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_contributions_scholar_any
    ON contributions (scholar_id, id)
    WHERE scholar_id IS NOT NULL;

COMMIT;
