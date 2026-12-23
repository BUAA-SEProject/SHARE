CREATE INDEX IF NOT EXISTS idx_source_records_task_achievement
    ON source_records (task_id, achievement_id);

CREATE INDEX IF NOT EXISTS idx_review_cases_resolved_target
    ON review_cases (target_public_id) WHERE status = 'resolved';

CREATE INDEX IF NOT EXISTS idx_project_annual_fundings_lookup
    ON project_annual_fundings (achievement_id, fiscal_year, external_grant_id);

CREATE INDEX IF NOT EXISTS idx_contributions_affiliation_org
    ON contributions (affiliation_org_id) WHERE affiliation_org_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_source_person_mappings_scholar
    ON scholar_source_mappings (scholar_id) WHERE scholar_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_achievements_award_title
    ON achievements (data_scope, normalized_title) WHERE type = 'award';

CREATE INDEX IF NOT EXISTS idx_outbox_events_urgent
    ON outbox_events (priority, id) WHERE priority < 100;

CREATE INDEX IF NOT EXISTS idx_outbox_deliveries_processing
    ON outbox_consumer_deliveries (consumer_name, available_at, id) WHERE status = 'processing';

CREATE INDEX IF NOT EXISTS idx_coauthor_evidences_achievement
    ON coauthor_edge_evidences (achievement_id);
