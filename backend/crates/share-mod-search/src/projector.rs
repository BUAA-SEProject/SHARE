//! `search_projector` Outbox 消费（3.4 / 4.7）。
//!
//! 说明：`share-storage` 当前仅提供投递行 INSERT（`publish_outbox_in_tx`），尚
//! 无 poll/complete 辅助函数；在不修改 `share-storage` 的白名单约束下，本模块
//! 对 `outbox_consumer_deliveries` 使用只读/状态更新 SQL，审计经 `record_audit_in_tx`。

use serde_json::{Value, json};
use share_core::{AppError, AppState};
use share_domain::{
    AuditResult, OutboxConsumer,
    outbox_events::{event_type, object_kind},
};
use share_storage::AuditLogInput;
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::error::search_backend_unavailable;
use crate::opensearch_index::OpenSearchIndex;
use crate::policy::SEARCH_PROJECTOR_CONSUMER;

const BATCH_LIMIT: i64 = 512;

pub async fn run_projector_tick(state: &AppState) -> Result<usize, AppError> {
    let urgent_types = &[
        event_type::ACHIEVEMENT_HIDDEN,
        event_type::ACHIEVEMENT_MERGED,
        event_type::ACHIEVEMENT_SPLIT,
        event_type::SCHOLAR_HIDDEN,
        event_type::SCHOLAR_MERGED,
    ][..];

    // 投递表没有 updated_at。processing 期间 available_at 记录本次领取时间。
    // 两阶段领取：优先扫描高优/隐藏类或超时重试行（正常批处理时命中为 0，微秒级返回），
    // 常规积压直接走 ix_outbox_consumer_poll 索引顺序领取，避免对数十万积压行做全表排序。
    let mut claimed = sqlx::query(
        r#"
        WITH urgent_events AS (
            SELECT id, priority FROM outbox_events WHERE priority < 10
        ), next AS (
            SELECT d.id, d.available_at, e.priority, e.event_type = ANY($3) AS urgent
            FROM outbox_consumer_deliveries d
            JOIN urgent_events ue ON ue.id = d.outbox_event_id
            JOIN outbox_events e ON e.id = d.outbox_event_id
            WHERE d.consumer_name = $1 AND d.status = 'pending' AND d.available_at <= now()
            UNION ALL
            SELECT d.id, d.available_at, e.priority, e.event_type = ANY($3) AS urgent
            FROM outbox_consumer_deliveries d
            JOIN outbox_events e ON e.id = d.outbox_event_id
            WHERE d.consumer_name = $1 AND d.status = 'processing' AND d.available_at < now() - interval '5 minutes'
        ), ordered AS (
            SELECT id, available_at, priority, urgent FROM next
            ORDER BY urgent DESC, priority, available_at, id
            LIMIT $2
        ), locked AS (
            SELECT d.id, o.urgent, o.priority, o.available_at
            FROM ordered o JOIN outbox_consumer_deliveries d ON d.id = o.id
            FOR UPDATE OF d SKIP LOCKED
        ), claimed AS (
            UPDATE outbox_consumer_deliveries d
            SET status = 'processing', attempts = d.attempts + 1, available_at = now()
            FROM locked WHERE d.id = locked.id
            RETURNING d.id, d.outbox_event_id, d.attempts, locked.urgent, locked.priority, locked.available_at
        )
        SELECT c.*, e.object_kind, e.object_public_id, e.object_version, e.event_type, e.payload,
               e.event_type = $4 AND EXISTS (
                   SELECT 1 FROM audit_logs l WHERE l.target_kind = 'scholar'
                   AND l.target_public_id = e.object_public_id AND l.operation_id = 'set_publication'
                   AND l.after_version = e.object_version
               ) AS republished
        FROM claimed c JOIN outbox_events e ON e.id = c.outbox_event_id
        ORDER BY c.urgent DESC, c.priority, c.available_at, c.id
        "#,
    )
    .bind(SEARCH_PROJECTOR_CONSUMER)
    .bind(BATCH_LIMIT)
    .bind(urgent_types)
    .bind(event_type::SCHOLAR_UPSERTED)
    .fetch_all(&state.pool)
    .await
    .map_err(db_error)?;

    if (claimed.len() as i64) < BATCH_LIMIT {
        let remaining = BATCH_LIMIT - claimed.len() as i64;
        let normal = sqlx::query(
            r#"
            WITH next AS (
                SELECT d.id, d.available_at
                FROM outbox_consumer_deliveries d
                WHERE d.consumer_name = $1 AND d.status = 'pending' AND d.available_at <= now()
                ORDER BY d.available_at, d.id
                LIMIT $2 FOR UPDATE OF d SKIP LOCKED
            ), claimed AS (
                UPDATE outbox_consumer_deliveries d
                SET status = 'processing', attempts = d.attempts + 1, available_at = now()
                FROM next WHERE d.id = next.id
                RETURNING d.id, d.outbox_event_id, d.attempts, next.available_at
            )
            SELECT c.id, c.outbox_event_id, c.attempts,
                   e.event_type = ANY($3) AS urgent, e.priority, c.available_at,
                   e.object_kind, e.object_public_id, e.object_version, e.event_type, e.payload,
                   e.event_type = $4 AND EXISTS (
                       SELECT 1 FROM audit_logs l WHERE l.target_kind = 'scholar'
                       AND l.target_public_id = e.object_public_id AND l.operation_id = 'set_publication'
                       AND l.after_version = e.object_version
                   ) AS republished
            FROM claimed c JOIN outbox_events e ON e.id = c.outbox_event_id
            ORDER BY urgent DESC, e.priority, c.available_at, c.id
            "#,
        )
        .bind(SEARCH_PROJECTOR_CONSUMER)
        .bind(remaining)
        .bind(urgent_types)
        .bind(event_type::SCHOLAR_UPSERTED)
        .fetch_all(&state.pool)
        .await
        .map_err(db_error)?;
        claimed.extend(normal);
    }

    if claimed.is_empty() {
        return Ok(0);
    }

    let index = std::sync::Arc::new(OpenSearchIndex::from_config(&state.config));
    let mut targets = Targets::default();
    for event in &claimed {
        targets.add(
            event.get("id"),
            event.get("object_kind"),
            event.get("object_public_id"),
            event.get("event_type"),
            event.get("payload"),
            event.get("republished"),
        );
    }
    let mut failed = HashSet::new();
    let result = targets.project(&state.pool, &index, &mut failed).await;
    let error = match result {
        Ok(()) => "部分索引文档写入失败".to_owned(),
        Err(err) => {
            failed.extend(claimed.iter().map(|r| r.get::<i64, _>("id")));
            err.to_string().chars().take(500).collect()
        }
    };
    let ids: Vec<i64> = claimed.iter().map(|r| r.get("id")).collect();
    let attempts: Vec<i32> = claimed.iter().map(|r| r.get("attempts")).collect();
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let succeeded: Vec<i64> = sqlx::query_scalar(
        r#"UPDATE outbox_consumer_deliveries d
           SET status = CASE WHEN NOT x.failed THEN 'succeeded' WHEN d.attempts >= 8 THEN 'dead' ELSE 'pending' END,
               processed_at = CASE WHEN NOT x.failed THEN now() END,
               available_at = CASE WHEN x.failed THEN now() + interval '30 seconds' ELSE d.available_at END,
               last_error_code = CASE WHEN x.failed THEN 'PROJECTOR_FAILED' END,
               last_error_message = CASE WHEN x.failed THEN $4::text END
           FROM unnest($1::bigint[], $2::integer[], $3::boolean[]) x(id, attempts, failed)
           WHERE d.id = x.id AND d.attempts = x.attempts AND d.status = 'processing' AND d.consumer_name = $5
           RETURNING CASE WHEN NOT x.failed THEN d.id ELSE 0 END"#,
    )
    .bind(&ids).bind(attempts).bind(ids.iter().map(|id| failed.contains(id)).collect::<Vec<_>>())
    .bind(error).bind(SEARCH_PROJECTOR_CONSUMER)
    .fetch_all(&mut *tx).await.map_err(db_error)?;
    let succeeded: HashSet<_> = succeeded.into_iter().filter(|id| *id != 0).collect();
    let audit_rows: Vec<_> = claimed
        .iter()
        .filter(|r| succeeded.contains(&r.get::<i64, _>("id")))
        .collect();
    if !audit_rows.is_empty() {
        // 按批写入 1 条汇总审计（DI26/AC31），彻底消除逐条 search_projector_tick 对 audit_logs 的 88% 写放大。
        let mut event_counts: HashMap<String, usize> = HashMap::new();
        for row in &audit_rows {
            let ev: String = row.get("event_type");
            *event_counts.entry(ev).or_default() += 1;
        }
        let batch_req_id = format!("search-projector-{}", Uuid::new_v4());
        let details = json!({
            "consumer": OutboxConsumer::SearchProjector.as_str(),
            "consumer_name": SEARCH_PROJECTOR_CONSUMER,
            "delivery_count": audit_rows.len(),
            "event_counts": event_counts,
        });
        share_storage::record_audit_in_tx(
            &mut tx,
            AuditLogInput {
                actor_kind: "system",
                actor_account_db_id: None,
                operator_id: None,
                operation_id: "search_projector_tick",
                target_kind: "search_batch",
                target_public_id: None,
                result: AuditResult::Succeeded,
                before_version: None,
                after_version: None,
                reason: Some("batch_summary"),
                request_id: &batch_req_id,
                details,
            },
        )
        .await
        .map_err(|e| search_backend_unavailable(e.to_string()))?;
    }
    tx.commit().await.map_err(db_error)?;
    Ok(succeeded.len())
}

