CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- 团队切片按论文或学者读取已确认署名及所属机构。
CREATE INDEX IF NOT EXISTS ix_contributions_paper_author_affil
    ON contributions (achievement_id, scholar_id) INCLUDE (affiliation_org_id)
    WHERE role_code = 'author' AND status = 'confirmed';
CREATE INDEX IF NOT EXISTS ix_contributions_scholar_author_affil
    ON contributions (scholar_id, achievement_id) INCLUDE (affiliation_org_id)
    WHERE role_code = 'author' AND status = 'confirmed';

CREATE INDEX IF NOT EXISTS ix_org_source_mappings_confirmed_org
    ON organization_source_mappings (organization_id, source_id, external_org_key)
    WHERE confirmed;
CREATE INDEX IF NOT EXISTS ix_organizations_normalized_name_trgm
    ON organizations USING gin (normalized_name gin_trgm_ops) WHERE status = 'active';
CREATE INDEX IF NOT EXISTS ix_organizations_canonical_name_trgm
    ON organizations USING gin (lower(canonical_name) gin_trgm_ops) WHERE status = 'active';
