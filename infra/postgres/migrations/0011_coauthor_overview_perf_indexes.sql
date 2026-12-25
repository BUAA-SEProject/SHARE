CREATE INDEX IF NOT EXISTS ix_outbox_events_visibility_tighten
    ON outbox_events (id DESC)
    WHERE priority = 1 AND object_kind IN ('achievement', 'scholar');

CREATE INDEX IF NOT EXISTS ix_contributions_org_confirmed
    ON contributions (affiliation_org_id, scholar_id, achievement_id)
    WHERE role_code = 'author' AND status = 'confirmed' AND affiliation_org_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS ix_contributions_paper_author_confirmed
    ON contributions (achievement_id, scholar_id)
    WHERE role_code = 'author' AND status = 'confirmed';

CREATE INDEX IF NOT EXISTS ix_contributions_scholar_author_confirmed
    ON contributions (scholar_id, achievement_id)
    WHERE role_code = 'author' AND status = 'confirmed';
