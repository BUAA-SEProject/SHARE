//! `search_projector` Outbox 消费（3.4 / 4.7）。
//!
//! 说明：`share-storage` 当前仅提供投递行 INSERT（`publish_outbox_in_tx`），尚
//! 无 poll/complete 辅助函数；在不修改 `share-storage` 的白名单约束下，本模块
//! 对 `outbox_consumer_deliveries` 使用只读/状态更新 SQL，审计经 `record_audit_in_tx`。

use chrono::Utc;
use serde_json::{Value, json};
use share_core::{AppError, AppState};
use share_domain::{
    AuditResult, OutboxConsumer,
    outbox_events::{event_type, object_kind},
};
use share_storage::{AuditLogInput, record_audit_in_tx};
use sqlx::Row;
use uuid::Uuid;

use crate::error::search_backend_unavailable;
use crate::opensearch_index::OpenSearchIndex;
use crate::policy::SEARCH_PROJECTOR_CONSUMER;
use crate::text::normalize_title_for_match;

const BATCH_LIMIT: i64 = 32;

pub async fn run_projector_tick(state: &AppState) -> Result<usize, AppError> {
    let index = OpenSearchIndex::from_config(&state.config);
    let mut processed = 0usize;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|e| search_backend_unavailable(e.to_string()))?;
    let claimed = sqlx::query(
        r#"
        WITH next AS (
            SELECT d.id
            FROM outbox_consumer_deliveries d
            WHERE d.consumer_name = $1
              AND d.status = 'pending'
              AND d.available_at <= now()
            ORDER BY d.available_at ASC, d.id ASC
            FOR UPDATE SKIP LOCKED
            LIMIT $2
        )
        UPDATE outbox_consumer_deliveries d
        SET status = 'processing', attempts = d.attempts + 1
        FROM next
        WHERE d.id = next.id
        RETURNING d.id, d.outbox_event_id
        "#,
    )
    .bind(SEARCH_PROJECTOR_CONSUMER)
    .bind(BATCH_LIMIT)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;
    tx.commit()
        .await
        .map_err(|e| search_backend_unavailable(e.to_string()))?;

    for row in claimed {
        let delivery_id: i64 = row.get("id");
        let event_id: i64 = row.get("outbox_event_id");
        match process_one(state, &index, event_id).await {
            Ok(()) => {
                sqlx::query(
                    r#"
                    UPDATE outbox_consumer_deliveries
                    SET status = 'succeeded', processed_at = now(),
                        last_error_code = NULL, last_error_message = NULL
                    WHERE id = $1
                    "#,
                )
                .bind(delivery_id)
                .execute(&state.pool)
                .await
                .map_err(|e| search_backend_unavailable(e.to_string()))?;
                processed += 1;
            }
            Err(err) => {
                let msg = format!("{err:?}");
                let truncated: String = msg.chars().take(500).collect();
                sqlx::query(
                    r#"
                    UPDATE outbox_consumer_deliveries
                    SET status = CASE WHEN attempts >= 8 THEN 'dead' ELSE 'pending' END,
                        available_at = now() + interval '30 seconds',
                        last_error_code = 'PROJECTOR_FAILED',
                        last_error_message = $2
                    WHERE id = $1
                    "#,
                )
                .bind(delivery_id)
                .bind(&truncated)
                .execute(&state.pool)
                .await
                .map_err(|e| search_backend_unavailable(e.to_string()))?;
            }
        }
    }

    Ok(processed)
}

