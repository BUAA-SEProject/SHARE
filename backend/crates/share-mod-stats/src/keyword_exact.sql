WITH candidates AS MATERIALIZED (
    SELECT a.public_id, a.publication_status, a.statistical_year::integer AS year, a.keywords
    FROM achievements a
    WHERE ($1::bigint[] IS NULL OR a.id = ANY($1::bigint[]))
      AND a.data_scope=ANY($2) AND a.type=$3 AND a.statistical_year BETWEEN $4 AND $5
      AND a.statistical_year <= EXTRACT(YEAR FROM CURRENT_DATE)
      AND (a.type <> 'award' OR a.type_details->>'release_status'='official')
      AND (a.type <> 'patent' OR a.type_details->>'granted_on' IS NOT NULL OR EXISTS (
          SELECT 1 FROM patent_publication_versions pv
          WHERE pv.achievement_id=a.id AND pv.is_grant AND pv.published_on IS NOT NULL))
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
