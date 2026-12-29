-- 采集任务详情 publication_progress 覆盖索引：
-- 使 source_records(task_id, achievement_id) 关联 achievements(id) 读取 publication_status
-- 走 Index Only Scan，避免对十万级任务逐行回 500MB+ achievements 堆表。
CREATE INDEX IF NOT EXISTS ix_achievements_id_pub_status
    ON achievements (id) INCLUDE (publication_status);