async fn process_one(
    state: &AppState,
    index: &OpenSearchIndex,
    event_db_id: i64,
) -> Result<(), AppError> {
    let event = sqlx::query(
        r#"
        SELECT object_kind, object_public_id, object_version, event_type, payload
        FROM outbox_events WHERE id = $1
        "#,
    )
    .bind(event_db_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let kind: String = event.get("object_kind");
    let public_id: Uuid = event.get("object_public_id");
    let version: i64 = event.get("object_version");
    let etype: String = event.get("event_type");
    let payload: Value = event.get("payload");

    match (kind.as_str(), etype.as_str()) {
        (object_kind::ACHIEVEMENT, event_type::ACHIEVEMENT_UPSERTED) => {
            if let Some(doc) = load_work_doc(&state.pool, public_id).await? {
                index.index_work_doc(&doc).await?;
            }
        }
        (object_kind::ACHIEVEMENT, event_type::ACHIEVEMENT_HIDDEN) => {
            index.delete_work_doc(public_id).await?;
        }
        (object_kind::ACHIEVEMENT, event_type::ACHIEVEMENT_MERGED) => {
            if let Some(arr) = payload.get("absorbed_ids").and_then(|v| v.as_array()) {
                for id in arr {
                    if let Some(u) = id.as_str().and_then(|s| Uuid::parse_str(s).ok()) {
                        index.delete_work_doc(u).await?;
                    }
                }
            }
            let survivor = payload
                .get("survivor_id")
                .and_then(|v| v.as_str())
                .and_then(|s| Uuid::parse_str(s).ok())
                .unwrap_or(public_id);
            if let Some(doc) = load_work_doc(&state.pool, survivor).await? {
                index.index_work_doc(&doc).await?;
            }
            index.delete_work_doc(public_id).await.ok();
        }
        (object_kind::ACHIEVEMENT, event_type::ACHIEVEMENT_SPLIT) => {
            index.delete_work_doc(public_id).await?;
            if let Some(arr) = payload.get("replacement_ids").and_then(|v| v.as_array()) {
                for id in arr {
                    if let Some(u) = id.as_str().and_then(|s| Uuid::parse_str(s).ok())
                        && let Some(doc) = load_work_doc(&state.pool, u).await?
                    {
                        index.index_work_doc(&doc).await?;
                    }
                }
            }
        }
        (object_kind::SCHOLAR, event_type::SCHOLAR_UPSERTED) => {
            if let Some(doc) = load_scholar_doc(&state.pool, public_id).await? {
                index.index_scholar_doc(&doc).await?;
            }
        }
        (object_kind::SCHOLAR, event_type::SCHOLAR_HIDDEN) => {
            index.delete_scholar_doc(public_id).await?;
        }
        (object_kind::SCHOLAR, event_type::SCHOLAR_MERGED) => {
            if let Some(arr) = payload.get("absorbed_ids").and_then(|v| v.as_array()) {
                for id in arr {
                    if let Some(u) = id.as_str().and_then(|s| Uuid::parse_str(s).ok()) {
                        index.delete_scholar_doc(u).await?;
                    }
                }
            }
            let survivor = payload
                .get("survivor_id")
                .and_then(|v| v.as_str())
                .and_then(|s| Uuid::parse_str(s).ok())
                .unwrap_or(public_id);
            if let Some(doc) = load_scholar_doc(&state.pool, survivor).await? {
                index.index_scholar_doc(&doc).await?;
            }
            index.delete_scholar_doc(public_id).await.ok();
        }
        _ => {}
    }

    // DI19 最小化审计：仅记录投影消费成功
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|e| search_backend_unavailable(e.to_string()))?;
    record_audit_in_tx(
        &mut tx,
        AuditLogInput {
            actor_kind: "system",
            actor_account_db_id: None,
            // system 角色要求 operator_id / actor_account_id 均为 NULL（audit_logs CHECK）。
            operator_id: None,
            operation_id: "search_projector_tick",
            target_kind: &kind,
            target_public_id: Some(public_id),
            result: AuditResult::Succeeded,
            before_version: None,
            after_version: Some(version),
            reason: Some(&etype),
            request_id: &format!("search-projector-{}", Uuid::new_v4()),
            details: json!({
                "consumer": OutboxConsumer::SearchProjector.as_str(),
                "consumer_name": SEARCH_PROJECTOR_CONSUMER,
            }),
        },
    )
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;
    tx.commit()
        .await
        .map_err(|e| search_backend_unavailable(e.to_string()))?;

    Ok(())
}

async fn load_work_doc(
    pool: &sqlx::PgPool,
    public_id: Uuid,
) -> Result<Option<Value>, AppError> {
    let row = sqlx::query(
        r#"
        SELECT a.id, a.public_id, a.type, a.data_scope, a.publication_status, a.statistical_year,
               a.doi, a.title, a.normalized_title, a.keywords, a.venue, a.version, a.updated_at
        FROM achievements a WHERE a.public_id = $1
        "#,
    )
    .bind(public_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let db_id: i64 = row.get("id");

    let authors: Vec<String> = sqlx::query_scalar(
        "SELECT raw_name FROM contributions WHERE achievement_id = $1 ORDER BY author_order NULLS LAST, id",
    )
    .bind(db_id)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let scholar_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT s.public_id FROM contributions c
        JOIN scholars s ON s.id = c.scholar_id
        WHERE c.achievement_id = $1 AND c.status = 'confirmed'
        "#,
    )
    .bind(db_id)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let org_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT o.public_id FROM achievement_organizations ao
        JOIN organizations o ON o.id = ao.organization_id
        WHERE ao.achievement_id = $1 AND ao.organization_id IS NOT NULL
        "#,
    )
    .bind(db_id)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let topic_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT t.public_id FROM achievement_classifications ac
        JOIN topics t ON t.id = ac.topic_id
        WHERE ac.achievement_id = $1
        "#,
    )
    .bind(db_id)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let year: Option<i16> = row.try_get("statistical_year").ok().flatten();
    let title: String = row.get("title");
    let norm: String = row
        .try_get::<String, _>("normalized_title")
        .unwrap_or_else(|_| normalize_title_for_match(&title));
    let keywords: Vec<String> = row.try_get("keywords").unwrap_or_default();
    let doi: Option<String> = row.try_get("doi").ok().flatten();
    let venue: Option<String> = row.try_get("venue").ok().flatten();
    let updated_at: chrono::DateTime<Utc> = row.get("updated_at");
    let version: i64 = row.get("version");

    Ok(Some(json!({
        "public_id": row.get::<Uuid, _>("public_id"),
        "type": row.get::<String, _>("type"),
        "data_scope": row.get::<String, _>("data_scope"),
        "publication_status": row.get::<String, _>("publication_status"),
        "statistical_year": year,
        "has_year": year.is_some(),
        "doi": doi,
        "normalized_title": norm,
        "title": title,
        "keywords": keywords,
        "author_names": authors,
        "venue": venue,
        "scholar_ids": scholar_ids,
        "topic_ids": topic_ids,
        "organization_ids": org_ids,
        "organization_roles": [],
        "source_version": version,
        "updated_at": updated_at.to_rfc3339(),
    })))
}

