-- Wave 3 性能补齐索引：加速分区统计重算（eligible 分区探针）与合作概览/大机构发现的公开学者集合扫描（幂等可重放）

CREATE INDEX IF NOT EXISTS ix_achievements_published_scope_type_year
    ON achievements (data_scope, type, statistical_year)
    WHERE publication_status = 'published';

CREATE INDEX IF NOT EXISTS ix_scholars_published_real_id
    ON scholars (id)
    WHERE publication_status = 'published' AND data_scope = 'real';