fn db_error(e: sqlx::Error) -> AppError {
    search_backend_unavailable(e.to_string())
}

// 每个文档只读取一次，保留等待该文档的投递编号。
type Dependencies = HashMap<Uuid, HashSet<i64>>;

#[derive(Default)]
struct Targets {
    works: Dependencies,
    scholars: Dependencies,
    changed_visibility: Dependencies,
}

impl Targets {
    fn add(
        &mut self,
        delivery: i64,
        kind: &str,
        id: Uuid,
        event: &str,
        payload: Value,
        republished: bool,
    ) {
        // 撤销后无法从当前署名反查旧学者，必须保留事件两端的投递依赖。
        let undo = payload["change_kind"] == "identity_undo";
        let narrow_merge = event == event_type::SCHOLAR_MERGED
            && payload["change_kind"] == "merge_scholar"
            && payload["affected_achievement_ids"].is_array();
        for key in [
            "before_scholar_ids",
            "after_scholar_ids",
            "affected_scholar_ids",
        ] {
            for scholar in payload_ids(&payload[key]) {
                self.scholars.entry(scholar).or_default().insert(delivery);
                if undo || (event == event_type::SCHOLAR_MERGED && !narrow_merge) {
                    self.changed_visibility
                        .entry(scholar)
                        .or_default()
                        .insert(delivery);
                }
            }
        }
        for work in payload_ids(&payload["affected_achievement_ids"]) {
            self.works.entry(work).or_default().insert(delivery);
        }

        let mut ids = vec![id];
        let mut narrow_survivor = None;
        if matches!(
            event,
            event_type::ACHIEVEMENT_MERGED | event_type::SCHOLAR_MERGED
        ) {
            let (survivor, absorbed) = merge_targets(id, &payload);
            if narrow_merge {
                narrow_survivor = Some(survivor);
            }
            ids.push(survivor);
            ids.extend(absorbed);
        } else if event == event_type::ACHIEVEMENT_SPLIT {
            ids.extend(payload_ids(&payload["replacement_ids"]));
            if let Some(original) = payload["original_id"].as_str().and_then(|v| v.parse().ok()) {
                ids.push(original);
            }
        }
        for id in ids {
            if kind == object_kind::ACHIEVEMENT {
                self.works.entry(id).or_default().insert(delivery);
            } else if kind == object_kind::SCHOLAR {
                self.scholars.entry(id).or_default().insert(delivery);
                let skip_survivor_fanout = narrow_survivor == Some(id);
                if !skip_survivor_fanout
                    && (undo || republished || event != event_type::SCHOLAR_UPSERTED)
                {
                    self.changed_visibility
                        .entry(id)
                        .or_default()
                        .insert(delivery);
                }
            }
        }
    }

