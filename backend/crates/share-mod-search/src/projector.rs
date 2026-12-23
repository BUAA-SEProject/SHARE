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

    // 投递表没有 updated_at。processing 期间 available_at 记录本次领取时间。
    let claimed = sqlx::query(
        r#"
        WITH next AS (
            SELECT d.id, d.available_at, e.priority, e.event_type = ANY($3) AS urgent
            FROM outbox_consumer_deliveries d
            JOIN outbox_events e ON e.id = d.outbox_event_id
            WHERE d.consumer_name = $1 AND (
                (d.status = 'pending' AND d.available_at <= now()) OR
                (d.status = 'processing' AND d.available_at < now() - interval '5 minutes')
            )
            ORDER BY urgent DESC, e.priority, d.available_at, d.id
            LIMIT $2 FOR UPDATE OF d SKIP LOCKED
        ), claimed AS (
            UPDATE outbox_consumer_deliveries d
            SET status = 'processing', attempts = d.attempts + 1, available_at = now()
            FROM next WHERE d.id = next.id
            RETURNING d.id, d.outbox_event_id, d.attempts, next.urgent, next.priority, next.available_at
        )
        SELECT * FROM claimed ORDER BY urgent DESC, priority, available_at, id
        "#,
    )
    .bind(SEARCH_PROJECTOR_CONSUMER)
    .bind(BATCH_LIMIT)
    .bind(&[event_type::ACHIEVEMENT_HIDDEN, event_type::ACHIEVEMENT_MERGED,
        event_type::ACHIEVEMENT_SPLIT, event_type::SCHOLAR_HIDDEN, event_type::SCHOLAR_MERGED][..])
    .fetch_all(&state.pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    for row in claimed {
        let delivery_id: i64 = row.get("id");
        let event_id: i64 = row.get("outbox_event_id");
        let attempts: i32 = row.get("attempts");
        match process_one(state, &index, event_id).await {
            Ok(()) => {
                let completed = sqlx::query(
                    r#"
                    UPDATE outbox_consumer_deliveries
                    SET status = 'succeeded', processed_at = now(),
                        last_error_code = NULL, last_error_message = NULL
                    WHERE id = $1 AND attempts = $2 AND status = 'processing'
                    "#,
                )
                .bind(delivery_id)
                .bind(attempts)
                .execute(&state.pool)
                .await
                .map_err(|e| search_backend_unavailable(e.to_string()))?;
                processed += completed.rows_affected() as usize;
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
                    WHERE id = $1 AND attempts = $3 AND status = 'processing'
                    "#,
                )
                .bind(delivery_id)
                .bind(&truncated)
                .bind(attempts)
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

    let pool = &state.pool;
    match (kind.as_str(), etype.as_str()) {
        (object_kind::ACHIEVEMENT, event_type::ACHIEVEMENT_UPSERTED) => {
            refresh_work(pool, index, public_id).await?;
        }
        (object_kind::ACHIEVEMENT, event_type::ACHIEVEMENT_HIDDEN) => {
            index.delete_work_doc(public_id).await?;
            refresh_linked_scholars(pool, index, public_id).await?;
        }
        (object_kind::ACHIEVEMENT, event_type::ACHIEVEMENT_MERGED) => {
            let (survivor, removed) = merge_targets(public_id, &payload);
            for id in removed {
                index.delete_work_doc(id).await?;
            }
            refresh_work(pool, index, survivor).await?;
        }
        (object_kind::ACHIEVEMENT, event_type::ACHIEVEMENT_SPLIT) => {
            index.delete_work_doc(public_id).await?;
            for id in payload_ids(&payload["replacement_ids"]) {
                refresh_work(pool, index, id).await?;
            }
        }
        (object_kind::SCHOLAR, event_type::SCHOLAR_UPSERTED) => {
            if let Some(doc) = load_scholar_doc(pool, public_id).await? {
                index.index_scholar_doc(&doc).await?;
            }
        }
        (object_kind::SCHOLAR, event_type::SCHOLAR_HIDDEN) => {
            index.delete_scholar_doc(public_id).await?;
            refresh_linked_works(pool, index, public_id).await?;
        }
        (object_kind::SCHOLAR, event_type::SCHOLAR_MERGED) => {
            let (survivor, removed) = merge_targets(public_id, &payload);
            for id in removed {
                index.delete_scholar_doc(id).await?;
            }
            if let Some(doc) = load_scholar_doc(pool, survivor).await? {
                index.index_scholar_doc(&doc).await?;
            }
            refresh_linked_works(pool, index, survivor).await?;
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

async fn refresh_work(
    pool: &sqlx::PgPool,
    index: &OpenSearchIndex,
    id: Uuid,
) -> Result<(), AppError> {
    if let Some(doc) = load_work_doc(pool, id).await? {
        index.index_work_doc(&doc).await?;
    }
    refresh_linked_scholars(pool, index, id).await
}

async fn refresh_linked_scholars(
    pool: &sqlx::PgPool,
    index: &OpenSearchIndex,
    work: Uuid,
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT s.public_id FROM contributions c
           JOIN scholars s ON s.id = c.scholar_id
           JOIN achievements a ON a.id = c.achievement_id
           WHERE a.public_id = $1 AND s.publication_status = 'published'"#,
    )
    .bind(work)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;
    for id in ids {
        if let Some(doc) = load_scholar_doc(pool, id).await? {
            index.index_scholar_doc(&doc).await?;
        }
    }
    Ok(())
}

async fn refresh_linked_works(
    pool: &sqlx::PgPool,
    index: &OpenSearchIndex,
    scholar: Uuid,
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT a.public_id FROM contributions c
           JOIN scholars s ON s.id = c.scholar_id
           JOIN achievements a ON a.id = c.achievement_id
           WHERE s.public_id = $1 AND a.publication_status = 'published'"#,
    )
    .bind(scholar)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;
    for id in ids {
        if let Some(doc) = load_work_doc(pool, id).await? {
            index.index_work_doc(&doc).await?;
        }
    }
    Ok(())
}

async fn load_work_doc(pool: &sqlx::PgPool, public_id: Uuid) -> Result<Option<Value>, AppError> {
    let row = sqlx::query(
        r#"
        SELECT a.id, a.public_id, a.type, a.data_scope, a.publication_status, a.statistical_year,
               a.doi, a.title, a.normalized_title, a.keywords, a.venue, a.version, a.updated_at
        FROM achievements a WHERE a.public_id = $1 AND a.publication_status = 'published'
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
        SELECT DISTINCT s.public_id FROM contributions c
        JOIN scholars s ON s.id = c.scholar_id
        WHERE c.achievement_id = $1 AND c.status = 'confirmed' AND s.publication_status = 'published'
        "#,
    )
    .bind(db_id)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let roles: Vec<Value> = sqlx::query_scalar(
        r#"SELECT jsonb_build_object(
               'organization_id', o.public_id,
               'role', ao.role_code,
               'name', COALESCE(o.canonical_name, ao.raw_organization_name)
           )
           FROM achievement_organizations ao LEFT JOIN organizations o ON o.id = ao.organization_id
           WHERE ao.achievement_id = $1 ORDER BY ao.id"#,
    )
    .bind(db_id)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;
    let org_ids: Vec<_> = roles
        .iter()
        .filter_map(|r| r["organization_id"].as_str())
        .collect();

    let source_names: Vec<String> = sqlx::query_scalar(
        r#"SELECT DISTINCT d.name FROM source_records r JOIN data_sources d ON d.id = r.source_id
           WHERE r.achievement_id = $1 ORDER BY d.name"#,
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
        "organization_roles": roles,
        "source_names": source_names,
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
        SELECT s.id, s.public_id, s.name, s.normalized_name, s.aliases, s.orcid, s.data_scope,
               s.publication_status, s.version, s.updated_at,
               CASE WHEN EXISTS (SELECT 1 FROM ownership_bindings b
                    WHERE b.scholar_id = s.id AND b.status = 'active')
                    THEN 'claimed' ELSE 'unclaimed' END AS claim_state
        FROM scholars s WHERE s.public_id = $1 AND s.publication_status = 'published'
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
    let works = sqlx::query(
        r#"
        SELECT a.public_id, a.title, a.type, a.statistical_year,
               ARRAY(SELECT t.public_id FROM achievement_classifications ac
                     JOIN topics t ON t.id = ac.topic_id WHERE ac.achievement_id = a.id) AS topic_ids,
               ARRAY(SELECT DISTINCT o.public_id FROM achievement_organizations ao
                     JOIN organizations o ON o.id = ao.organization_id
                     WHERE ao.achievement_id = a.id) AS organization_ids,
               array_agg(DISTINCT org.public_id) FILTER (WHERE org.public_id IS NOT NULL) AS affiliations,
               array_agg(DISTINCT coalesce(c.raw_affiliation, org.canonical_name))
                   FILTER (WHERE c.raw_affiliation IS NOT NULL OR org.id IS NOT NULL) AS names
        FROM contributions c
        JOIN achievements a ON a.id = c.achievement_id
        LEFT JOIN organizations org ON org.id = c.affiliation_org_id
        WHERE c.scholar_id = $1 AND c.status = 'confirmed' AND a.publication_status = 'published'
        GROUP BY a.id
        ORDER BY a.statistical_year DESC NULLS LAST, a.public_id ASC
        "#,
    )
    .bind(db_id)
    .fetch_all(pool)
    .await
    .map_err(|e| search_backend_unavailable(e.to_string()))?;

    let mut affiliation_years = std::collections::BTreeSet::new();
    let mut confirmed_works = Vec::with_capacity(works.len());
    for w in works {
        let year = w.get::<Option<i16>, _>("statistical_year");
        for name in w.get::<Option<Vec<String>>, _>("names").unwrap_or_default() {
            affiliation_years.insert(match year {
                Some(y) => format!("{name}/{y}"),
                None => name,
            });
        }
        let affiliations = w
            .get::<Option<Vec<Uuid>>, _>("affiliations")
            .unwrap_or_default();
        confirmed_works.push(json!({
            "achievement_id": w.get::<Uuid, _>("public_id"),
            "title": w.get::<String, _>("title"),
            "type": w.get::<String, _>("type"),
            "statistical_year": year,
            "topic_ids": w.get::<Vec<Uuid>, _>("topic_ids"),
            "organization_ids": w.get::<Vec<Uuid>, _>("organization_ids"),
            "affiliation_org_id": match affiliations.as_slice() {
                [] => Value::Null,
                [id] => json!(id),
                _ => json!(affiliations),
            }
        }));
    }

    let aliases: Vec<String> = row.try_get("aliases").unwrap_or_default();
    let updated_at: chrono::DateTime<Utc> = row.get("updated_at");

    Ok(Some(json!({
        "public_id": row.get::<Uuid, _>("public_id"),
        "data_scope": row.get::<String, _>("data_scope"),
        "publication_status": row.get::<String, _>("publication_status"),
        "claim_state": row.get::<String, _>("claim_state"),
        "source_affiliation_and_years": affiliation_years,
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
        assert_eq!(requests[0].method.as_str(), "DELETE");
        for id in [survivor_id, scholar_survivor] {
            let methods: Vec<_> = requests
                .iter()
                .filter(|r| r.url.path().ends_with(&id.to_string()))
                .map(|r| r.method.as_str())
                .collect();
            assert_eq!(methods, ["PUT"]);
        }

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
