use std::collections::HashSet;
use std::time::{Duration, Instant};

use share_core::AppError;
use share_domain::{
    OutboxConsumer,
    outbox_events::{PRIORITY_VISIBILITY_TIGHTEN, event_type},
};
use sqlx::{PgConnection, PgPool};

/// DI21 and AC33 give a takedown 60 seconds to reach a rebuilt view.
const REBUILD_TARGET: Duration = Duration::from_secs(60);

/// 统计进程在合并普通更新前检查下架投递。
/// 内容/学者隐藏类下架立即唤醒（0s 延迟）；高频 AI 合并事件允许 5 秒内合批，
/// 仍远低于 DI21/AC33 的 60 秒下架重建上限，同时避免高并发合并风暴反复全量重算合著证据。
pub async fn has_urgent_takedown_pending(pool: &PgPool) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "WITH unfinished_stats AS MATERIALIZED (
             SELECT outbox_event_id FROM outbox_consumer_deliveries
             WHERE consumer_name = 'stats_projector' AND consumer_name = $1
               AND status <> 'succeeded' AND status = 'pending'
         )
         SELECT EXISTS (
             SELECT 1 FROM unfinished_stats d
             JOIN outbox_events e ON e.id = d.outbox_event_id
             WHERE e.priority = 1 AND e.priority = $2
               AND (e.event_type = ANY($3::text[])
                    OR e.created_at <= clock_timestamp() - interval '5 seconds')
         )",
    )
    .bind(OutboxConsumer::StatsProjector.as_str())
    .bind(PRIORITY_VISIBILITY_TIGHTEN)
    .bind([event_type::ACHIEVEMENT_HIDDEN, event_type::SCHOLAR_HIDDEN])
    .fetch_one(pool)
    .await
    .map_err(internal)
}

pub(crate) async fn run(pool: &PgPool) -> Result<usize, AppError> {
    let started = Instant::now();
    let backlog = Backlog::load(pool).await.map_err(internal)?;
    // 每次重试都新开事务，重新读取并锁定本轮待处理事件。
    let mut delays = [50, 150].into_iter();
    let result = loop {
        match refresh(pool).await {
            Err(error)
                if matches!(
                    error.as_database_error().and_then(|e| e.code()).as_deref(),
                    Some("40001" | "40P01")
                ) =>
            {
                let Some(delay) = delays.next() else {
                    break Err(internal(error));
                };
                let jitter = u64::from(started.elapsed().subsec_nanos() % 20);
                tokio::time::sleep(Duration::from_millis(delay + jitter)).await;
            }
            result => break result.map_err(internal),
        }
    };
    // Report late recoveries as well as takedowns that are still waiting.
    backlog.alert_if_overdue(started.elapsed());
    result
}

/// The answer for a view whose projection still lags behind a takedown. Readers
/// also raise the alert, because the projector cannot report its own absence.
pub(crate) async fn view_rebuilding(pool: &PgPool) -> AppError {
    match Backlog::load(pool).await {
        Ok(backlog) => backlog.alert_if_overdue(Duration::ZERO),
        Err(error) => return internal(error),
    }
    AppError::Unavailable {
        code: "VIEW_REBUILDING",
        message: "the requested view is being rebuilt".into(),
        retryable: true,
    }
}

fn internal(error: impl std::fmt::Display) -> AppError {
    AppError::Internal(error.to_string())
}

#[derive(sqlx::FromRow)]
struct Backlog {
    takedowns: i64,
    oldest_takedown_seconds: Option<f64>,
}

impl Backlog {
    async fn load(pool: &PgPool) -> Result<Self, sqlx::Error> {
        sqlx::query_as(
            "WITH unfinished_stats AS MATERIALIZED (
                 SELECT outbox_event_id FROM outbox_consumer_deliveries
                 WHERE consumer_name = 'stats_projector' AND consumer_name = $1
                   AND status <> 'succeeded'
             )
             SELECT count(*) FILTER (WHERE e.priority = 1 AND e.priority = $2) AS takedowns,
                    EXTRACT(EPOCH FROM clock_timestamp() - min(e.created_at) FILTER (WHERE e.priority = 1 AND e.priority = $2))::float8
                        AS oldest_takedown_seconds
             FROM unfinished_stats d
             JOIN outbox_events e ON e.id = d.outbox_event_id
             WHERE NOT EXISTS (
                 SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
             )",
        )
        .bind(OutboxConsumer::StatsProjector.as_str())
        .bind(PRIORITY_VISIBILITY_TIGHTEN)
        .fetch_one(pool)
        .await
    }

    fn alert_if_overdue(&self, since_loaded: Duration) {
        let Some(age) = self.oldest_takedown_seconds else {
            return;
        };
        let waited_seconds = age + since_loaded.as_secs_f64();
        if waited_seconds > REBUILD_TARGET.as_secs_f64() {
            tracing::error!(
                alert = "stats_rebuild_overdue",
                waited_seconds,
                takedowns = self.takedowns,
                "a takedown exceeded the 60 second rebuild target"
            );
        }
    }
}