    async fn project(
        mut self,
        pool: &sqlx::PgPool,
        index: &std::sync::Arc<OpenSearchIndex>,
        failed: &mut HashSet<i64>,
    ) -> Result<(), AppError> {
        let links: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
            "SELECT DISTINCT a.public_id, s.public_id, true
             FROM contributions c JOIN scholars s ON s.id = c.scholar_id
             JOIN achievements a ON a.id = c.achievement_id
             WHERE a.public_id = ANY($1) AND c.status = 'confirmed'
             UNION ALL
             SELECT DISTINCT a.public_id, s.public_id, false
             FROM contributions c JOIN scholars s ON s.id = c.scholar_id
             JOIN achievements a ON a.id = c.achievement_id
             WHERE s.public_id = ANY($2) AND c.status = 'confirmed'",
        )
        .bind(self.works.keys().copied().collect::<Vec<_>>())
        .bind(self.changed_visibility.keys().copied().collect::<Vec<_>>())
        .fetch_all(pool)
        .await
        .map_err(db_error)?;
        for (work, scholar, from_work) in links {
            if from_work {
                self.scholars
                    .entry(scholar)
                    .or_default()
                    .extend(&self.works[&work]);
            } else {
                self.works
                    .entry(work)
                    .or_default()
                    .extend(&self.changed_visibility[&scholar]);
            }
        }
        for (scholars, targets, sql) in [
            (false, self.works, include_str!("work_documents.sql")),
            (true, self.scholars, include_str!("scholar_documents.sql")),
        ] {
            let ids = targets.keys().copied().collect::<Vec<_>>();
            // 最多 4 路并发拉取文档并执行 Bulk 写入，提升投影吞吐而不压垮 OpenSearch。
            let chunk_size = (BATCH_LIMIT as usize).min(256);
            let mut join_set = tokio::task::JoinSet::new();
            let mut iter = ids.chunks(chunk_size).map(|c| c.to_vec());
            let spawn_next = |set: &mut tokio::task::JoinSet<Result<Vec<Uuid>, AppError>>,
                              chunk: Vec<Uuid>| {
                let pool = pool.clone();
                let index = std::sync::Arc::clone(index);
                set.spawn(async move {
                    let docs = sqlx::query_as(sql)
                        .bind(&chunk)
                        .fetch_all(&pool)
                        .await
                        .map_err(db_error)?;
                    index.bulk(scholars, &docs).await
                });
            };
            for _ in 0..4 {
                if let Some(chunk) = iter.next() {
                    spawn_next(&mut join_set, chunk);
                }
            }
            while let Some(joined) = join_set.join_next().await {
                let res = joined.map_err(|e| search_backend_unavailable(e.to_string()))??;
                for id in res {
                    failed.extend(&targets[&id]);
                }
                if let Some(chunk) = iter.next() {
                    spawn_next(&mut join_set, chunk);
                }
            }
        }
        Ok(())
    }
}

