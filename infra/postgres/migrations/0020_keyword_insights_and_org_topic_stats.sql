-- 热词按原词回查整个统计区间，保留年度排名索引。
CREATE INDEX IF NOT EXISTS ix_stat_keyword_yearly_lookup
    ON stat_keyword_yearly (data_scope, achievement_type, normalized_keyword, stat_year)
    WHERE stat_year > 0;

CREATE TABLE IF NOT EXISTS stat_keyword_org_yearly (
    data_scope text NOT NULL,
    achievement_type text NOT NULL,
    organization_id bigint NOT NULL,
    stat_year integer NOT NULL,
    normalized_keyword text NOT NULL,
    achievement_count integer NOT NULL,
    data_version bigint NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (data_scope, achievement_type, organization_id, normalized_keyword, stat_year)
) WITH (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.01,
        autovacuum_vacuum_cost_limit = 2000);

CREATE INDEX IF NOT EXISTS ix_stat_kw_org_yearly_topk
    ON stat_keyword_org_yearly (data_scope, achievement_type, organization_id, stat_year,
                                achievement_count DESC, normalized_keyword COLLATE "C")
    WHERE stat_year > 0;
CREATE INDEX IF NOT EXISTS ix_stat_kw_org_yearly_partition
    ON stat_keyword_org_yearly (data_scope, achievement_type, stat_year);

CREATE TABLE IF NOT EXISTS stat_keyword_topic_yearly (
    data_scope text NOT NULL,
    achievement_type text NOT NULL,
    system_version text NOT NULL,
    topic_id bigint NOT NULL,
    stat_year integer NOT NULL,
    normalized_keyword text NOT NULL,
    achievement_count integer NOT NULL,
    data_version bigint NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (data_scope, achievement_type, system_version, topic_id, normalized_keyword, stat_year)
) WITH (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.01,
        autovacuum_vacuum_cost_limit = 2000);

CREATE INDEX IF NOT EXISTS ix_stat_kw_topic_yearly_topk
    ON stat_keyword_topic_yearly (data_scope, achievement_type, system_version, topic_id, stat_year,
                                  achievement_count DESC, normalized_keyword COLLATE "C")
    WHERE stat_year > 0;
CREATE INDEX IF NOT EXISTS ix_stat_kw_topic_yearly_partition
    ON stat_keyword_topic_yearly (data_scope, achievement_type, stat_year);

-- 单个机构或学科的分母包含无关键词成果，不能从各词频次之和推算。
CREATE TABLE IF NOT EXISTS stat_keyword_dimension_totals (
    data_scope text NOT NULL,
    achievement_type text NOT NULL,
    dimension text NOT NULL,
    dimension_id bigint NOT NULL,
    stat_year integer NOT NULL,
    year_total bigint NOT NULL,
    covered_count bigint NOT NULL,
    data_version bigint NOT NULL,
    PRIMARY KEY (data_scope, achievement_type, dimension, dimension_id, stat_year)
) WITH (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.01,
        autovacuum_vacuum_cost_limit = 1000);

CREATE INDEX IF NOT EXISTS ix_stat_kw_dim_totals_partition
    ON stat_keyword_dimension_totals (data_scope, achievement_type, stat_year);

ALTER TABLE coauthor_team_atlas ADD COLUMN IF NOT EXISTS total_edges bigint;
UPDATE coauthor_team_atlas SET total_edges = (payload->>'total_edges')::bigint
WHERE total_edges IS NULL AND payload ? 'total_edges';
