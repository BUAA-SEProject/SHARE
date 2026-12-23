CREATE INDEX IF NOT EXISTS ix_coauthor_edge_scope_a
    ON coauthor_edge_evidences (data_scope, scholar_a_id);

CREATE INDEX IF NOT EXISTS ix_coauthor_edge_scope_b
    ON coauthor_edge_evidences (data_scope, scholar_b_id);
