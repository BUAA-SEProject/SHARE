-- 0021: 学者中文名规范化与免费外部权威源富化支持（100% 幂等）
-- 1) 扩展 governance_decisions.decision_kind 枚举，允许记录可撤销的 'enrich_name' 决策；
-- 2) 新增 scholar_external_enrich_state 表，按 (scholar_id, source_kind) 追踪断点续跑与来源证据。

BEGIN;

DO $$
DECLARE
    con_name text;
BEGIN
    FOR con_name IN
        SELECT conname
        FROM pg_constraint
        WHERE conrelid = 'public.governance_decisions'::regclass
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%decision_kind%'
    LOOP
        EXECUTE format('ALTER TABLE public.governance_decisions DROP CONSTRAINT %I', con_name);
    END LOOP;

    ALTER TABLE public.governance_decisions
        ADD CONSTRAINT ck_governance_decisions_kind
        CHECK (decision_kind IN (
            'link_contributions',
            'merge_scholar',
            'keep_separate',
            'exclude',
            'undo',
            'enrich_name'
        ));
END
$$;

CREATE TABLE IF NOT EXISTS scholar_external_enrich_state (
    scholar_id bigint NOT NULL REFERENCES scholars(id) ON DELETE CASCADE,
    source_kind varchar(24) NOT NULL CHECK (source_kind IN ('openalex', 'orcid', 'wikidata')),
    status varchar(24) NOT NULL CHECK (status IN ('promoted', 'alias_added', 'no_match', 'ambiguous', 'error')),
    matched_han varchar(64),
    expanded_latin varchar(200),
    source_url text,
    payload jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(payload) = 'object'),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (scholar_id, source_kind)
);

CREATE INDEX IF NOT EXISTS ix_scholar_ext_enrich_source_status
    ON scholar_external_enrich_state (source_kind, status, fetched_at DESC);

COMMIT;