#[derive(sqlx::FromRow)]
struct Event {
    id: i64,
    rebuild_scope: Option<String>,
    object_kind: String,
    object_public_id: uuid::Uuid,
    #[allow(dead_code)]
    object_version: i64,
    event_type: String,
    payload: serde_json::Value,
}

#[derive(Default)]
struct Impact {
    summaries: bool,
    full_summaries: bool,
    summary_achievements: Vec<uuid::Uuid>,
    summary_years: HashSet<i16>,
    summary_types: HashSet<String>,
    full: bool,
    papers: Vec<uuid::Uuid>,
    scholars: Vec<uuid::Uuid>,
    /// 必须全量展开名下全部论文的学者（下架/拆分/撤销/被吸收方/缺省精确影响列表的事件）。
    /// 对于已公开且带显式 affected_achievement_ids 的归属/合并幸存者，跳过其未变动旧论文的 10x 写放大。
    full_expand_scholars: HashSet<uuid::Uuid>,
    /// 仅因 `contribution_link` / `identity_undo` 等非统计维度事件而更新 `achievements.updated_at` 的成果；
    /// 跳过统计重算时同步推进 `stat_summary_meta.cutoff_at`，避免单条归属变更误触发“裸表修改”回退而击穿统计缓存与预聚合。
    watermark_achievements: Vec<uuid::Uuid>,
}

