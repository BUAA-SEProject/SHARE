-- 在各维度内取并集，维度之间取交集。EXISTS 避免重复署名、父子学科放大词频。
WITH RECURSIVE org_path AS (
    SELECT id, merged_into_id FROM organizations WHERE public_id = ANY($5)
    UNION
    SELECT o.id, o.merged_into_id FROM organizations o JOIN org_path p ON o.id=p.merged_into_id
), orgs AS (
    SELECT id FROM org_path WHERE merged_into_id IS NULL
    UNION
    SELECT o.id FROM organizations o JOIN orgs p ON o.merged_into_id=p.id
), subjects AS (
    SELECT id, system, system_version FROM topics WHERE public_id=ANY($6) AND active
    UNION
    SELECT t.id, t.system, t.system_version FROM topics t JOIN subjects p
      ON t.parent_id=p.id AND t.system=p.system AND t.system_version=p.system_version
    WHERE t.active
), candidates AS NOT MATERIALIZED (
    SELECT a.public_id, a.publication_status, a.statistical_year::integer AS year, a.keywords
    FROM achievements a
    WHERE a.data_scope=ANY($1) AND a.type=$2 AND a.statistical_year BETWEEN $3 AND $4
      AND a.statistical_year <= EXTRACT(YEAR FROM CURRENT_DATE)
      AND (a.type <> 'award' OR a.type_details->>'release_status'='official')
      AND (a.type <> 'patent' OR a.type_details->>'granted_on' IS NOT NULL OR EXISTS (
          SELECT 1 FROM patent_publication_versions pv
          WHERE pv.achievement_id=a.id AND pv.is_grant AND pv.published_on IS NOT NULL))
      AND (cardinality($5::uuid[])=0 OR EXISTS (
          SELECT 1 FROM achievement_organizations ao JOIN orgs o ON ao.organization_id=o.id
          WHERE ao.achievement_id=a.id AND ao.confirmed AND
             (a.type,ao.role_code) IN (('paper','affiliation'),('patent','applicant'),
              ('patent','rightsholder'),('project','host'),('award','completing_organization'))))
      AND (cardinality($6::uuid[])=0 OR EXISTS (
          SELECT 1 FROM achievement_classifications ac JOIN subjects s ON ac.topic_id=s.id
          WHERE ac.achievement_id=a.id))
), works AS MATERIALIZED (
    SELECT year, keywords FROM candidates WHERE publication_status='published'
)
-- 年份 0 仅标记当前筛选范围内尚未完成的下架投递。
SELECT 0, NULL::text, 0::bigint, 0::bigint WHERE EXISTS (
    SELECT FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id=d.outbox_event_id
    JOIN candidates a ON a.public_id=e.object_public_id
    WHERE d.consumer_name='stats_projector' AND d.status<>'succeeded'
      AND e.priority=1 AND e.object_kind='achievement'
      AND COALESCE(e.payload->>'change_kind','') NOT IN ('contribution_link','identity_undo')
      AND NOT EXISTS (SELECT FROM stat_summary_meta WHERE summary_key='stats:event:'||e.id)
)
UNION ALL
SELECT year, NULL::text AS word, count(*) AS n,
       count(*) FILTER (WHERE EXISTS (SELECT FROM unnest(keywords) w WHERE char_length(btrim(w)) BETWEEN 1 AND 100)) AS covered
FROM works GROUP BY year
UNION ALL
SELECT year, k.word, count(*), 0 FROM works
CROSS JOIN LATERAL (
    SELECT DISTINCT btrim(w) AS word FROM unnest(keywords) w WHERE char_length(btrim(w)) BETWEEN 1 AND 100
) k GROUP BY year,k.word
