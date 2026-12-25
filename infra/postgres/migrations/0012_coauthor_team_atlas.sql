CREATE TABLE IF NOT EXISTS coauthor_team_atlas (
    atlas_key TEXT PRIMARY KEY,
    graph_version BIGINT NOT NULL,
    visibility_ver BIGINT NOT NULL,
    eligible_scholars BIGINT NOT NULL,
    total_teams INTEGER NOT NULL,
    payload JSONB NOT NULL,
    generated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS coauthor_team_members (
    atlas_key TEXT NOT NULL,
    team_id UUID NOT NULL,
    scholar_id BIGINT NOT NULL,
    is_leader BOOLEAN NOT NULL DEFAULT FALSE,
    internal_degree INTEGER NOT NULL DEFAULT 0,
    paper_count INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (atlas_key, team_id, scholar_id)
);

CREATE INDEX IF NOT EXISTS ix_team_members_scholar
    ON coauthor_team_members (atlas_key, scholar_id) INCLUDE (team_id);