fn skip_coauthor_evidence_writes() -> bool {
    matches!(
        std::env::var("SKIP_COAUTHOR_EDGE_EVIDENCE_WRITES")
            .ok()
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

impl Impact {
    fn add(&mut self, event: &Event) {
        let payload = &event.payload;
        let change_kind = payload["change_kind"].as_str();
        // 门户简介/展示排序编辑、认领批准/解绑不改变论文归属与公开可见性，无需重算合著边或统计。
        if event.object_kind == "scholar"
            && event.event_type == event_type::SCHOLAR_UPSERTED
            && matches!(
                change_kind,
                Some("profile_edit" | "claim_approved" | "binding_released")
            )
        {
            return;
        }
        let has_explicit_works = payload["affected_achievement_ids"].is_array();
        let narrow_survivor = has_explicit_works
            && ((event.event_type == event_type::SCHOLAR_MERGED
                && change_kind == Some("merge_scholar"))
                || (matches!(
                    event.event_type.as_str(),
                    event_type::SCHOLAR_UPSERTED | event_type::ACHIEVEMENT_UPSERTED
                ) && change_kind == Some("contribution_link")));
        let affects_summaries = event.object_kind != "scholar"
            && !matches!(change_kind, Some("contribution_link" | "identity_undo"));
        if !affects_summaries && matches!(change_kind, Some("contribution_link" | "identity_undo"))
        {
            if event.object_kind == "achievement" {
                self.watermark_achievements.push(event.object_public_id);
            }
            if let Some(items) = payload["affected_achievement_ids"].as_array() {
                self.watermark_achievements
                    .extend(items.iter().filter_map(|v| v.as_str()?.parse::<uuid::Uuid>().ok()));
            }
        }
        if affects_summaries {
            self.summaries = true;
            if event.object_kind == "achievement" {
                self.summary_achievements.push(event.object_public_id);
                if let Some(ty) = payload["achievement_type"].as_str() {
                    self.summary_types.insert(ty.to_string());
                }
                if let Some(year) = payload["statistical_year"].as_i64()
                    && let Ok(y) = i16::try_from(year)
                {
                    self.summary_years.insert(y);
                } else if payload.get("statistical_year").is_some_and(|v| v.is_null()) {
                    self.summary_years.insert(0);
                }
                if let Some(year) = payload["before_statistical_year"].as_i64()
                    && let Ok(y) = i16::try_from(year)
                {
                    self.summary_years.insert(y);
                } else if payload
                    .get("before_statistical_year")
                    .is_some_and(|v| v.is_null())
                {
                    self.summary_years.insert(0);
                }
                // ACHIEVEMENT_UPSERTED / ACHIEVEMENT_HIDDEN 统一进入分区重算路径
                // （其中无 before_statistical_year 的历史更新事件由下方逐分区 has_drift 校验兜底，
                // 若存在跨年迁出则自动回退全量重算）；合并/拆分等复杂血缘变更直接走全量重算。
                let safe_partitioned = event.event_type == event_type::ACHIEVEMENT_UPSERTED
                    || event.event_type == event_type::ACHIEVEMENT_HIDDEN;
                if !safe_partitioned {
                    self.full_summaries = true;
                }
            } else {
                // organization / topic 等维度变更影响全年份，走全量统计重算。
                self.full_summaries = true;
            }
        }
        let ids_from = |key: &str| {
            payload[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str()?.parse::<uuid::Uuid>().ok())
        };
        self.papers.extend(ids_from("affected_achievement_ids"));
        for key in [
            "before_scholar_ids",
            "after_scholar_ids",
            "affected_scholar_ids",
        ] {
            for id in ids_from(key) {
                self.scholars.push(id);
                if !narrow_survivor {
                    self.full_expand_scholars.insert(id);
                }
            }
        }
        let ids = match event.object_kind.as_str() {
            "achievement" => {
                if matches!(
                    payload["achievement_type"].as_str(),
                    Some("patent" | "project" | "award")
                ) {
                    return;
                }
                &mut self.papers
            }
            "scholar" => &mut self.scholars,
            "organization" => return,
            _ => {
                self.full = true;
                return;
            }
        };
        ids.push(event.object_public_id);
        if event.object_kind == "scholar" && !narrow_survivor {
            self.full_expand_scholars.insert(event.object_public_id);
        }
        let (primary, key) = match event.event_type.as_str() {
            event_type::ACHIEVEMENT_MERGED | event_type::SCHOLAR_MERGED => {
                ("survivor_id", "absorbed_ids")
            }
            event_type::ACHIEVEMENT_SPLIT | "SCHOLAR_SPLIT" => ("original_id", "replacement_ids"),
            event_type::SCHOLAR_UPSERTED | event_type::SCHOLAR_HIDDEN => {
                for id in ids_from("absorbed_ids") {
                    self.scholars.push(id);
                    self.full_expand_scholars.insert(id);
                }
                if let Some(id) = payload["survivor_id"]
                    .as_str()
                    .and_then(|v| uuid::Uuid::parse_str(v).ok())
                {
                    self.scholars.push(id);
                    if !narrow_survivor {
                        self.full_expand_scholars.insert(id);
                    }
                }
                return;
            }
            event_type::ACHIEVEMENT_HIDDEN | event_type::ACHIEVEMENT_UPSERTED => return,
            _ => {
                self.full = true;
                return;
            }
        };
        if let Some(id) = payload[primary]
            .as_str()
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
        {
            ids.push(id);
            if event.object_kind == "scholar" && !narrow_survivor {
                self.full_expand_scholars.insert(id);
            }
        }
        if let Ok(related) = serde_json::from_value::<Vec<uuid::Uuid>>(payload[key].clone()) {
            if event.object_kind == "scholar" {
                self.full_expand_scholars.extend(related.iter().copied());
            }
            ids.extend(related);
        } else {
            self.full = true;
        }
    }
}

// Commit refreshed projections and shared delivery acknowledgements together.
// 使用 READ COMMITTED + 单工人咨询锁 + 显式 delivery_ids 回执：
// 1. 本轮领取的所有事件均已在 projector_pending.sql 前提交，后续单语句 CTE 快照必然可见；
// 2. 并发新写入产生的新 outbox 行不在本轮 delivery_ids 中，将于下一轮处理；
// 3. 避免 REPEATABLE READ 下 coauthor_edge_evidences 外键 FOR KEY SHARE 遭遇并发学者/成果更新时触发 40001 活锁回滚。
/// 供离线回填使用。等待当前投影事务结束，沿用相同的版本和原子替换流程。
pub async fn rebuild_statistics(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(30707, 1)")
        .execute(&mut *tx)
        .await?;
    let version: i64 = sqlx::query_scalar(
        "SELECT COALESCE(max(data_version), 0) + 1 FROM stat_summary_meta WHERE summary_key = 'stats:mixed'",
    ).fetch_one(&mut *tx).await?;
    let impact = Impact {
        summaries: true,
        full_summaries: true,
        ..Impact::default()
    };
    rebuild(&mut tx, vec!["real", "simulated"], version, impact).await?;
    tx.commit().await
}

/// 离线回填只标记一次混合汇总，下一轮投影同时重建两个数据范围。
pub async fn request_statistics_rebuild(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(30707, 1)")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE stat_summary_meta SET status='rebuilding' WHERE summary_key='stats:mixed'")
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

// 只有未知机构桶、未知年份或没有根学科的库可以合法地没有维度汇总。
const MISSING_DIMENSIONS: &str = "NOT EXISTS (SELECT 1 FROM stat_keyword_dimension_totals)
    AND EXISTS (SELECT 1 FROM stat_yearly_totals)
    AND (EXISTS (SELECT 1 FROM stat_org_yearly WHERE organization_id <> 0 AND stat_year > 0)
      OR EXISTS (SELECT 1 FROM stat_topic_yearly y JOIN topics t ON t.id=y.topic_id
                 WHERE y.stat_year > 0 AND t.system='topic' AND t.parent_id IS NULL AND t.active))";

async fn refresh(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let worker: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(30707, 1)")
        .fetch_one(&mut *tx)
        .await?;
    if !worker {
        return Ok(0);
    }

    let current_version: Option<i64> = sqlx::query_scalar(
        "SELECT data_version FROM stat_summary_meta WHERE summary_key = 'stats:mixed'",
    )
    .fetch_optional(&mut *tx)
    .await?;

    let consumer = OutboxConsumer::StatsProjector;
    // A delivery with a legacy receipt only needs its shared status updated.
    let pending: Vec<Event> = sqlx::query_as(include_str!("projector_pending.sql"))
        .bind(consumer.as_str())
        .bind(PRIORITY_VISIBILITY_TIGHTEN)
        .bind(event_type::SCHOLAR_UPSERTED)
        .fetch_all(&mut *tx)
        .await?;
    let dirty = |scope: &str| {
        pending
            .iter()
            .any(|e| e.rebuild_scope.as_deref() == Some(scope))
    };
    let mut impact = Impact::default();
    for event in pending.iter().filter(|e| e.rebuild_scope.is_some()) {
        impact.add(event);
    }
    let bootstrap = current_version.is_none() && pending.is_empty();
    // 在确定本轮数据范围之前检查，避免普通事件只补建一个范围。
    let backfill_yearly_totals = if current_version.is_some() {
        sqlx::query_scalar::<_, bool>(&format!(
            "SELECT (NOT EXISTS (SELECT 1 FROM stat_yearly_totals)
                AND EXISTS (SELECT 1 FROM stat_org_yearly))
                OR EXISTS (SELECT 1 FROM stat_summary_meta
                           WHERE summary_key='stats:mixed' AND status='rebuilding')
                OR ({MISSING_DIMENSIONS})"
        ))
        .fetch_one(&mut *tx)
        .await?
    } else {
        false
    };
    if bootstrap || backfill_yearly_totals {
        impact.summaries = true;
        impact.full_summaries = true;
        if bootstrap {
            impact.full = true;
        }
    }
    let both = bootstrap
        || backfill_yearly_totals
        || dirty("mixed")
        || (current_version.is_none() && impact.summaries);
    let scopes: Vec<_> = ["real", "simulated"]
        .into_iter()
        .filter(|scope| both || dirty(scope))
        .collect();
    if !skip_coauthor_evidence_writes()
        && impact.summaries
        && !impact.full
        && (!impact.papers.is_empty() || !impact.scholars.is_empty())
    {
        impact.full = sqlx::query_scalar(
            "SELECT NOT EXISTS(SELECT FROM coauthor_edge_evidences WHERE data_scope=ANY($1))
                AND NOT EXISTS(SELECT FROM coauthor_large_paper_authors WHERE data_scope=ANY($1))",
        )
        .bind(&scopes)
        .fetch_one(&mut *tx)
        .await?;
    }
    if impact.full {
        // 在独立连接上非阻塞刷新统计信息，既让随后全量重建拿到准确执行计划，又不因 VACUUM 锁超时中断事务。
        if let Err(error) = sqlx::query(
            "ANALYZE achievements, contributions, scholars, organizations, topics,
            achievement_organizations, achievement_classifications",
        )
        .execute(pool)
        .await
        {
            tracing::warn!(error = %error, "planner statistics refresh skipped");
        }
    }
    let mut watermark_achievements = std::mem::take(&mut impact.watermark_achievements);
    let summaries_rebuilt = impact.summaries;
    if impact.summaries || impact.full || !impact.papers.is_empty() || !impact.scholars.is_empty() {
        let version = current_version.unwrap_or(0).saturating_add(1);
        rebuild(&mut tx, scopes, version, impact).await?;
    }
    if !summaries_rebuilt && !watermark_achievements.is_empty() {
        advance_skipped_summary_watermarks(&mut tx, &mut watermark_achievements).await?;
    }

    let delivery_ids: Vec<_> = pending.into_iter().map(|e| e.id).collect();
    if !delivery_ids.is_empty() {
        // The frozen share-storage crate has no acknowledgement helper, so this
        // module updates its own delivery rows, as its proposal allows.
        let acknowledged = sqlx::query(
            "UPDATE outbox_consumer_deliveries
             SET status = 'succeeded', processed_at = clock_timestamp(),
                 last_error_code = NULL, last_error_message = NULL
             WHERE consumer_name = $1 AND status = 'pending' AND id = ANY($2)",
        )
        .bind(consumer.as_str())
        .bind(&delivery_ids)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if acknowledged != delivery_ids.len() as u64 {
            return Err(sqlx::Error::Protocol(
                "outbox acknowledgement count mismatch".into(),
            ));
        }
    }
    tx.commit().await?;
    Ok(delivery_ids.len())
}

async fn rebuild(
    tx: &mut PgConnection,
    mut scopes: Vec<&str>,
    version: i64,
    mut impact: Impact,
) -> Result<(), sqlx::Error> {
    if impact.summaries {
        let mut use_full = impact.full_summaries || impact.summary_achievements.is_empty();
        let mut dirty_types: Vec<String> = Vec::new();
        let mut dirty_years: Vec<i16> = Vec::new();
        if !use_full {
            impact.summary_achievements.sort_unstable();
            impact.summary_achievements.dedup();
            let resolved: Vec<(String, i16)> = sqlx::query_as(
                "SELECT type::text, COALESCE(statistical_year, 0)::smallint
                 FROM achievements
                 WHERE public_id = ANY($1::uuid[])",
            )
            .bind(&impact.summary_achievements)
            .fetch_all(&mut *tx)
            .await?;
            for (ty, y) in resolved {
                impact.summary_types.insert(ty);
                impact.summary_years.insert(y);
            }
            if impact.summary_types.is_empty() || impact.summary_years.is_empty() {
                use_full = true;
            } else {
                dirty_types = impact.summary_types.into_iter().collect();
                dirty_years = impact.summary_years.into_iter().collect();
                // 漂移自愈保护：若存在未归并机构或任意非脏 (data_scope, achievement_type, stat_year) 分区的
                // 总数/关键词覆盖数与权威表不一致（例如跨年迁移未带 before_statistical_year 或手工 SQL 修复），
                // 自动回退全量重算；否则仅重算脏分区，避免百万级热词表反复全删全插。
                let has_drift: bool = sqlx::query_scalar(&format!(
                    "WITH actual AS (
                         SELECT a.data_scope, a.type AS achievement_type,
                                COALESCE(a.statistical_year, 0)::smallint AS stat_year,
                                count(*)::bigint AS year_total,
                                count(*) FILTER (WHERE CASE
                                    WHEN cardinality(a.keywords) = 0 THEN false
                                    WHEN char_length(btrim(a.keywords[1])) BETWEEN 1 AND 100 THEN true
                                    ELSE EXISTS (
                                        SELECT 1 FROM unnest(a.keywords) words(word)
                                        WHERE char_length(btrim(word)) BETWEEN 1 AND 100
                                    )
                                END)::bigint AS covered_count
                         FROM achievements a
                         WHERE a.publication_status = 'published'
                           AND a.data_scope = ANY($1)
                           AND (a.statistical_year IS NULL OR a.statistical_year <= EXTRACT(YEAR FROM CURRENT_DATE))
                           AND (a.type <> 'award' OR a.type_details->>'release_status' = 'official')
                           AND (a.type <> 'patent' OR a.type_details->>'granted_on' IS NOT NULL OR EXISTS (
                               SELECT 1 FROM patent_publication_versions pv
                               WHERE pv.achievement_id = a.id AND pv.is_grant AND pv.published_on IS NOT NULL
                           ))
                           AND NOT (a.type = ANY($2) AND (a.statistical_year = ANY($3) OR (0 = ANY($3) AND a.statistical_year IS NULL)))
                         GROUP BY a.data_scope, a.type, COALESCE(a.statistical_year, 0)
                     ), projected AS (
                         SELECT yt.data_scope, yt.achievement_type, yt.stat_year, yt.year_total, yt.covered_count
                         FROM stat_yearly_totals yt
                         WHERE yt.data_scope = ANY($1)
                           AND NOT (yt.achievement_type = ANY($2) AND yt.stat_year = ANY($3))
                     )
                     SELECT ({MISSING_DIMENSIONS}) OR EXISTS (
                         SELECT 1 FROM stat_org_yearly y
                         JOIN organizations o ON o.id = y.organization_id
                         WHERE o.status = 'merged' AND y.data_scope = ANY($1)
                     ) OR EXISTS (
                         SELECT 1
                         FROM actual a
                         FULL OUTER JOIN projected p
                           USING (data_scope, achievement_type, stat_year)
                         WHERE COALESCE(a.year_total, 0) <> COALESCE(p.year_total, 0)
                            OR COALESCE(a.covered_count, 0) <> COALESCE(p.covered_count, 0)
                     )"
                ))
                .bind(&scopes)
                .bind(&dirty_types)
                .bind(&dirty_years)
                .fetch_one(&mut *tx)
                .await?;
                if has_drift {
                    use_full = true;
                }
            }
        }
        // 为统计重建分配足够聚合内存并关闭 Memoize，防止 unnest(keywords) 触发 200MB 零命中缓存与 323MB 溢盘。
        sqlx::query("SET LOCAL work_mem = '64MB'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SET LOCAL enable_memoize = off")
            .execute(&mut *tx)
            .await?;
        if use_full {
            for delete in [
                "DELETE FROM stat_yearly_totals WHERE data_scope = ANY($1)",
                "DELETE FROM stat_org_yearly WHERE data_scope = ANY($1)",
                "DELETE FROM stat_topic_yearly WHERE data_scope = ANY($1)",
                "DELETE FROM stat_keyword_yearly WHERE data_scope = ANY($1)",
                "DELETE FROM stat_keyword_org_yearly WHERE data_scope = ANY($1)",
                "DELETE FROM stat_keyword_topic_yearly WHERE data_scope = ANY($1)",
                "DELETE FROM stat_keyword_dimension_totals WHERE data_scope = ANY($1)",
            ] {
                sqlx::query(delete).bind(&scopes).execute(&mut *tx).await?;
            }
            sqlx::query(include_str!("rebuild_stats_only.sql"))
                .bind(&scopes)
                .bind(version)
                .execute(&mut *tx)
                .await?;
        } else {
            for delete in [
                "DELETE FROM stat_yearly_totals WHERE data_scope = ANY($1) AND achievement_type = ANY($2) AND stat_year = ANY($3)",
                "DELETE FROM stat_org_yearly WHERE data_scope = ANY($1) AND achievement_type = ANY($2) AND stat_year = ANY($3)",
                "DELETE FROM stat_topic_yearly WHERE data_scope = ANY($1) AND achievement_type = ANY($2) AND stat_year = ANY($3)",
                "DELETE FROM stat_keyword_yearly WHERE data_scope = ANY($1) AND achievement_type = ANY($2) AND stat_year = ANY($3)",
                "DELETE FROM stat_keyword_org_yearly WHERE data_scope = ANY($1) AND achievement_type = ANY($2) AND stat_year = ANY($3)",
                "DELETE FROM stat_keyword_topic_yearly WHERE data_scope = ANY($1) AND achievement_type = ANY($2) AND stat_year = ANY($3)",
                "DELETE FROM stat_keyword_dimension_totals WHERE data_scope = ANY($1) AND achievement_type = ANY($2) AND stat_year = ANY($3)",
            ] {
                sqlx::query(delete)
                    .bind(&scopes)
                    .bind(&dirty_types)
                    .bind(&dirty_years)
                    .execute(&mut *tx)
                    .await?;
            }
            sqlx::query(include_str!("rebuild_stats_partitioned.sql"))
                .bind(&scopes)
                .bind(version)
                .bind(&dirty_types)
                .bind(&dirty_years)
                .execute(&mut *tx)
                .await?;
        }
    }
    if !skip_coauthor_evidence_writes() {
        if impact.full {
            for delete in [
                "DELETE FROM coauthor_edge_evidences WHERE data_scope = ANY($1)",
                "DELETE FROM coauthor_large_paper_authors WHERE data_scope = ANY($1)",
            ] {
                sqlx::query(delete).bind(&scopes).execute(&mut *tx).await?;
            }
            sqlx::query(concat!(
                include_str!("rebuild_projection.sql"),
                include_str!("rebuild_coauthors.sql")
            ))
            .bind(&scopes)
            .execute(&mut *tx)
            .await?;
        } else {
            if !impact.scholars.is_empty() {
                impact.scholars.sort_unstable();
                impact.scholars.dedup();
                let mut full_ids: Vec<uuid::Uuid> =
                    impact.full_expand_scholars.iter().copied().collect();
                full_ids.sort_unstable();
                let partial_ids: Vec<uuid::Uuid> = impact
                    .scholars
                    .iter()
                    .copied()
                    .filter(|id| !impact.full_expand_scholars.contains(id))
                    .collect();
                // 仅对下架/被吸收/拆分等需要全量展开的学者，或刚由 candidate 转 published 尚无合著投影行的学者
                // 展开其全部论文；已公开的幸存者/归属目标只重算 affected_achievement_ids，消除 10x 无效写放大。
                let papers: Vec<uuid::Uuid> = sqlx::query_scalar(
                    "WITH full_people AS (
                        SELECT id FROM scholars WHERE public_id=ANY($1::uuid[])
                     ), partial_people AS (
                        SELECT s.id FROM scholars s
                        WHERE s.public_id=ANY($3::uuid[])
                          AND s.publication_status='published'
                          AND NOT EXISTS (
                              SELECT 1 FROM coauthor_edge_evidences e
                              WHERE e.data_scope=ANY($2) AND e.scholar_a_id=s.id
                          )
                          AND NOT EXISTS (
                              SELECT 1 FROM coauthor_edge_evidences e
                              WHERE e.data_scope=ANY($2) AND e.scholar_b_id=s.id
                          )
                          AND NOT EXISTS (
                              SELECT 1 FROM coauthor_large_paper_authors l
                              WHERE l.data_scope=ANY($2) AND l.scholar_id=s.id
                          )
                     ), people AS MATERIALIZED (
                        SELECT id FROM full_people
                        UNION
                        SELECT id FROM partial_people
                     ), affected AS (
                        SELECT achievement_id FROM contributions WHERE scholar_id IN (SELECT id FROM people)
                        UNION SELECT achievement_id FROM coauthor_edge_evidences WHERE data_scope=ANY($2) AND scholar_a_id IN (SELECT id FROM people)
                        UNION SELECT achievement_id FROM coauthor_edge_evidences WHERE data_scope=ANY($2) AND scholar_b_id IN (SELECT id FROM people)
                        UNION SELECT achievement_id FROM coauthor_large_paper_authors WHERE data_scope=ANY($2) AND scholar_id IN (SELECT id FROM people)
                     )
                     SELECT a.public_id FROM achievements a JOIN affected ON affected.achievement_id=a.id
                     WHERE a.type='paper' AND a.data_scope=ANY($2)")
                    .bind(&full_ids)
                    .bind(&scopes)
                    .bind(&partial_ids)
                    .fetch_all(&mut *tx)
                    .await?;
                impact.papers.extend(papers);
            }
            impact.papers.sort_unstable();
            impact.papers.dedup();
            for ids in impact.papers.chunks(500) {
                sqlx::query("DELETE FROM coauthor_edge_evidences
                    WHERE achievement_id IN (SELECT id FROM achievements WHERE public_id=ANY($1) AND data_scope=ANY($2))")
                    .bind(ids).bind(&scopes).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM coauthor_large_paper_authors
                    WHERE achievement_id IN (SELECT id FROM achievements WHERE public_id=ANY($1) AND data_scope=ANY($2))")
                    .bind(ids).bind(&scopes).execute(&mut *tx).await?;
                sqlx::query(concat!(
                    include_str!("rebuild_coauthor_subset.sql"),
                    include_str!("rebuild_coauthors.sql")
                ))
                .bind(&scopes)
                .bind(ids)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    scopes.push("mixed");
    if !impact.summaries {
        sqlx::query("UPDATE stat_summary_meta SET graph_version = graph_version + 1
                     WHERE summary_key IN (SELECT 'stats:' || scope FROM unnest($1::text[]) AS refreshed(scope))")
            .bind(&scopes).execute(&mut *tx).await?;
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO stat_summary_meta (summary_key, data_scope, data_version, status, cutoff_at, generated_at)
         SELECT 'stats:' || scope, scope, $2, 'ready', CURRENT_TIMESTAMP, clock_timestamp()
         FROM unnest($1::text[]) refreshed(scope)
         ON CONFLICT (summary_key) DO UPDATE
         SET data_version = EXCLUDED.data_version, status = 'ready',
             graph_version = stat_summary_meta.graph_version + 1,
             cutoff_at = EXCLUDED.cutoff_at, generated_at = EXCLUDED.generated_at",
    ).bind(&scopes).bind(version).execute(&mut *tx).await?;
    Ok(())
}

/// 推进已跳过统计重算（`contribution_link` / `identity_undo`）成果对应的 `stat_summary_meta.cutoff_at` 水位。
/// 仅在不存在其他绕过 outbox 的裸 SQL 改表记录（`updated_at > 旧 cutoff_at`）时推进，
/// 既防止合法归属更新击穿整个成果类型的统计缓存与预聚合，又完整保留裸表修改实时回退保护。
async fn advance_skipped_summary_watermarks(
    tx: &mut PgConnection,
    achievement_ids: &mut Vec<uuid::Uuid>,
) -> Result<(), sqlx::Error> {
    achievement_ids.sort_unstable();
    achievement_ids.dedup();
    if achievement_ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "WITH skipped AS (
             SELECT a.data_scope, max(a.updated_at) AS max_updated_at
             FROM achievements a
             WHERE a.public_id = ANY($1::uuid[])
               AND a.publication_status = 'published'
             GROUP BY a.data_scope
         ), targets AS (
             SELECT data_scope AS scope, max_updated_at FROM skipped
             UNION ALL
             SELECT 'mixed' AS scope, max(max_updated_at) FROM skipped
         )
         UPDATE stat_summary_meta m
         SET cutoff_at = GREATEST(m.cutoff_at, t.max_updated_at)
         FROM targets t
         WHERE m.summary_key = 'stats:' || t.scope
           AND m.status = 'ready'
           AND t.max_updated_at IS NOT NULL
           AND t.max_updated_at > m.cutoff_at
           AND NOT EXISTS (
               SELECT 1
               FROM unnest(ARRAY['paper','patent','project','award']) AS k(ty)
               CROSS JOIN unnest(
                   CASE WHEN t.scope = 'mixed' THEN ARRAY['real','simulated'] ELSE ARRAY[t.scope] END
               ) AS s(scope)
               WHERE EXISTS (
                   SELECT 1
                   FROM achievements other
                   WHERE other.type = k.ty
                     AND other.data_scope = s.scope
                     AND other.publication_status = 'published'
                     AND other.updated_at > m.cutoff_at
                     AND NOT (other.public_id = ANY($1::uuid[]))
                   ORDER BY other.updated_at DESC
                   LIMIT 1
               )
           )",
    )
    .bind(&*achievement_ids)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use uuid::Uuid;

    fn event(kind: &str, name: &str, payload: serde_json::Value) -> Event {
        Event {
            id: 1,
            rebuild_scope: Some("real".into()),
            object_kind: kind.into(),
            object_public_id: Uuid::new_v4(),
            object_version: 1,
            event_type: name.into(),
            payload,
        }
    }

    #[test]
    fn identity_events_preserve_annual_summaries_and_all_targets() {
        let [paper, before, after, affected] = std::array::from_fn(|_| Uuid::new_v4());
        for change in ["identity_undo", "contribution_link"] {
            let mut impact = Impact::default();
            impact.add(&event(
                "scholar",
                event_type::SCHOLAR_UPSERTED,
                json!({"change_kind":change,"before_scholar_ids":[before],
                    "after_scholar_ids":[after],"affected_scholar_ids":[affected],
                    "affected_achievement_ids":[paper]}),
            ));
            assert!(!impact.summaries && !impact.full);
            assert_eq!(impact.papers, [paper]);
            for id in [before, after, affected] {
                assert!(impact.scholars.contains(&id));
            }
        }
    }

    #[test]
    fn contribution_links_only_refresh_affected_papers() {
        let mut changes = Impact::default();
        for kind in ["patent", "award", "project"] {
            let ev = event(
                "achievement",
                event_type::ACHIEVEMENT_UPSERTED,
                json!({"achievement_type":kind,"change_kind":"contribution_link"}),
            );
            let expected_id = ev.object_public_id;
            changes.add(&ev);
            assert!(changes.watermark_achievements.contains(&expected_id));
        }
        assert!(!changes.summaries && !changes.full && changes.papers.is_empty());
        let paper = event(
            "achievement",
            event_type::ACHIEVEMENT_UPSERTED,
            json!({"achievement_type":"paper","change_kind":"contribution_link"}),
        );
        changes.add(&paper);
        assert!(!changes.summaries && !changes.full);
        assert_eq!(changes.papers, [paper.object_public_id]);
        assert!(changes.watermark_achievements.contains(&paper.object_public_id));
        changes.add(&event(
            "achievement",
            event_type::ACHIEVEMENT_UPSERTED,
            json!({"achievement_type":"patent"}),
        ));
        assert!(changes.summaries && !changes.full);
        assert_eq!(changes.papers, [paper.object_public_id]);
    }

    #[test]
    fn achievement_upsert_stays_partitioned_while_lineage_and_dimension_events_stay_full() {
        let mut upsert_v2 = event(
            "achievement",
            event_type::ACHIEVEMENT_UPSERTED,
            json!({"achievement_type":"paper","statistical_year":2026}),
        );
        upsert_v2.object_version = 2;
        let mut impact = Impact::default();
        impact.add(&upsert_v2);
        assert!(impact.summaries && !impact.full_summaries);
        assert!(impact.summary_types.contains("paper"));
        assert!(impact.summary_years.contains(&2026));

        let mut cross_year = event(
            "achievement",
            event_type::ACHIEVEMENT_UPSERTED,
            json!({"achievement_type":"paper","statistical_year":2026,"before_statistical_year":2025}),
        );
        cross_year.object_version = 3;
        let mut impact = Impact::default();
        impact.add(&cross_year);
        assert!(impact.summaries && !impact.full_summaries);
        assert!(impact.summary_years.contains(&2025) && impact.summary_years.contains(&2026));

        for (kind, name, payload) in [
            (
                "achievement",
                event_type::ACHIEVEMENT_MERGED,
                json!({"survivor_id":Uuid::new_v4(),"absorbed_ids":[Uuid::new_v4()]}),
            ),
            (
                "achievement",
                event_type::ACHIEVEMENT_SPLIT,
                json!({"original_id":Uuid::new_v4(),"replacement_ids":[Uuid::new_v4()]}),
            ),
            ("organization", "ORGANIZATION_MERGED", json!({})),
        ] {
            let mut impact = Impact::default();
            impact.add(&event(kind, name, payload));
            assert!(impact.summaries && impact.full_summaries, "{kind}/{name}");
        }
    }

    #[test]
    fn large_merges_and_splits_retain_all_participants() {
        let ids: Vec<_> = (0..2100).map(|_| Uuid::new_v4()).collect();
        for (name, key) in [
            (event_type::SCHOLAR_MERGED, "absorbed_ids"),
            ("SCHOLAR_SPLIT", "replacement_ids"),
        ] {
            let mut changes = Impact::default();
            let change = event("scholar", name, json!({(key):ids}));
            changes.add(&change);
            assert!(!changes.summaries && !changes.full);
            assert_eq!(changes.scholars[0], change.object_public_id);
            assert_eq!(changes.scholars[1..], ids);
        }
    }
}
