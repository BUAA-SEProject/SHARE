WITH RECURSIVE roots AS (
    SELECT id, system, id AS root_id, public_id FROM topics
    WHERE parent_id IS NULL AND active AND system_version = 'topic-v1'
    UNION ALL
    SELECT t.id, r.system, r.root_id, r.public_id FROM roots r JOIN topics t ON t.parent_id = r.id
    WHERE t.active AND t.system = r.system AND t.system_version = 'topic-v1'
)
SELECT DISTINCT ON (a.id) a.id AS paper_id, a.public_id, r.root_id AS topic_id
FROM achievements a
LEFT JOIN achievement_classifications ac ON ac.achievement_id = a.id
LEFT JOIN roots r ON r.id = ac.topic_id
WHERE a.id = ANY($1::bigint[])
ORDER BY a.id, r.public_id
