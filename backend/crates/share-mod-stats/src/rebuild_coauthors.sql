-- 同一作者的多条署名先合并，再按论文计算作者数。仅对小论文做自连接。
, authors AS MATERIALIZED (
    SELECT a.id AS achievement_id, s.id AS scholar_id,
           count(*) OVER (PARTITION BY a.id) AS author_count,
           COALESCE(array_agg(DISTINCT c.affiliation_org_id)
               FILTER (WHERE c.affiliation_org_id IS NOT NULL), '{}') AS org_ids
    FROM eligible a JOIN contributions c ON c.achievement_id = a.id
    JOIN scholars s ON s.id = c.scholar_id
    WHERE s.publication_status = 'published'
      AND c.role_code = 'author' AND c.status = 'confirmed'
    GROUP BY a.id, s.id
), paper_topics AS (
    SELECT ac.achievement_id, array_agg(DISTINCT t.public_id) AS ids
    FROM eligible a JOIN achievement_classifications ac ON ac.achievement_id = a.id
    JOIN topics t ON t.id = ac.topic_id
    WHERE t.active
    GROUP BY ac.achievement_id
), large_papers AS (
    INSERT INTO coauthor_large_paper_authors
        (achievement_id, scholar_id, data_scope, stat_year, topic_ids, org_ids)
    SELECT a.id, au.scholar_id, a.data_scope, a.statistical_year, COALESCE(topics.ids, '{}'), au.org_ids
    FROM authors au JOIN eligible a ON a.id = au.achievement_id
    LEFT JOIN paper_topics topics ON topics.achievement_id = a.id
    WHERE au.author_count > 50
), small_authors AS MATERIALIZED (
    SELECT achievement_id, scholar_id, org_ids FROM authors WHERE author_count <= 50
)
INSERT INTO coauthor_edge_evidences
    (scholar_a_id, scholar_b_id, achievement_id, data_scope, stat_year, topic_ids, org_ids_a, org_ids_b)
SELECT left_author.scholar_id, right_author.scholar_id, a.id, a.data_scope, a.statistical_year,
       COALESCE(topics.ids, '{}'), left_author.org_ids, right_author.org_ids
FROM eligible a JOIN small_authors left_author ON left_author.achievement_id = a.id
JOIN small_authors right_author ON right_author.achievement_id = a.id
                         AND left_author.scholar_id < right_author.scholar_id
LEFT JOIN paper_topics topics ON topics.achievement_id = a.id
