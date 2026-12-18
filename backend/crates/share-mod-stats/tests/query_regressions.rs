//! Database-backed regressions for the graph filters and the statistics query.
//! Each test owns a throwaway database on the server named by `SHARE_STATS_TEST_DATABASE_URL`.

use std::future::Future;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use share_core::AppState;
use share_storage::AppConfig;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

async fn post(app: &axum::Router, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn shortest_path(app: &axum::Router, filters: Value) -> (StatusCode, Value) {
    let body = json!({
        "source_scholar_id": id(1), "target_scholar_id": id(3), "graph_query": filters
    });
    post(app, "/api/v1/collaboration/shortest-path", body).await
}

fn app(state: AppState) -> axum::Router {
    axum::Router::new()
        .nest("/api/v1", share_mod_stats::router())
        .with_state(state)
}

async fn with_scratch_database<F>(check: impl FnOnce(PgPool) -> F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let url = std::env::var("SHARE_STATS_TEST_DATABASE_URL").expect("scratch database is required");
    let (server, database) = url.rsplit_once('/').unwrap();
    assert!(database.starts_with("share_stats_test"));
    let scratch = format!("share_stats_test_{}", Uuid::new_v4().simple());
    let admin = PgPool::connect(&url).await.unwrap();
    sqlx::query(&format!("CREATE DATABASE {scratch}"))
        .execute(&admin)
        .await
        .unwrap();
    let pool = PgPool::connect(&format!("{server}/{scratch}"))
        .await
        .unwrap();
    share_storage::ensure_initial_schema(&pool).await.unwrap();

    // Run the check as a task so that the database is dropped even if it panics.
    let outcome = tokio::spawn(check(pool.clone())).await;
    pool.close().await;
    sqlx::query(&format!("DROP DATABASE {scratch} WITH (FORCE)"))
        .execute(&admin)
        .await
        .unwrap();
    outcome.unwrap();
}

/// SPEC 4.1 / 6.2, DI23 and the merge redirect required by AC58.
#[tokio::test]
#[ignore = "requires a role that may create databases via SHARE_STATS_TEST_DATABASE_URL, and DATABASE_URL for AppConfig"]
async fn graph_filters_follow_topic_descendants_and_merged_organizations() {
    with_scratch_database(check_filters).await;
}

/// The summary counters once probed a materialized CTE per row, which took
/// seconds at this size and grew quadratically.
#[tokio::test]
#[ignore = "requires a role that may create databases via SHARE_STATS_TEST_DATABASE_URL, and DATABASE_URL for AppConfig"]
async fn statistics_stay_within_the_timeout_for_ten_thousand_papers() {
    with_scratch_database(check_statistics_at_scale).await;
}

async fn check_statistics_at_scale(pool: PgPool) {
    // Every tenth paper has no organization and every fifth has no keywords.
    // ANALYZE keeps the planner independent of autovacuum timing.
    sqlx::raw_sql(
        "INSERT INTO organizations (canonical_name, normalized_name)
         SELECT 'o' || i, 'o' || i FROM generate_series(1, 100) i;
         INSERT INTO achievements (type, title, normalized_title, statistical_year, keywords, publication_status)
         SELECT 'paper', 'p' || i, 'p' || i, 2000 + i % 20,
                CASE WHEN i % 5 = 0 THEN '{}' ELSE ARRAY['k' || i % 50, ' '] END, 'published'
         FROM generate_series(1, 10000) i;
         INSERT INTO achievement_organizations
             (achievement_id, organization_id, raw_organization_name, role_code, confirmed)
         SELECT a.id, o.id, o.canonical_name, 'affiliation', true
         FROM achievements a JOIN organizations o ON o.id = 1 + a.id % 100
         WHERE a.id % 10 <> 0;
         ANALYZE;",
    )
    .execute(&pool)
    .await
    .unwrap();
    let options = pool
        .connect_options()
        .as_ref()
        .clone()
        .options([("statement_timeout", "3s")]);
    let limited = PgPool::connect_with(options).await.unwrap();
    let app = app(AppState::new(
        limited.clone(),
        AppConfig::from_env().unwrap(),
    ));

    for statistic in ["institution_ranking", "topic_distribution", "keyword_trend"] {
        let body = json!({"statistics_query": {"statistic": statistic}});
        let (status, result) = post(&app, "/api/v1/statistics/query", body).await;
        assert_eq!(status, StatusCode::OK, "{statistic}: {result}");
        assert_eq!(result["total_achievements"], 10_000);
        assert_eq!(result["unknown_organization_count"], 1_000);
        assert_eq!(result["keyword_coverage"], 0.8);
        if statistic == "keyword_trend" {
            // Years divisible by five hold exactly the papers without keywords.
            let rows = result["rows"].as_array().unwrap();
            assert!(rows.iter().all(|row| row["keyword_coverage"] == 1.0));
            assert!(
                rows.iter()
                    .all(|row| row["year"].as_i64().unwrap() % 5 != 0)
            );
        }
    }
    limited.close().await;
}

async fn check_filters(pool: PgPool) {
    // A-B is filed under child-a and B-C under child-b. A-D-C is the detour
    // under an unrelated topic, and D has no affiliation evidence.
    // A signed for an organization that was later merged twice: first -> second -> survivor.
    sqlx::raw_sql(
        "INSERT INTO scholars (public_id, name, normalized_name, publication_status)
         SELECT ('00000000-0000-0000-0000-' || lpad(to_hex(i), 12, '0'))::uuid, 's' || i, 's' || i, 'published'
         FROM generate_series(1, 4) i;
         INSERT INTO achievements (type, title, normalized_title, publication_status)
         SELECT 'paper', t, t, 'published' FROM unnest(ARRAY['ab', 'bc', 'ad', 'dc']) t;
         INSERT INTO topics (public_id, system, system_version, code, name)
         VALUES ('00000000-0000-0000-0000-000000000300', 'topic', 'topic-v1', 'parent', 'parent'),
                ('00000000-0000-0000-0000-000000000303', 'topic', 'topic-v1', 'other', 'other');
         INSERT INTO topics (public_id, system, system_version, code, name, parent_id)
         SELECT child.public_id::uuid, 'topic', 'topic-v1', child.code, child.code, parent.id
         FROM topics parent CROSS JOIN (VALUES
             ('00000000-0000-0000-0000-000000000301', 'child-a'),
             ('00000000-0000-0000-0000-000000000302', 'child-b')) child(public_id, code)
         WHERE parent.code = 'parent';
         INSERT INTO achievement_classifications (achievement_id, topic_id)
         SELECT a.id, t.id
         FROM (VALUES ('ab', 'child-a'), ('bc', 'child-b'), ('ad', 'other'), ('dc', 'other')) filed(paper, topic)
         JOIN achievements a ON a.title = filed.paper JOIN topics t ON t.code = filed.topic;
         INSERT INTO organizations (public_id, canonical_name, normalized_name)
         VALUES ('00000000-0000-0000-0000-000000000203', 'survivor', 'survivor'),
                ('00000000-0000-0000-0000-000000000204', 'unrelated', 'unrelated');
         INSERT INTO organizations (public_id, canonical_name, normalized_name, status, merged_into_id)
         SELECT '00000000-0000-0000-0000-000000000202', 'second', 'second', 'merged', id
         FROM organizations WHERE canonical_name = 'survivor';
         INSERT INTO organizations (public_id, canonical_name, normalized_name, status, merged_into_id)
         SELECT '00000000-0000-0000-0000-000000000201', 'first', 'first', 'merged', id
         FROM organizations WHERE canonical_name = 'second';
         INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status, affiliation_org_id)
         SELECT a.id, s.id, s.name, 'author', 'confirmed', o.id
         FROM (VALUES ('ab', 's1', 'first'), ('ab', 's2', 'second'), ('bc', 's2', 'survivor'),
                      ('bc', 's3', 'survivor'), ('ad', 's1', NULL), ('ad', 's4', NULL),
                      ('dc', 's4', NULL), ('dc', 's3', NULL)) signed(paper, scholar, organization)
         JOIN achievements a ON a.title = signed.paper JOIN scholars s ON s.name = signed.scholar
         LEFT JOIN organizations o ON o.canonical_name = signed.organization",
    )
    .execute(&pool)
    .await
    .unwrap();

    let state = AppState::new(pool, AppConfig::from_env().unwrap());
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    let app = app(state);
    let expected = json!([id(1), id(2), id(3)]);

    let mut failures = Vec::new();
    for (case, filters) in [
        ("parent topic", json!({"topic_ids": [id(0x300)]})),
        (
            "both child topics",
            json!({"topic_ids": [id(0x301), id(0x302)]}),
        ),
        (
            "surviving organization",
            json!({"organization_ids": [id(0x203)]}),
        ),
        (
            "intermediate organization",
            json!({"organization_ids": [id(0x202)]}),
        ),
        (
            "absorbed organization",
            json!({"organization_ids": [id(0x201)]}),
        ),
    ] {
        let (status, path) = shortest_path(&app, filters).await;
        if status != StatusCode::OK
            || path["ordered_scholar_ids"] != expected
            || path["display_graph"]["total_nodes"] != 3
            || path["display_graph"]["total_edges"] != 2
        {
            failures.push(format!("{case}: {status} {path}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    for filters in [
        json!({"topic_ids": [id(0x301)]}),
        json!({"organization_ids": [id(0x204)]}),
    ] {
        let (status, error) = shortest_path(&app, filters).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
        assert_eq!(error["code"], "ENDPOINT_OUTSIDE_SCOPE");
    }
}
