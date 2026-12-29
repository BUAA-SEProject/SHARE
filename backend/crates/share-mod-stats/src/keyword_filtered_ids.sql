-- 同一维度内去重，机构与学科同时指定时只返回交集。
WITH RECURSIVE org_path AS (
    SELECT id, merged_into_id FROM organizations WHERE public_id = ANY($1)
    UNION
    SELECT o.id, o.merged_into_id FROM organizations o JOIN org_path p ON o.id=p.merged_into_id
), orgs AS (
    SELECT id FROM org_path WHERE merged_into_id IS NULL
    UNION
    SELECT o.id FROM organizations o JOIN orgs p ON o.merged_into_id=p.id
), subjects AS (
    SELECT id, system, system_version FROM topics WHERE public_id=ANY($2) AND active
    UNION
    SELECT t.id, t.system, t.system_version FROM topics t JOIN subjects p
      ON t.parent_id=p.id AND t.system=p.system AND t.system_version=p.system_version
    WHERE t.active
), org_ids AS (
    SELECT ao.achievement_id FROM achievement_organizations ao
    WHERE ao.confirmed AND ao.organization_id IS NOT NULL
      AND ao.organization_id = ANY(ARRAY(SELECT id FROM orgs))
      AND ($3::text, ao.role_code) IN (('paper','affiliation'),('patent','applicant'),
          ('patent','rightsholder'),('project','host'),('award','completing_organization'))
), topic_ids AS (
    SELECT ac.achievement_id FROM achievement_classifications ac
    WHERE ac.topic_id = ANY(ARRAY(SELECT id FROM subjects))
)
SELECT achievement_id FROM org_ids
WHERE cardinality($2::uuid[]) = 0 OR achievement_id IN (SELECT achievement_id FROM topic_ids)
UNION
SELECT achievement_id FROM topic_ids WHERE cardinality($1::uuid[]) = 0
