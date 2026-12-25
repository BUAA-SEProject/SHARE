-- 筛选切片合著概览种子查询（按年份/领域/机构过滤，避免物化全库 55 万 published_scholars）。
WITH excluded_scholars AS MATERIALIZED (
    SELECT id FROM scholars
    WHERE NOT (publication_status = 'published' AND data_scope = 'real')
), papers AS MATERIALIZED (
    SELECT a.id FROM achievements a
    WHERE a.type = 'paper' AND a.publication_status = 'published' AND a.data_scope = 'real'
      AND ($1::smallint IS NULL OR a.statistical_year >= $1)
      AND ($2::smallint IS NULL OR a.statistical_year <= $2)
      AND ($3::uuid[] IS NULL OR EXISTS (
          SELECT 1 FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($3)
      ))
), authors AS NOT MATERIALIZED (
    SELECT scholar_id, achievement_id, affiliation_org_id FROM contributions
    WHERE role_code = 'author' AND status = 'confirmed'
), org_scholars AS MATERIALIZED (
    -- 先从指定机构的署名确定人选，年份和领域也必须在该次署名上成立。
    SELECT DISTINCT c.scholar_id
    FROM authors c JOIN papers p ON p.id = c.achievement_id
    WHERE $4::bigint[] IS NOT NULL
      AND c.affiliation_org_id = ANY($4::bigint[])
      AND c.scholar_id NOT IN (SELECT id FROM excluded_scholars)
), filtered_dedup AS MATERIALIZED (
    SELECT DISTINCT c.achievement_id, c.scholar_id
    FROM authors c
    JOIN papers p ON p.id = c.achievement_id
    WHERE $4::bigint[] IS NULL
      AND c.scholar_id NOT IN (SELECT id FROM excluded_scholars)
    UNION ALL
    -- 机构切片：入选后仅按学者索引拉取其在切片论文中的跨机构署名。
    SELECT DISTINCT c.achievement_id, s.scholar_id
    FROM org_scholars s
    JOIN authors c ON c.scholar_id = s.scholar_id
    JOIN papers p ON p.id = c.achievement_id
    WHERE $4::bigint[] IS NOT NULL
), eligible AS MATERIALIZED (
    SELECT scholar_id, count(*) AS paper_count, count(*) FILTER (WHERE shared) AS activity
    FROM (
        SELECT scholar_id, count(*) OVER (PARTITION BY achievement_id) > 1 AS shared
        FROM filtered_dedup
    ) f
    GROUP BY scholar_id
), seeds AS MATERIALIZED (
    SELECT t.scholar_id, s.public_id, t.activity
    FROM (
        SELECT scholar_id, activity
        FROM eligible
        WHERE activity > 0
        ORDER BY activity DESC
        FETCH FIRST $5 ROWS WITH TIES
    ) t
    JOIN scholars s ON s.id = t.scholar_id
    ORDER BY t.activity DESC, s.public_id LIMIT $5
), seed_teams AS (
    SELECT seed.scholar_id AS seed_id, seed.public_id AS seed, seed.activity,
           own.achievement_id, other.scholar_id AS partner_id
    FROM seeds seed
    JOIN filtered_dedup own ON own.scholar_id = seed.scholar_id
    JOIN filtered_dedup other
      ON other.achievement_id = own.achievement_id AND other.scholar_id <> seed.scholar_id
), weights AS (
    SELECT seed_id, seed, activity, partner_id, count(*) AS weight
    FROM seed_teams
    GROUP BY seed_id, seed, activity, partner_id
), ranked_partners AS MATERIALIZED (
    SELECT seed_id, seed, activity, partner_id,
           rank() OVER (PARTITION BY seed_id ORDER BY weight DESC) AS weight_rank,
           weight
    FROM weights
), candidates AS MATERIALIZED (
    SELECT w.seed_id, w.seed, w.activity,
           (array_agg(s.public_id ORDER BY w.weight DESC, s.public_id))[1:$6] AS ids,
           (array_agg(w.partner_id ORDER BY w.weight DESC, s.public_id))[1:$6] AS partner_ids
    FROM (
        SELECT seed_id, seed, activity, partner_id, weight
        FROM ranked_partners
        WHERE weight_rank <= $6
    ) w
    JOIN scholars s ON s.id = w.partner_id
    GROUP BY w.seed_id, w.seed, w.activity
), chosen_ids AS MATERIALIZED (
    SELECT seed_id AS scholar_id FROM candidates
    UNION
    SELECT unnest(partner_ids) FROM candidates
), chosen_counts AS MATERIALIZED (
    SELECT e.scholar_id, e.paper_count
    FROM chosen_ids c
    JOIN eligible e ON e.scholar_id = c.scholar_id
)
SELECT (SELECT count(*) FROM eligible) AS eligible_scholar_count,
       COALESCE((SELECT jsonb_agg(jsonb_build_array(seed, ids) ORDER BY activity DESC, seed)
                 FROM candidates), '[]') AS candidates,
       COALESCE((SELECT jsonb_object_agg(s.public_id, c.paper_count)
                 FROM chosen_counts c
                 JOIN scholars s ON s.id = c.scholar_id), '{}') AS paper_counts
