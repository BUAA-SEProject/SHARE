-- 无筛选全站合著概览种子查询（与 filtered 分离，彻底消除 sqlx 泛型计划污染）：
-- 沿 ix_contributions_paper_author_confirmed (achievement_id, scholar_id) 保序流式去重 + 窗口计数，
-- 配合非公开/非真实小集部分索引哈希反过滤，零外部排序溢盘。
WITH excluded_scholars AS MATERIALIZED (
    SELECT id FROM scholars
    WHERE NOT (publication_status = 'published' AND data_scope = 'real')
), excluded_papers AS MATERIALIZED (
    SELECT id FROM achievements
    WHERE NOT (type = 'paper' AND publication_status = 'published' AND data_scope = 'real')
), dedup AS (
    SELECT DISTINCT ON (c.achievement_id, c.scholar_id) c.achievement_id, c.scholar_id
    FROM contributions c
    WHERE c.role_code = 'author' AND c.status = 'confirmed'
      AND c.scholar_id NOT IN (SELECT id FROM excluded_scholars)
      AND c.achievement_id NOT IN (SELECT id FROM excluded_papers)
    ORDER BY c.achievement_id, c.scholar_id
), eligible AS MATERIALIZED (
    SELECT scholar_id, count(*) AS paper_count, count(*) FILTER (WHERE shared) AS activity
    FROM (
        SELECT scholar_id, count(*) OVER (PARTITION BY achievement_id) > 1 AS shared
        FROM dedup
    ) u
    GROUP BY scholar_id
), seeds AS MATERIALIZED (
    SELECT t.scholar_id, s.public_id, t.activity
    FROM (
        SELECT scholar_id, activity
        FROM eligible
        WHERE activity > 0
        ORDER BY activity DESC
        FETCH FIRST $1 ROWS WITH TIES
    ) t
    JOIN scholars s ON s.id = t.scholar_id
    ORDER BY t.activity DESC, s.public_id LIMIT $1
), seed_teams AS (
    -- 只展开 12 位种子参与的论文，重复署名不增加合著次数。
    SELECT DISTINCT seed.scholar_id AS seed_id, seed.public_id AS seed, seed.activity,
           own.achievement_id, other.scholar_id AS partner_id
    FROM seeds seed
    JOIN contributions own
      ON own.scholar_id = seed.scholar_id AND own.role_code = 'author' AND own.status = 'confirmed'
    JOIN contributions other
      ON other.achievement_id = own.achievement_id AND other.role_code = 'author'
     AND other.status = 'confirmed' AND other.scholar_id <> seed.scholar_id
    WHERE own.achievement_id NOT IN (SELECT id FROM excluded_papers)
      AND other.scholar_id NOT IN (SELECT id FROM excluded_scholars)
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
           (array_agg(s.public_id ORDER BY w.weight DESC, s.public_id))[1:$2] AS ids,
           (array_agg(w.partner_id ORDER BY w.weight DESC, s.public_id))[1:$2] AS partner_ids
    FROM (
        SELECT seed_id, seed, activity, partner_id, weight
        FROM ranked_partners
        WHERE weight_rank <= $2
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
