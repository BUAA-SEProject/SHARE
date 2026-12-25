WITH papers AS MATERIALIZED (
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
    WHERE c.affiliation_org_id = ANY($4::bigint[])
), members AS (
    SELECT c.achievement_id, c.scholar_id FROM authors c WHERE $4::bigint[] IS NULL
    UNION ALL
    -- 入选后统计学者在所有机构的论文。
    SELECT c.achievement_id, s.scholar_id FROM org_scholars s
    CROSS JOIN LATERAL (
        SELECT DISTINCT achievement_id FROM authors WHERE scholar_id = s.scholar_id
    ) c
    WHERE $4::bigint[] IS NOT NULL
), published_scholars AS MATERIALIZED (
    SELECT id FROM scholars
    WHERE publication_status = 'published' AND data_scope = 'real'
), teams AS MATERIALIZED (
    SELECT m.achievement_id, array_agg(DISTINCT s.id) AS ids
    FROM members m JOIN papers p ON p.id = m.achievement_id
    JOIN published_scholars s ON s.id = m.scholar_id
    GROUP BY m.achievement_id
), eligible AS MATERIALIZED (
    SELECT scholar_id, count(*) AS paper_count, count(*) FILTER (WHERE shared) AS activity
    FROM (SELECT unnest(ids) AS scholar_id, cardinality(ids) > 1 AS shared FROM teams) t
    GROUP BY scholar_id
), seeds AS (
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
    -- 只展开种子参与的论文，重复署名不增加合著次数。
    SELECT seed.scholar_id AS seed_id, seed.public_id AS seed, seed.activity,
           unnest(t.ids) AS partner_id
    FROM seeds seed
    CROSS JOIN LATERAL (
        SELECT DISTINCT achievement_id FROM authors WHERE scholar_id = seed.scholar_id
    ) c
    JOIN teams t ON t.achievement_id = c.achievement_id
), weights AS (
    SELECT seed_id, seed, activity, partner_id, count(*) AS weight
    FROM seed_teams WHERE partner_id <> seed_id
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
