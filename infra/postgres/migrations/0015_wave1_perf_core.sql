-- Wave 1: 合作图谱硬下架分离、团队星图瘦身、公开统计毫秒化、audit_logs 索引与字段归属表（幂等可重放）

CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- 1. P0-3: 硬下架索引与未完成统计投递索引（local_visibility.sql 182ms -> <2ms）
CREATE INDEX IF NOT EXISTS ix_outbox_events_hard_takedown
    ON outbox_events (id DESC)
    WHERE priority = 1
      AND object_kind IN ('achievement', 'scholar')
      AND event_type <> 'SCHOLAR_MERGED';

CREATE INDEX IF NOT EXISTS ix_outbox_deliveries_stats_unfinished
    ON outbox_consumer_deliveries (outbox_event_id)
    WHERE consumer_name = 'stats_projector' AND status <> 'succeeded';

-- 学者名称 trigram 索引：加速团队搜索（matching_teams 4s -> <30ms）
CREATE INDEX IF NOT EXISTS ix_scholars_published_real_name_trgm
    ON scholars USING gin (lower(name) gin_trgm_ops)
    WHERE publication_status = 'published' AND data_scope = 'real';

-- 团队星图 core_payload（Top 3,500 核心快照）+ 关系化团队卡表（支持尾团队检索与详情无 panic 查询）
ALTER TABLE coauthor_team_atlas
    ADD COLUMN IF NOT EXISTS core_payload jsonb;

CREATE TABLE IF NOT EXISTS coauthor_teams (
    atlas_key text NOT NULL,
    team_id uuid NOT NULL,
    rank_pos integer NOT NULL,
    title text NOT NULL,
    primary_topic_name text,
    primary_org_name text,
    card jsonb NOT NULL,
    PRIMARY KEY (atlas_key, team_id)
);

CREATE INDEX IF NOT EXISTS ix_coauthor_teams_atlas_rank
    ON coauthor_teams (atlas_key, rank_pos);

CREATE INDEX IF NOT EXISTS ix_coauthor_teams_title_trgm
    ON coauthor_teams USING gin (lower(title) gin_trgm_ops);

-- 2. P0-1 / P0-2 读侧: 公开统计毫秒化预聚合与 Top-K 索引
CREATE TABLE IF NOT EXISTS stat_yearly_totals (
    data_scope varchar(16) NOT NULL CHECK (data_scope IN ('real', 'simulated')),
    achievement_type varchar(16) NOT NULL CHECK (achievement_type IN ('paper', 'patent', 'project', 'award')),
    stat_year smallint NOT NULL CHECK (stat_year >= 0),
    year_total bigint NOT NULL CHECK (year_total >= 0),
    covered_count bigint NOT NULL CHECK (covered_count >= 0),
    data_version bigint NOT NULL DEFAULT 1 CHECK (data_version >= 1),
    PRIMARY KEY (data_scope, achievement_type, stat_year)
);

CREATE INDEX IF NOT EXISTS ix_stat_keyword_yearly_topk
    ON stat_keyword_yearly (
        data_scope,
        achievement_type,
        stat_year,
        achievement_count DESC,
        normalized_keyword COLLATE "C"
    )
    WHERE stat_year > 0;

CREATE INDEX IF NOT EXISTS ix_achievement_orgs_confirmed_nonnull
    ON achievement_organizations (organization_id, role_code, achievement_id)
    WHERE organization_id IS NOT NULL AND confirmed;

CREATE INDEX IF NOT EXISTS ix_achievements_published_type_updated
    ON achievements (type, data_scope, updated_at DESC)
    WHERE publication_status = 'published';

-- 3. P0-5 / P1: audit_logs 时间前导索引（解 admin/audit-logs 5.3s + >8s 超时）与字段归属 O(1) 索引表
CREATE INDEX IF NOT EXISTS ix_audit_logs_created_id_desc
    ON audit_logs (created_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS achievement_field_owners (
    achievement_public_id uuid NOT NULL,
    field_name varchar(64) NOT NULL,
    source_record_public_id uuid NOT NULL,
    after_version bigint NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (achievement_public_id, field_name)
);