fn payload_ids(value: &Value) -> impl Iterator<Item = Uuid> + '_ {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str()?.parse().ok())
}

fn merge_targets(public_id: Uuid, payload: &Value) -> (Uuid, Vec<Uuid>) {
    let survivor = payload["survivor_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .unwrap_or(public_id);
    let mut removed: Vec<_> = payload_ids(&payload["absorbed_ids"])
        .filter(|id| *id != survivor)
        .collect();
    if public_id != survivor && !removed.contains(&public_id) {
        removed.push(public_id);
    }
    (survivor, removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use share_domain::outbox_events::{event_type, object_kind};
    use share_storage::{AppConfig, connect_pg_pool, ensure_initial_schema};
    use tokio::sync::Mutex;
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn identity_events_refresh_both_ends_even_after_unlink() {
        let [work, other, before, after, affected] = std::array::from_fn(|_| Uuid::new_v4());
        for change in ["identity_undo", "contribution_link"] {
            let mut targets = Targets::default();
            targets.add(
                7,
                object_kind::ACHIEVEMENT,
                work,
                event_type::ACHIEVEMENT_UPSERTED,
                json!({"change_kind":change,"before_scholar_ids":[before],
                    "after_scholar_ids":[after],"affected_scholar_ids":[affected],
                    "affected_achievement_ids":[other]}),
                false,
            );
            for id in [before, after, affected] {
                assert_eq!(targets.scholars[&id], HashSet::from([7]));
                assert_eq!(
                    targets.changed_visibility.contains_key(&id),
                    change == "identity_undo"
                );
            }
            for id in [work, other] {
                assert_eq!(targets.works[&id], HashSet::from([7]));
            }
        }
    }

    #[test]
    fn merge_tracks_payload_participants_and_work_dependencies() {
        let [survivor, absorbed, affected, work] = std::array::from_fn(|_| Uuid::new_v4());
        let mut targets = Targets::default();
        targets.add(
            9,
            object_kind::SCHOLAR,
            survivor,
            event_type::SCHOLAR_MERGED,
            json!({"survivor_id":survivor, "absorbed_ids":[absorbed],
                "affected_scholar_ids":[affected], "affected_achievement_ids":[work]}),
            false,
        );
        for id in [survivor, absorbed, affected] {
            assert_eq!(targets.scholars[&id], HashSet::from([9]));
            assert_eq!(targets.changed_visibility[&id], HashSet::from([9]));
        }
        assert_eq!(targets.works[&work], HashSet::from([9]));
    }

    #[test]
    fn repeated_events_share_a_single_current_document() {
        let mut targets = Targets::default();
        let work = Uuid::new_v4();
        let scholar = Uuid::new_v4();
        targets.add(
            1,
            object_kind::ACHIEVEMENT,
            work,
            event_type::ACHIEVEMENT_HIDDEN,
            json!({}),
            false,
        );
        targets.add(
            2,
            object_kind::ACHIEVEMENT,
            work,
            event_type::ACHIEVEMENT_UPSERTED,
            json!({}),
            false,
        );
        targets.add(
            3,
            object_kind::SCHOLAR,
            scholar,
            event_type::SCHOLAR_UPSERTED,
            json!({}),
            false,
        );
        targets.add(
            4,
            object_kind::SCHOLAR,
            scholar,
            event_type::SCHOLAR_HIDDEN,
            json!({}),
            false,
        );
        assert_eq!(targets.works[&work], HashSet::from([1, 2]));
        assert_eq!(targets.scholars[&scholar], HashSet::from([3, 4]));
        assert_eq!(targets.changed_visibility[&scholar], HashSet::from([4]));
    }

    #[test]
    fn merge_keeps_survivor_for_both_event_id_conventions() {
        let survivor = Uuid::new_v4();
        let absorbed = Uuid::new_v4();
        let payload = json!({"survivor_id":survivor, "absorbed_ids":[absorbed, survivor]});
        for event_id in [survivor, absorbed] {
            assert_eq!(
                merge_targets(event_id, &payload),
                (survivor, vec![absorbed])
            );
        }
        let other = Uuid::new_v4();
        assert_eq!(
            merge_targets(other, &payload),
            (survivor, vec![absorbed, other])
        );
    }

    static LIVE_PROJECTOR_LOCK: Mutex<()> = Mutex::const_new(());

    // 投递测试只消费当前连接的临时队列，避免改动宿主机的待处理事件。
    async fn projector_pool(db_url: &str) -> sqlx::PgPool {
        let pool = connect_pg_pool(db_url, 1).await.expect("pg");
        ensure_initial_schema(&pool).await.expect("schema");
        sqlx::raw_sql(
            "CREATE TEMP TABLE outbox_events (LIKE public.outbox_events INCLUDING ALL);
             CREATE TEMP TABLE outbox_consumer_deliveries (LIKE public.outbox_consumer_deliveries INCLUDING ALL);
             CREATE TEMP TABLE audit_logs (LIKE public.audit_logs INCLUDING ALL);"
        ).execute(&pool).await.unwrap();
        pool
    }

    fn test_config(database_url: String, opensearch_url: String) -> AppConfig {
        AppConfig {
            app_env: "test".into(),
            api_host: "127.0.0.1".into(),
            api_port: 0,
            app_secret: "test-app-secret-for-search-projector-cov".into(),
            public_base_url: None,
            trust_proxy_headers: false,
            database_url,
            opensearch_url,
            opensearch_works_index: "share_works".into(),
            opensearch_scholars_index: "share_scholars".into(),
            s3_endpoint: None,
            s3_region: "us-east-1".into(),
            s3_access_key: None,
            s3_secret_key: None,
            s3_bucket_raw_sources: "share-raw-sources".into(),
            s3_bucket_claim_proofs: "share-claim-proofs".into(),
            smtp_host: None,
            smtp_port: None,
            smtp_from: None,
            smtp_tls_enabled: false,
            smtp_password: None,
            smtp_secret_configured: false,
            orcid_client_id: None,
            orcid_client_secret: None,
            orcid_configured: false,
            orcid_redirect_uri: None,
            orcid_env: None,
            openalex_api_key: None,
            openalex_configured: false,
            maintenance_mode: false,
        }
    }

    async fn enqueue(
        pool: &sqlx::PgPool,
        kind: &str,
        public_id: Uuid,
        etype: &str,
        payload: Value,
    ) -> i64 {
        let event_id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO outbox_events
                (object_kind, object_public_id, object_version, event_type, payload)
            VALUES ($1, $2, 1, $3, $4)
            RETURNING id
            "#,
        )
        .bind(kind)
        .bind(public_id)
        .bind(etype)
        .bind(payload)
        .fetch_one(pool)
        .await
        .expect("insert outbox");
        sqlx::query(
            r#"
            INSERT INTO outbox_consumer_deliveries (outbox_event_id, consumer_name, status)
            VALUES ($1, 'search_projector', 'pending')
            "#,
        )
        .bind(event_id)
        .execute(pool)
        .await
        .expect("insert delivery");
        event_id
    }

    #[tokio::test]
    async fn live_projector_covers_achievement_and_scholar_event_paths() {
        let Ok(db_url) = std::env::var("DATABASE_URL") else {
            eprintln!("skip live projector: DATABASE_URL unset");
            return;
        };
        let _guard = LIVE_PROJECTOR_LOCK.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r"^/_bulk$"))
            .respond_with(|request: &wiremock::Request| {
                let items: Vec<_> = std::str::from_utf8(&request.body)
                    .unwrap()
                    .lines()
                    .step_by(2)
                    .map(|_| json!({"index":{"status":201}}))
                    .collect();
                ResponseTemplate::new(200).set_body_json(json!({"items":items}))
            })
            .mount(&server)
            .await;

        let pool = projector_pool(&db_url).await;
        let mut cfg = test_config(db_url.clone(), server.uri());
        cfg.opensearch_url = server.uri();
        let state = AppState::new(pool.clone(), cfg);

        let work_id = Uuid::new_v4();
        let survivor_id = Uuid::new_v4();
        let split_a = Uuid::new_v4();
        let split_b = Uuid::new_v4();
        for (pid, title) in [
            (work_id, "Proj Work"),
            (survivor_id, "Survivor Work"),
            (split_a, "Split A"),
            (split_b, "Split B"),
        ] {
            sqlx::query(
                r#"
                INSERT INTO achievements (public_id, type, title, normalized_title,
                    statistical_year, date_precision, data_scope, publication_status)
                VALUES ($1, 'paper', $2, lower($2), 2023, 'year', 'real', 'published')
                "#,
            )
            .bind(pid)
            .bind(title)
            .execute(&pool)
            .await
            .expect("insert work");
        }

        let scholar_id = Uuid::new_v4();
        let scholar_survivor = Uuid::new_v4();
        for (pid, name) in [
            (scholar_id, "Proj Scholar"),
            (scholar_survivor, "Surv Scholar"),
        ] {
            sqlx::query(
                r#"
                INSERT INTO scholars (public_id, name, normalized_name, data_scope, publication_status)
                VALUES ($1, $2, lower($2), 'real', 'published')
                "#,
            )
            .bind(pid)
            .bind(name)
            .execute(&pool)
            .await
            .expect("insert scholar");
        }

        let stale = enqueue(
            &pool,
            object_kind::ACHIEVEMENT,
            work_id,
            event_type::ACHIEVEMENT_UPSERTED,
            json!({}),
        )
        .await;
        enqueue(
            &pool,
            object_kind::ACHIEVEMENT,
            work_id,
            event_type::ACHIEVEMENT_HIDDEN,
            json!({}),
        )
        .await;
        enqueue(
            &pool,
            object_kind::ACHIEVEMENT,
            survivor_id,
            event_type::ACHIEVEMENT_MERGED,
            json!({
                "absorbed_ids": [work_id.to_string()],
                "survivor_id": survivor_id.to_string()
            }),
        )
        .await;
        enqueue(
            &pool,
            object_kind::ACHIEVEMENT,
            work_id,
            event_type::ACHIEVEMENT_SPLIT,
            json!({
                "replacement_ids": [split_a.to_string(), split_b.to_string()]
            }),
        )
        .await;
        enqueue(
            &pool,
            object_kind::SCHOLAR,
            scholar_id,
            event_type::SCHOLAR_UPSERTED,
            json!({}),
        )
        .await;
        enqueue(
            &pool,
            object_kind::SCHOLAR,
            scholar_id,
            event_type::SCHOLAR_HIDDEN,
            json!({}),
        )
        .await;
        enqueue(
            &pool,
            object_kind::SCHOLAR,
            scholar_survivor,
            event_type::SCHOLAR_MERGED,
            json!({
                "absorbed_ids": [scholar_id.to_string()],
                "survivor_id": scholar_survivor.to_string()
            }),
        )
        .await;
        // unknown pair → `_` arm
        enqueue(
            &pool,
            object_kind::NOTIFICATION,
            Uuid::new_v4(),
            event_type::NOTIFICATION_CREATED,
            json!({}),
        )
        .await;

        sqlx::query(
            "UPDATE outbox_consumer_deliveries SET status='processing',
            available_at=now()-interval '6 minutes' WHERE outbox_event_id=$1",
        )
        .bind(stale)
        .execute(&pool)
        .await
        .unwrap();
        let processed = run_projector_tick(&state).await.expect("tick");
        assert_eq!(processed, 8);
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 2);
        let docs: Vec<Value> = requests
            .iter()
            .flat_map(|r| {
                std::str::from_utf8(&r.body)
                    .unwrap()
                    .lines()
                    .skip(1)
                    .step_by(2)
                    .map(|line| serde_json::from_str(line).unwrap())
            })
            .collect();
        assert_eq!(docs.len(), 6);
        for id in [
            work_id,
            survivor_id,
            split_a,
            split_b,
            scholar_id,
            scholar_survivor,
        ] {
            assert_eq!(
                docs.iter()
                    .filter(|doc| doc["public_id"] == json!(id))
                    .count(),
                1
            );
        }

        for pid in [work_id, survivor_id, split_a, split_b] {
            let _ = sqlx::query("DELETE FROM achievements WHERE public_id = $1")
                .bind(pid)
                .execute(&pool)
                .await;
        }
        for pid in [scholar_id, scholar_survivor] {
            let _ = sqlx::query("DELETE FROM scholars WHERE public_id = $1")
                .bind(pid)
                .execute(&pool)
                .await;
        }
    }

    #[tokio::test]
    async fn live_projector_marks_failure_path_when_opensearch_down() {
        let Ok(db_url) = std::env::var("DATABASE_URL") else {
            eprintln!("skip live projector failure: DATABASE_URL unset");
            return;
        };
        let _guard = LIVE_PROJECTOR_LOCK.lock().await;
        // 无 mock → index 调用失败，走 Err 分支回写 pending/dead
        let pool = projector_pool(&db_url).await;
        let cfg = test_config(
            db_url,
            "http://127.0.0.1:1".into(), // 必定连不上
        );
        let state = AppState::new(pool.clone(), cfg);

        let work_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO achievements (public_id, type, title, normalized_title,
                statistical_year, date_precision, data_scope, publication_status)
            VALUES ($1, 'paper', 'Fail Work', 'fail work', 2021, 'year', 'real', 'published')
            "#,
        )
        .bind(work_id)
        .execute(&pool)
        .await
        .expect("insert");
        enqueue(
            &pool,
            object_kind::ACHIEVEMENT,
            work_id,
            event_type::ACHIEVEMENT_UPSERTED,
            json!({}),
        )
        .await;

        let processed = run_projector_tick(&state).await.expect("tick");
        assert_eq!(processed, 0);
        let status: String = sqlx::query_scalar("SELECT status FROM outbox_consumer_deliveries")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "pending");

        let _ = sqlx::query("DELETE FROM achievements WHERE public_id = $1")
            .bind(work_id)
            .execute(&pool)
            .await;
    }
}