async fn load_scholar_doc(
    pool: &sqlx::PgPool,
    public_id: Uuid,
) -> Result<Option<Value>, AppError> {
    let row = sqlx::query(
        r#"
        SELECT public_id, name, normalized_name, aliases, orcid, data_scope,
               publication_status, version, updated_at
        FROM scholars WHERE public_id = $1
        "#,
    )
    .bind(public_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let db_id: i64 = sqlx::query_scalar("SELECT id FROM scholars WHERE public_id = $1")
        .bind(public_id)
        .fetch_one(pool)
        .await
        .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let works = sqlx::query(
        r#"
        SELECT a.public_id, a.type, a.statistical_year
        FROM contributions c
        JOIN achievements a ON a.id = c.achievement_id
        WHERE c.scholar_id = $1 AND c.status = 'confirmed' AND a.publication_status = 'published'
        ORDER BY a.statistical_year DESC NULLS LAST, a.public_id ASC
        LIMIT 20
        "#,
    )
    .bind(db_id)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let confirmed_works: Vec<Value> = works
        .iter()
        .map(|w| {
            json!({
                "achievement_id": w.get::<Uuid, _>("public_id"),
                "type": w.get::<String, _>("type"),
                "statistical_year": w.try_get::<Option<i16>, _>("statistical_year").ok().flatten(),
                "topic_ids": [],
                "affiliation_org_id": null
            })
        })
        .collect();

    let aliases: Vec<String> = row.try_get("aliases").unwrap_or_default();
    let updated_at: chrono::DateTime<Utc> = row.get("updated_at");

    Ok(Some(json!({
        "public_id": row.get::<Uuid, _>("public_id"),
        "data_scope": row.get::<String, _>("data_scope"),
        "publication_status": row.get::<String, _>("publication_status"),
        "claim_state": "unclaimed",
        "orcid": row.try_get::<Option<String>, _>("orcid").ok().flatten(),
        "normalized_name": row.get::<String, _>("normalized_name"),
        "name": row.get::<String, _>("name"),
        "aliases_exact": aliases,
        "aliases": aliases,
        "confirmed_works": confirmed_works,
        "source_version": row.get::<i64, _>("version"),
        "updated_at": updated_at.to_rfc3339(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use share_domain::outbox_events::{event_type, object_kind};
    use share_storage::{AppConfig, connect_pg_pool, ensure_initial_schema};
    use tokio::sync::Mutex;
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    /// 共享 Postgres Outbox 的 live 测需串行，避免并行抢同一批 pending 投递。
    static LIVE_PROJECTOR_LOCK: Mutex<()> = Mutex::const_new(());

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
        Mock::given(method("PUT"))
            .and(path_regex(r".*/_doc/.*"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({"result": "created"})))
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path_regex(r".*/_doc/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"result": "deleted"})))
            .mount(&server)
            .await;

        let pool = connect_pg_pool(&db_url, 3).await.expect("pg");
        ensure_initial_schema(&pool).await.expect("schema");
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
        for (pid, name) in [(scholar_id, "Proj Scholar"), (scholar_survivor, "Surv Scholar")] {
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

        enqueue(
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
            work_id,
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
            scholar_id,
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

        let processed = run_projector_tick(&state).await.expect("tick");
        assert!(processed >= 8, "expected >=8 processed, got {processed}");

        // load helpers for missing ids
        assert!(load_work_doc(&pool, Uuid::from_bytes([0xee; 16]))
            .await
            .unwrap()
            .is_none());
        assert!(load_scholar_doc(&pool, Uuid::from_bytes([0xef; 16]))
            .await
            .unwrap()
            .is_none());
        let doc = load_work_doc(&pool, survivor_id).await.unwrap().unwrap();
        assert_eq!(doc["title"], "Survivor Work");
        let sdoc = load_scholar_doc(&pool, scholar_survivor)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sdoc["name"], "Surv Scholar");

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
        let pool = connect_pg_pool(&db_url, 3).await.expect("pg");
        ensure_initial_schema(&pool).await.expect("schema");
        // 清掉历史 pending，避免并行/残留投递干扰本用例计数。
        let _ = sqlx::query(
            r#"
            UPDATE outbox_consumer_deliveries
            SET status = 'dead', last_error_code = 'TEST_DRAIN'
            WHERE consumer_name = 'search_projector' AND status IN ('pending', 'processing')
            "#,
        )
        .execute(&pool)
        .await;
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

        let _ = sqlx::query("DELETE FROM achievements WHERE public_id = $1")
            .bind(work_id)
            .execute(&pool)
            .await;
    }
}
