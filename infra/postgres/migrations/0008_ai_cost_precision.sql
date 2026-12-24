BEGIN;

-- 以 1e-8 元（0.01 微元）精确累计当日模型费用，消除按单次请求向上取整分导致的虚高偏差。
ALTER TABLE ai_usage_daily
    ADD COLUMN IF NOT EXISTS cost_nano_cny bigint NOT NULL DEFAULT 0;

COMMIT;
