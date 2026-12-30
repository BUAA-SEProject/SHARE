//! Database-backed regressions for graph filters, rebuild windows, alerts and scale limits.
//! Each test owns a throwaway database on the `DATABASE_URL` server.

mod support;

use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use share_core::AppState;
use share_domain::{OutboxConsumer, outbox_events};
use share_storage::AppConfig;
use sqlx::PgPool;
use support::with_scratch_database;
use tower::ServiceExt;
use uuid::Uuid;

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

async fn get(app: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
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

/// SPEC 4.1 / 6.2, DI23 and the merge redirect required by AC58.
#[tokio::test]
async fn graph_filters_follow_topic_descendants_and_merged_organizations() {
    with_scratch_database(check_filters).await;
}

/// The summary counters once probed a materialized CTE per row, which took
/// seconds at this size and grew quadratically.
#[tokio::test]
async fn statistics_stay_within_the_timeout_for_ten_thousand_papers() {
    with_scratch_database(check_statistics_at_scale).await;
}

async fn with_setting(pool: &PgPool, name: &str, value: &str) -> PgPool {
    let options = pool
        .connect_options()
        .as_ref()
        .clone()
        .options([(name, value)]);
    PgPool::connect_with(options).await.unwrap()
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
    let limited = with_setting(&pool, "statement_timeout", "3s").await;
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

    let overview = get_json(
        &app,
        format!(
            "/api/v1/collaboration/overview?topic_id={}&org_id={}",
            id(0x300),
            id(0x201)
        ),
    )
    .await;
    assert_eq!(overview["eligible_scholar_count"], 3);
    assert_eq!(overview["displayed_edges"], 2);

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

/// AC33 / DI21: only graphs containing a changed edge wait for the projector.
#[tokio::test]
async fn graphs_with_changed_edges_answer_503_until_rebuilt() {
    with_scratch_database(check_rebuild_window).await;
}

async fn publish(
    pool: &PgPool,
    change: &str,
    kind: &str,
    event: &str,
    object: Uuid,
    payload: Value,
) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(change).execute(&mut *tx).await.unwrap();
    share_storage::publish_outbox_in_tx(
        &mut tx,
        share_storage::OutboxEventInput {
            object_kind: kind,
            object_public_id: object,
            object_version: 2,
            event_type: event,
            priority: outbox_events::PRIORITY_VISIBILITY_TIGHTEN,
            payload,
            consumers: &[OutboxConsumer::StatsProjector],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn check_rebuild_window(pool: PgPool) {
    use outbox_events::{event_type, object_kind};
    // 1-2-3 is the only path in 2020. 1 and 3 also share a paper from 2010,
    // and 5 is a lone author in 2020.
    sqlx::raw_sql(
        "INSERT INTO scholars (public_id, name, normalized_name, publication_status)
         SELECT ('00000000-0000-0000-0000-' || lpad(to_hex(i), 12, '0'))::uuid, 's' || i, 's' || i, 'published'
         FROM generate_series(1, 5) i;
         INSERT INTO achievements (public_id, type, title, normalized_title, statistical_year, publication_status)
         SELECT ('00000000-0000-0000-0000-000000000' || code)::uuid, 'paper', title, title, year::int, 'published'
         FROM (VALUES ('101', 'p12', '2020'), ('102', 'p23', '2020'), ('103', 'p13', '2010'),
                      ('104', 'lone', '2020'), ('105', 'p23-copy', '2020')) paper(code, title, year);
         INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
         SELECT a.id, s.id, s.name, 'author', 'confirmed'
         FROM (VALUES ('p12', 's1'), ('p12', 's2'), ('p23', 's2'), ('p23', 's3'), ('p13', 's1'), ('p13', 's3'),
                      ('lone', 's5'), ('p23-copy', 's3')) signed(paper, scholar)
         JOIN achievements a ON a.title = signed.paper JOIN scholars s ON s.name = signed.scholar",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
    let tick = || async { share_mod_stats::run_projector_tick(&state).await.unwrap() };
    tick().await;
    let app = app(state.clone());
    let only_2020 = json!({"year_from": 2020, "year_to": 2020});
    let only_2010 = json!({"year_from": 2010, "year_to": 2010});
    let via_2 = json!([id(1), id(2), id(3)]);
    let (status, path) = shortest_path(&app, only_2020.clone()).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["ordered_scholar_ids"], via_2);
    let snapshot = path["snapshot_id"].clone();

    // Taking down a paper without collaborators changes no edge.
    publish(
        &pool,
        "UPDATE achievements SET publication_status = 'hidden' WHERE title = 'lone'",
        object_kind::ACHIEVEMENT,
        event_type::ACHIEVEMENT_HIDDEN,
        id(0x104),
        json!({"data_scope": "real"}),
    )
    .await;
    let (status, path) = shortest_path(&app, only_2020.clone()).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    tick().await;

    // Merging p23 into its copy moves the 2-3 evidence, which the projection
    // does not hold yet. Reporting "no path" here would be wrong.
    publish(
        &pool,
        "INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
         SELECT a.id, s.id, s.name, 'author', 'confirmed' FROM achievements a, scholars s
         WHERE a.title = 'p23-copy' AND s.name = 's2';
         UPDATE achievements SET publication_status = 'merged',
                merged_into_id = (SELECT id FROM achievements WHERE title = 'p23-copy')
         WHERE title = 'p23'",
        object_kind::ACHIEVEMENT,
        event_type::ACHIEVEMENT_MERGED,
        id(0x102),
        json!({"survivor_id": id(0x105), "absorbed_ids": [id(0x102)]}),
    )
    .await;
    let (status, error) = shortest_path(&app, only_2020.clone()).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{error}");
    assert_eq!(error["code"], "VIEW_REBUILDING");
    let (status, path) = shortest_path(&app, only_2010.clone()).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["hops"], 1);
    tick().await;
    let (status, path) = shortest_path(&app, only_2020.clone()).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["ordered_scholar_ids"], via_2);

    // Hiding a scholar affects the graphs that contain their edges.
    publish(
        &pool,
        "UPDATE scholars SET publication_status = 'hidden' WHERE name = 's2'",
        object_kind::SCHOLAR,
        event_type::SCHOLAR_HIDDEN,
        id(2),
        json!({"data_scope": "real"}),
    )
    .await;
    let graph = json!({"graph_query": only_2020});
    let (status, error) = post(&app, "/api/v1/collaboration/graph", graph).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{error}");
    assert_eq!(error["code"], "VIEW_REBUILDING");
    let (status, path) = shortest_path(&app, only_2010).await;
    assert_eq!(status, StatusCode::OK, "{path}");

    // An issued snapshot stays readable and drops what is no longer public (DI23).
    let mut issued = only_2020.clone();
    issued["data_version"] = snapshot;
    let (status, path) = shortest_path(&app, issued).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["found"], false);
    tick().await;
    let (status, path) = shortest_path(&app, only_2020).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["found"], false);
}

/// The M1 walkthrough projects right after an import, before autovacuum has
/// collected planner statistics.
#[tokio::test]
async fn projection_is_fast_right_after_an_import() {
    with_scratch_database(check_fresh_import).await;
}

async fn check_fresh_import(pool: PgPool) {
    sqlx::raw_sql(
        "ALTER TABLE achievements SET (autovacuum_enabled = false);
         ALTER TABLE contributions SET (autovacuum_enabled = false);
         ALTER TABLE scholars SET (autovacuum_enabled = false);
         ALTER TABLE organizations SET (autovacuum_enabled = false);
         ALTER TABLE topics SET (autovacuum_enabled = false);
         ALTER TABLE achievement_organizations SET (autovacuum_enabled = false);
         ALTER TABLE achievement_classifications SET (autovacuum_enabled = false);",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::new(
        with_setting(&pool, "statement_timeout", "5s").await,
        AppConfig::from_env().unwrap(),
    );
    // The worker usually starts on the empty database first.
    share_mod_stats::run_projector_tick(&state).await.unwrap();

    sqlx::raw_sql(
        "INSERT INTO organizations (canonical_name, normalized_name)
         SELECT 'o' || i, 'o' || i FROM generate_series(1, 100) i;
         INSERT INTO topics (system, system_version, code, name)
         SELECT 'topic', 'topic-v1', 't' || i, 't' || i FROM generate_series(1, 20) i;
         INSERT INTO scholars (name, normalized_name, publication_status)
         SELECT 's' || i, 's' || i, 'published' FROM generate_series(1, 2000) i;
         INSERT INTO achievements (type, title, normalized_title, statistical_year, keywords, publication_status)
         SELECT 'paper', 'p' || i, 'p' || i, 2000 + i % 20, ARRAY['k' || i % 50], 'published'
         FROM generate_series(1, 4000) i;
         INSERT INTO achievement_organizations
             (achievement_id, organization_id, raw_organization_name, role_code, confirmed)
         SELECT id, 1 + id % 100, 'o', 'affiliation', true FROM achievements;
         INSERT INTO achievement_classifications (achievement_id, topic_id)
         SELECT id, 1 + id % 20 FROM achievements;
         INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
         SELECT a.id, 1 + (a.id * 7 + author * 13) % 2000, 'x', 'author', 'confirmed'
         FROM achievements a CROSS JOIN generate_series(1, 3) author",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    share_storage::publish_outbox_in_tx(
        &mut tx,
        share_storage::OutboxEventInput {
            object_kind: outbox_events::object_kind::ACHIEVEMENT,
            object_public_id: id(1),
            object_version: 1,
            event_type: outbox_events::event_type::ACHIEVEMENT_UPSERTED,
            priority: outbox_events::PRIORITY_NORMAL,
            payload: json!({"data_scope": "real"}),
            consumers: &[OutboxConsumer::StatsProjector],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        share_mod_stats::run_projector_tick(&state).await.unwrap(),
        1
    );
    let graph = json!({"graph_query": {"year_from": 2005, "year_to": 2005}});
    let (status, graph) = post(&app(state.clone()), "/api/v1/collaboration/graph", graph).await;
    assert_eq!(status, StatusCode::OK, "{graph}");
    // 200 papers; papers 2,000 apart share all three authors.
    assert_eq!(graph["total_edges"], 300);
    state.pool.close().await;
}

/// AC28 through the public interface.
#[tokio::test]
async fn equal_paths_resolve_by_id_and_filters_can_disconnect_them() {
    with_scratch_database(check_equal_paths).await;
}

async fn check_equal_paths(pool: PgPool) {
    // 1-2-3 and 1-4-3 are equally long. The papers that reach 3 are from 2010,
    // and 3 also has a paper of their own in 2020.
    sqlx::raw_sql(
        "INSERT INTO scholars (public_id, name, normalized_name, publication_status)
         SELECT ('00000000-0000-0000-0000-' || lpad(to_hex(i), 12, '0'))::uuid, 's' || i, 's' || i, 'published'
         FROM generate_series(1, 4) i;
         INSERT INTO achievements (public_id, type, title, normalized_title, statistical_year, publication_status)
         SELECT ('00000000-0000-0000-0000-000000000' || code)::uuid, 'paper', title, title, year::int, 'published'
         FROM (VALUES ('101', 'p14', '2020'), ('102', 'p43', '2010'), ('103', 'p12', '2020'),
                      ('104', 'p23', '2010'), ('105', 'lone', '2020')) paper(code, title, year);
         INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
         SELECT a.id, s.id, s.name, 'author', 'confirmed'
         FROM (VALUES ('p14', 's1'), ('p14', 's4'), ('p43', 's4'), ('p43', 's3'), ('p12', 's1'),
                      ('p12', 's2'), ('p23', 's2'), ('p23', 's3'), ('lone', 's3')) signed(paper, scholar)
         JOIN achievements a ON a.title = signed.paper JOIN scholars s ON s.name = signed.scholar",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::new(pool, AppConfig::from_env().unwrap());
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    let app = app(state);

    let (status, path) = shortest_path(&app, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["ordered_scholar_ids"], json!([id(1), id(2), id(3)]));
    assert_eq!(path["hops"], 2);
    for (source, target, paper) in [(1, 2, 0x103), (2, 3, 0x104)] {
        let uri = format!(
            "/api/v1/collaboration/edges/{}/{}/evidence?data_version={}",
            id(source),
            id(target),
            path["data_version"]
        );
        let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let evidence: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(evidence["total"], 1, "{evidence}");
        assert_eq!(evidence["items"][0]["id"], json!(id(paper)));
    }

    let only_2020 = json!({"year_from": 2020, "year_to": 2020});
    let (status, path) = shortest_path(&app, only_2020).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["found"], false);
    assert_eq!(path["ordered_scholar_ids"], json!([]));

    let to_self = json!({
        "source_scholar_id": id(1), "target_scholar_id": id(1), "graph_query": {}
    });
    let (status, path) = post(&app, "/api/v1/collaboration/shortest-path", to_self).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["found"], true);
    assert_eq!(path["hops"], 0);
    assert_eq!(path["ordered_scholar_ids"], json!([id(1)]));
}

/// AC29 through the public interface.
#[tokio::test]
async fn oversized_graphs_are_rejected_instead_of_truncated() {
    with_scratch_database(check_graph_limits).await;
}

async fn check_graph_limits(pool: PgPool) {
    // 633 authors on one paper make 200,028 edges. The other year has 5,001 authors.
    sqlx::raw_sql(
        "INSERT INTO scholars (public_id, name, normalized_name, publication_status)
         SELECT ('00000000-0000-0000-0000-' || lpad(to_hex(i), 12, '0'))::uuid, 's' || i, 's' || i, 'published'
         FROM generate_series(1, 5001) i;
         INSERT INTO achievements (type, title, normalized_title, statistical_year, publication_status)
         VALUES ('paper', 'edges', 'edges', 2020, 'published');
         INSERT INTO achievements (type, title, normalized_title, statistical_year, publication_status)
         SELECT 'paper', 'node' || i, 'node' || i, 2010, 'published' FROM generate_series(1, 5001) i;
         INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
         SELECT a.id, s.id, s.name, 'author', 'confirmed'
         FROM scholars s JOIN achievements a ON a.title = 'node' || s.id
         UNION ALL
         SELECT a.id, s.id, s.name, 'author', 'confirmed'
         FROM scholars s JOIN achievements a ON a.title = 'edges' WHERE s.id <= 633",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::new(pool, AppConfig::from_env().unwrap());
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    let app = app(state);
    let overview = get_json(&app, "/api/v1/collaboration/overview".into()).await;
    assert_eq!(overview["eligible_scholar_count"], 5001);
    assert_eq!(overview["real_count"], 1);
    assert!(
        overview["displayed_nodes"]
            .as_u64()
            .is_some_and(|n| (2..=240).contains(&n))
    );
    let solo = get_json(&app, "/api/v1/collaboration/overview?year_to=2010".into()).await;
    assert_eq!(solo["eligible_scholar_count"], 5001);
    assert_eq!(solo["nodes"], json!([]));
    assert_eq!(solo["edges"], json!([]));
    for year in [2010, 2020] {
        let filters = json!({"year_from": year, "year_to": year});
        for (status, error) in [
            shortest_path(&app, filters.clone()).await,
            post(
                &app,
                "/api/v1/collaboration/graph",
                json!({"graph_query": filters}),
            )
            .await,
        ] {
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{year}: {error}");
            assert_eq!(error["code"], "RANGE_TOO_LARGE");
        }
    }
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    fn take(&self) -> Vec<Value> {
        let bytes = std::mem::take(&mut *self.0.lock().unwrap());
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect()
    }

    fn take_alerts(&self) -> Vec<Value> {
        let mut entries = self.take();
        entries.retain(is_overdue_alert);
        entries
    }
}

fn is_overdue_alert(entry: &Value) -> bool {
    entry["fields"]["alert"] == "stats_rebuild_overdue"
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// AC33: a takedown that is not rebuilt within 60 seconds raises an alert.
#[tokio::test]
async fn overdue_rebuilds_raise_an_alert() {
    let (log, _guard) = capture_log();
    with_scratch_database(move |pool| check_alerts(pool, log)).await;
}

fn capture_log() -> (Log, tracing::subscriber::DefaultGuard) {
    let log = Log::default();
    let writer = log.clone();
    let guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .json()
            .with_writer(move || writer.clone())
            .finish(),
    );
    (log, guard)
}

async fn insert_shared_paper(pool: &PgPool) {
    sqlx::raw_sql(
        "INSERT INTO achievements (public_id, type, title, normalized_title, statistical_year, publication_status)
         VALUES ('00000000-0000-0000-0000-000000000101', 'paper', 'p', 'p', 2020, 'published');
         INSERT INTO scholars (name, normalized_name, publication_status)
         VALUES ('s1', 's1', 'published'), ('s2', 's2', 'published');
         INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
         SELECT a.id, s.id, s.name, 'author', 'confirmed' FROM achievements a, scholars s",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn hide_shared_paper(pool: &PgPool) {
    publish(
        pool,
        "UPDATE achievements SET publication_status = 'hidden'",
        outbox_events::object_kind::ACHIEVEMENT,
        outbox_events::event_type::ACHIEVEMENT_HIDDEN,
        id(0x101),
        json!({"data_scope": "real"}),
    )
    .await;
}

async fn age_events(pool: &PgPool) {
    sqlx::query("UPDATE outbox_events SET created_at = created_at - interval '90 seconds'")
        .execute(pool)
        .await
        .unwrap();
}

async fn check_alerts(pool: PgPool, log: Log) {
    insert_shared_paper(&pool).await;
    let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    let app = app(state.clone());
    let query = || {
        let body = json!({"statistics_query": {"statistic": "institution_ranking"}});
        post(&app, "/api/v1/statistics/query", body)
    };

    hide_shared_paper(&pool).await;
    assert_eq!(query().await.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(log.take_alerts(), Vec::<Value>::new());

    // Readers raise the alert even while the projector is not running.
    age_events(&pool).await;
    assert_eq!(query().await.0, StatusCode::SERVICE_UNAVAILABLE);
    let alerts = log.take_alerts();
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0]["level"], "ERROR");
    assert!(alerts[0]["fields"]["waited_seconds"].as_f64().unwrap() >= 90.0);

    // A delivery nobody will retry keeps the view closed, so it must keep alerting.
    set_delivery_status(&pool, "dead").await;
    assert_eq!(query().await.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(log.take_alerts().len(), 1);
    set_delivery_status(&pool, "pending").await;

    // The projector reports the late recovery once, then stays quiet.
    assert_eq!(
        share_mod_stats::run_projector_tick(&state).await.unwrap(),
        1
    );
    assert_eq!(log.take_alerts().len(), 1);
    assert_eq!(query().await.0, StatusCode::OK);

    // Events projected before acknowledgements existed only left a receipt.
    set_delivery_status(&pool, "pending").await;
    sqlx::query(
        "INSERT INTO stat_summary_meta (summary_key, data_scope, data_version)
         SELECT 'stats:event:' || id, 'mixed', 1 FROM outbox_events",
    )
    .execute(&pool)
    .await
    .unwrap();
    let graph = json!({"graph_query": {}});
    let (status, graph) = post(&app, "/api/v1/collaboration/graph", graph).await;
    assert_eq!(status, StatusCode::OK, "{graph}");
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    assert_eq!(log.take_alerts(), Vec::<Value>::new());
}

async fn set_delivery_status(pool: &PgPool, status: &str) {
    sqlx::query("UPDATE outbox_consumer_deliveries SET status = $1")
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
}

/// Planner statistics only speed a rebuild up, so failing to collect them must
/// neither keep a view closed nor silence the overdue alert.
#[tokio::test]
async fn rebuilds_continue_without_fresh_planner_statistics() {
    let (log, _guard) = capture_log();
    with_scratch_database(move |pool| check_failed_analyze(pool, log)).await;
}

async fn check_failed_analyze(pool: PgPool, log: Log) {
    insert_shared_paper(&pool).await;
    let impatient = with_setting(&pool, "lock_timeout", "100ms").await;
    let state = AppState::new(impatient.clone(), AppConfig::from_env().unwrap());
    hide_shared_paper(&pool).await;
    age_events(&pool).await;
    log.take();

    // Maintenance such as VACUUM holds this lock, which ANALYZE needs on a full rebuild and the rebuild itself does not.
    let mut maintenance = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE topics IN SHARE UPDATE EXCLUSIVE MODE")
        .execute(&mut *maintenance)
        .await
        .unwrap();
    let projected = share_mod_stats::run_projector_tick(&state).await;
    maintenance.rollback().await.unwrap();

    let entries = log.take();
    assert_eq!(projected.unwrap(), 1, "{entries:?}");
    let warnings: Vec<_> = entries.iter().filter(|e| e["level"] == "WARN").collect();
    assert_eq!(warnings.len(), 1, "{entries:?}");
    let error = warnings[0]["fields"]["error"].as_str().unwrap();
    assert!(error.contains("lock timeout"), "{error}");
    assert_eq!(entries.iter().filter(|e| is_overdue_alert(e)).count(), 1);
    let body = json!({"statistics_query": {"statistic": "institution_ranking"}});
    let (status, result) = post(&app(state), "/api/v1/statistics/query", body).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["total_achievements"], 0);
    impatient.close().await;
}

/// Keywords hold at most 100 characters, but only the projection table enforces it.
#[tokio::test]
async fn oversized_keywords_do_not_stop_the_rebuild() {
    with_scratch_database(check_oversized_keywords).await;
}

async fn check_oversized_keywords(pool: PgPool) {
    sqlx::raw_sql(
        "INSERT INTO achievements (type, title, normalized_title, statistical_year, keywords, publication_status)
         VALUES ('paper', 'p1', 'p1', 2020, ARRAY[repeat('词', 101), repeat('词', 100)], 'published'),
                ('paper', 'p2', 'p2', 2020, ARRAY[repeat('x', 101)], 'published')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::new(pool, AppConfig::from_env().unwrap());
    let app = app(state.clone());
    let query = || {
        let body = json!({"statistics_query": {"statistic": "keyword_trend"}});
        post(&app, "/api/v1/statistics/query", body)
    };
    // Counted from the papers themselves first, then from the projection.
    for projected in [false, true] {
        if projected {
            share_mod_stats::run_projector_tick(&state).await.unwrap();
        }
        let (status, result) = query().await;
        assert_eq!(status, StatusCode::OK, "{result}");
        assert_eq!(result["rows"].as_array().unwrap().len(), 1, "{result}");
        assert_eq!(result["rows"][0]["keyword"], "词".repeat(100));
        assert_eq!(result["rows"][0]["keyword_coverage"], 0.5);
        assert_eq!(result["keyword_coverage"], 0.5);
    }
}

#[tokio::test]
async fn only_official_awards_and_granted_patents_are_counted() {
    with_scratch_database(check_official_results).await;
}

async fn check_official_results(pool: PgPool) {
    sqlx::raw_sql(
        r#"INSERT INTO achievements
             (type, title, normalized_title, statistical_year, type_details, publication_status)
           VALUES ('award', 'a1', 'a1', 2020, '{"release_status":"official"}', 'published'),
                  ('award', 'a2', 'a2', 2020, '{"release_status":"publicized"}', 'published'),
                  ('award', 'a3', 'a3', 2020, '{"release_status":"nominated"}', 'published'),
                  ('award', 'a4', 'a4', 2020, '{"release_status":"accepted"}', 'published'),
                  ('award', 'a5', 'a5', 2020, '{"release_status":"unknown"}', 'published'),
                  ('award', 'a6', 'a6', 2020, '{}', 'published'),
                  ('patent', 'p1', 'p1', 2020, '{"granted_on":"2020-01-01"}', 'published'),
                  ('patent', 'p2', 'p2', 2020, '{"granted_on":null}', 'published'),
                  ('patent', 'p3', 'p3', 2020, '{}', 'published');
           INSERT INTO organizations (canonical_name, normalized_name) VALUES ('org', 'org');
           INSERT INTO achievement_organizations (achievement_id, organization_id, raw_organization_name, role_code, confirmed)
           SELECT a.id, o.id, 'org',
                  CASE a.type WHEN 'award' THEN 'completing_organization' ELSE 'rightsholder' END, true
           FROM achievements a CROSS JOIN organizations o"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::new(pool, AppConfig::from_env().unwrap());
    let app = app(state.clone());
    // Counted from the records themselves first, then from the projection.
    for projected in [false, true] {
        if projected {
            share_mod_stats::run_projector_tick(&state).await.unwrap();
        }
        for kind in ["award", "patent"] {
            let body =
                json!({"statistics_query": {"statistic": "institution_ranking", "type": kind}});
            let (status, result) = post(&app, "/api/v1/statistics/query", body).await;
            assert_eq!(status, StatusCode::OK, "{result}");
            assert_eq!(result["total_achievements"], 1, "{kind}: {result}");
            assert_eq!(result["rows"][0]["count"], 1, "{kind}: {result}");
        }
    }
}

#[tokio::test]
async fn hybrid_papers_follow_identity_changes_without_refreshing_yearly_stats() {
    with_scratch_database(check_hybrid_papers).await;
}

async fn check_hybrid_papers(pool: PgPool) {
    use outbox_events::{event_type, object_kind};
    sqlx::raw_sql(
        "INSERT INTO scholars (public_id, name, normalized_name, publication_status)
         SELECT ('00000000-0000-0000-0000-' || lpad(to_hex(i),12,'0'))::uuid, 's'||i, 's'||i, 'published'
         FROM generate_series(1,51) i;
         INSERT INTO achievements (public_id,type,title,normalized_title,statistical_year,publication_status,keywords)
         VALUES ('00000000-0000-0000-0000-000000000101','paper','p50','p50',2020,'published',ARRAY['k']),
                ('00000000-0000-0000-0000-000000000102','paper','p51','p51',2021,'published',ARRAY['k']);
         INSERT INTO contributions (achievement_id,scholar_id,raw_name,role_code,status)
         SELECT a.id,s.id,s.name,'author','confirmed' FROM achievements a CROSS JOIN scholars s
         WHERE a.title='p51' OR s.name<>'s51'",
    ).execute(&pool).await.unwrap();
    let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
    let app = app(state.clone());
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    let counts = || {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT (SELECT count(*) FROM coauthor_edge_evidences),
                (SELECT count(*) FROM coauthor_large_paper_authors)",
        )
        .fetch_one(&pool)
    };
    assert_eq!(counts().await.unwrap(), (1225, 51));
    let meta = || {
        sqlx::query_as::<_, (i64, i64, String)>(
            "SELECT graph_version, data_version, generated_at::text FROM stat_summary_meta
         WHERE summary_key='stats:real'",
        )
        .fetch_one(&pool)
    };
    let (graph_version, data_version, generated) = meta().await.unwrap();
    for (filters, nodes, papers) in [
        (json!({"year_to":2020}), 50, vec![id(0x101)]),
        (json!({"year_from":2021}), 51, vec![id(0x102)]),
        (json!({}), 51, vec![id(0x101), id(0x102)]),
    ] {
        let (status, graph) = post(
            &app,
            "/api/v1/collaboration/graph",
            json!({"graph_query":filters}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{graph}");
        assert_eq!(graph["total_nodes"], nodes);
        assert_eq!(graph["total_edges"], nodes * (nodes - 1) / 2);
        let (status, path) = shortest_path(&app, filters).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(path["ordered_scholar_ids"], json!([id(1), id(3)]));
        assert_eq!(path["edges"][0]["evidence_total"], papers.len());
        let evidence = get_json(
            &app,
            format!(
                "/api/v1/collaboration/edges/{}/{}/evidence?data_version={}",
                id(3),
                id(1),
                path["data_version"]
            ),
        )
        .await;
        let items = evidence["items"].as_array().unwrap();
        let ids: Vec<_> = items.iter().map(|w| w["id"].clone()).collect();
        assert_eq!(json!(ids), json!(papers));
    }
    let local = get_json(
        &app,
        format!("/api/v1/collaboration/scholars/{}?limit=100", id(1)),
    )
    .await;
    assert_eq!(local["collaborators"].as_array().unwrap().len(), 50);
    assert_eq!(local["collaborators"][0]["collaboration_count"], 2);
    assert_eq!(local["real_count"], 2);
    assert_eq!(local["edges"].as_array().unwrap().len(), 1275);
    let evidence = get_json(
        &app,
        format!(
            "/api/v1/collaboration/edges/{}/{}/evidence?data_version={}",
            id(2),
            id(3),
            local["data_version"]
        ),
    )
    .await;
    assert_eq!(evidence["items"][0]["id"], json!(id(0x101)));
    assert_eq!(evidence["items"][1]["id"], json!(id(0x102)));
    let direct = json!({"from_scholar_id":id(51),"to_scholar_id":id(1)});
    let (status, path) = post(&app, "/api/v1/collaboration/path-direct", direct).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(
        path["path_edges"][0]["evidence"][0]["achievement_id"],
        json!(id(0x102))
    );

    // 任何一次年度表重写都会使投影事务失败。
    sqlx::raw_sql(
        "ALTER TABLE stat_org_yearly ADD CHECK (false) NOT VALID;
        ALTER TABLE stat_topic_yearly ADD CHECK (false) NOT VALID;
        ALTER TABLE stat_keyword_yearly ADD CHECK (false) NOT VALID;",
    )
    .execute(&pool)
    .await
    .unwrap();
    let stats = json!({"statistics_query":{"statistic":"institution_ranking"}});
    let annual = post(&app, "/api/v1/statistics/query", stats.clone()).await;
    assert_eq!(annual.0, StatusCode::OK, "{}", annual.1);
    publish(
        &pool,
        "INSERT INTO contributions (achievement_id,scholar_id,raw_name,role_code,status)
         SELECT a.id,s.id,s.name,'author','confirmed' FROM achievements a CROSS JOIN scholars s
         WHERE a.title='p50' AND s.name='s51'",
        object_kind::ACHIEVEMENT,
        event_type::ACHIEVEMENT_UPSERTED,
        id(0x101),
        json!({"change_kind":"contribution_link","achievement_type":"paper"}),
    )
    .await;
    assert_eq!(
        post(&app, "/api/v1/statistics/query", stats.clone()).await,
        annual
    );
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    assert_eq!(counts().await.unwrap(), (0, 102));
    assert_eq!(
        meta().await.unwrap(),
        (graph_version + 1, data_version, generated.clone())
    );
    // 合并后两篇都降到 50 人，旧作者已没有署名。
    publish(
        &pool,
        "DELETE FROM contributions WHERE raw_name='s51';
         UPDATE scholars SET publication_status='merged', merged_into_id=(SELECT id FROM scholars WHERE name='s1')
         WHERE name='s51'",
        object_kind::SCHOLAR,
        event_type::SCHOLAR_MERGED,
        id(1),
        json!({"survivor_id":id(1),"absorbed_ids":[id(51)]}),
    ).await;
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    assert_eq!(counts().await.unwrap(), (2450, 0));
    assert_eq!(
        meta().await.unwrap(),
        (graph_version + 2, data_version, generated)
    );
    assert_eq!(post(&app, "/api/v1/statistics/query", stats).await, annual);
    let local = get_json(
        &app,
        format!("/api/v1/collaboration/scholars/{}?limit=100", id(1)),
    )
    .await;
    assert_eq!(local["stats_version"], graph_version + 2);
    assert_eq!(local["collaborators"].as_array().unwrap().len(), 49);
}

async fn get_json(app: &axum::Router, uri: String) -> Value {
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn overview_reuses_live_snapshots_and_blocks_hidden_papers_until_rebuilt() {
    with_scratch_database(|pool| async move {
        insert_shared_paper(&pool).await;
        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let app = app(state.clone());
        let url = "/api/v1/collaboration/overview";
        let (first, concurrent) =
            tokio::join!(get_json(&app, url.into()), get_json(&app, url.into()));
        assert_eq!(first["displayed_edges"], 1);
        assert_eq!(first["snapshot_id"], concurrent["snapshot_id"]);
        assert_eq!(first, get_json(&app, url.into()).await);

        hide_shared_paper(&pool).await;
        let request = Request::builder().uri(url).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
            "VIEW_REBUILDING"
        );

        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let rebuilt = get_json(&app, url.into()).await;
        assert_ne!(first["snapshot_id"], rebuilt["snapshot_id"]);
        assert_eq!(rebuilt["eligible_scholar_count"], 0);
        assert_eq!(rebuilt["edges"], json!([]));
    })
    .await;
}

#[tokio::test]
async fn induced_neighborhood_and_overview_share_edge_evidence_only() {
    with_scratch_database(check_evidence_networks).await;
}

async fn check_evidence_networks(pool: PgPool) {
    // 中心学者编号大于两个合作者。另有一对合作者和一位独著学者。
    sqlx::raw_sql(
        "INSERT INTO scholars (public_id, name, normalized_name, publication_status)
         SELECT ('00000000-0000-0000-0000-' || lpad(to_hex(i),12,'0'))::uuid, 's'||i, 's'||i, 'published'
         FROM generate_series(1,6) i ORDER BY i DESC;
         INSERT INTO organizations (public_id, canonical_name, normalized_name)
         VALUES ('00000000-0000-0000-0000-000000000201', '甲大学', '甲大学');
         INSERT INTO achievements (public_id, type, title, normalized_title, statistical_year, publication_status)
         SELECT ('00000000-0000-0000-0000-000000000' || code)::uuid, 'paper', title, title, yr, 'published'
         FROM (VALUES ('101','ab',2024), ('102','ac',2024), ('103','bc',2024),
                      ('104','ab-old',2023), ('105','de',2024), ('106','f',2024)) p(code,title,yr);
         INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status, affiliation_org_id)
         SELECT a.id, s.id, s.name, 'author', 'confirmed', CASE WHEN a.title IN ('ab','ac') THEN o.id END
         FROM (VALUES ('ab',3),('ab',1),('ab',1),('ac',3),('ac',2),('bc',1),('bc',2),('ab-old',3),
                      ('ab-old',1),('de',4),('de',5),('f',6)) t(title,n)
         JOIN achievements a ON a.title=t.title JOIN scholars s ON s.name='s'||t.n
         CROSS JOIN organizations o",
    ).execute(&pool).await.unwrap();
    let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    let app = app(state.clone());
    let [a, b, c] = [3, 1, 2].map(id);
    let ego_url = format!("/api/v1/collaboration/scholars/{a}");
    let overview_url = "/api/v1/collaboration/overview";
    let ego = get_json(&app, ego_url.clone()).await;
    assert_eq!(ego["real_count"], 4);
    assert_eq!(ego["collaborators"][0]["collaboration_count"], 2);
    assert_eq!(
        ego["edges"],
        json!([
            {"source_id": b, "target_id": c, "weight": 1},
            {"source_id": b, "target_id": a, "weight": 2},
            {"source_id": c, "target_id": a, "weight": 1}
        ])
    );
    let scoped = get_json(&app, format!("{ego_url}?org_id={}", id(0x201))).await;
    assert_eq!(scoped["collaborators"][0]["collaboration_count"], 1);
    assert_eq!(scoped["edges"][1]["weight"], 1);
    assert_eq!(scoped["real_count"], 3);

    let overview = get_json(&app, overview_url.into()).await;
    let affiliated = get_json(&app, format!("{overview_url}?org_id={}", id(0x201))).await;
    assert_eq!(affiliated["eligible_scholar_count"], 3);
    assert_eq!(affiliated["edges"], ego["edges"]);
    for node in affiliated["nodes"].as_array().unwrap() {
        assert_eq!(
            node["paper_count"],
            if node["id"] == json!(c) { 2 } else { 3 }
        );
    }
    assert_eq!(overview["selection"], "representative_clusters");
    assert_eq!(overview["eligible_scholar_count"], 6);
    assert_eq!(overview["displayed_nodes"], 5);
    assert_eq!(overview["displayed_edges"], 4);
    assert_eq!(overview["real_count"], 5);
    for node in overview["nodes"].as_array().unwrap() {
        let degree = overview["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["source_id"] == node["id"] || e["target_id"] == node["id"])
            .count();
        assert!(degree > 0);
        assert_eq!(node["degree"], degree);
        if node["id"] == json!(a) {
            assert_eq!(node["affiliation"], "甲大学");
            assert_eq!(node["paper_count"], 3);
        }
    }
    for result in [&ego, &overview, &scoped] {
        let version = result["data_version"].as_i64().unwrap();
        assert_eq!(result["snapshot_id"], version.to_string());
        let evidence = get_json(
            &app,
            format!("/api/v1/collaboration/edges/{c}/{b}/evidence?data_version={version}"),
        )
        .await;
        assert_eq!(evidence["total"], 1);
        assert_eq!(evidence["items"][0]["id"], json!(id(0x103)));
    }
    for result in [&ego, &overview] {
        let query = json!({"data_version":result["snapshot_id"]});
        for (url, body) in [
            ("graph", json!({"graph_query":query})),
            (
                "shortest-path",
                json!({"source_scholar_id":b, "target_scholar_id":c, "graph_query":query}),
            ),
        ] {
            let (status, error) = post(&app, &format!("/api/v1/collaboration/{url}"), body).await;
            assert_eq!(status, StatusCode::CONFLICT, "{error}");
            assert_eq!(error["code"], "QUERY_CHANGED");
        }
    }

    publish(
        &pool,
        "UPDATE achievements SET publication_status='hidden' WHERE title='bc'",
        outbox_events::object_kind::ACHIEVEMENT,
        outbox_events::event_type::ACHIEVEMENT_HIDDEN,
        id(0x103),
        json!({"data_scope":"real","affected_years":[2024]}),
    )
    .await;
    for url in [ego_url.as_str(), overview_url] {
        let response = app
            .clone()
            .oneshot(Request::builder().uri(url).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
            "VIEW_REBUILDING"
        );
        let prior = get_json(&app, format!("{url}?year_to=2023")).await;
        assert_eq!(prior["real_count"], 1);
    }
    let unrelated = get_json(&app, format!("/api/v1/collaboration/scholars/{}", id(4))).await;
    assert_eq!(unrelated["real_count"], 1);
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    let rebuilt = get_json(&app, ego_url).await;
    assert_eq!(rebuilt["edges"].as_array().unwrap().len(), 2);
}

const TEAMS: &str = "/api/v1/collaboration/teams";

async fn team_fixture(pool: &PgPool) -> AppState {
    // 四个五人团队。前两队另有两篇共同论文，团队排序和带头人均按公开编号决胜。
    sqlx::raw_sql(
        "INSERT INTO scholars(public_id,name,normalized_name,publication_status)
         SELECT ('00000000-0000-0000-0000-'||lpad(to_hex(i),12,'0'))::uuid,
                'Member'||i,'member'||i,'published' FROM generate_series(1,20) i ORDER BY i;
         INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学');
         INSERT INTO topics(system,system_version,code,name) VALUES ('topic','topic-v1','01','工程');
         INSERT INTO achievements(public_id,type,title,normalized_title,statistical_year,publication_status)
         SELECT ('00000000-0000-0000-0000-'||lpad(to_hex(i+256),12,'0'))::uuid,
                'paper','p'||i,'p'||i,2024,'published' FROM generate_series(1,42) i ORDER BY i;
         INSERT INTO achievement_classifications(achievement_id,topic_id)
         SELECT a.id,t.id FROM achievements a CROSS JOIN topics t;
         INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,status,affiliation_org_id)
         SELECT a.id,s.id,s.name,'author','confirmed',o.id
         FROM achievements a CROSS JOIN scholars s CROSS JOIN organizations o
         WHERE (a.id-1)/10=(s.id-1)/5 OR (a.id>40 AND s.id<=10)"
    ).execute(pool).await.unwrap();
    let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
    share_mod_stats::run_projector_tick(&state).await.unwrap();
    state
}

async fn team_error(app: &axum::Router, url: &str, status: StatusCode, code: &str) {
    let request = Request::builder().uri(url).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), status, "{url}");
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
        code
    );
}

async fn hide_bridge(pool: &PgPool) {
    publish(
        pool,
        "UPDATE achievements SET publication_status='hidden' WHERE title='p42'",
        outbox_events::object_kind::ACHIEVEMENT,
        outbox_events::event_type::ACHIEVEMENT_HIDDEN,
        id(256 + 42),
        json!({"data_scope":"real","affected_years":[2024]}),
    )
    .await;
}

#[tokio::test]
async fn team_granularity_and_search_reuse_the_complete_slice() {
    with_scratch_database(|pool| async move {
        let app = app(team_fixture(&pool).await);
        for mode in ["coarse", "standard", "fine"] {
            let url = format!("{TEAMS}?granularity={mode}&max_teams=1");
            let first = get_json(&app, url.clone()).await;
            assert_eq!(first["source"], "realtime");
            assert_eq!(first["granularity"], mode);
            assert_eq!(first["total_teams"], 4);
            assert_eq!(first["displayed_teams"], 1);
            assert_eq!(first["eligible_scholar_count"], 20);
            assert_eq!(first["covered_scholar_count"], 20);
            assert_eq!(first["real_count"], 42);
            assert_eq!(
                first["size_histogram"],
                json!([
                    {"min_size":2,"team_count":4,"scholar_count":20},
                    {"min_size":5,"team_count":4,"scholar_count":20},
                    {"min_size":10,"team_count":0,"scholar_count":0},
                    {"min_size":20,"team_count":0,"scholar_count":0}
                ])
            );
            assert_eq!(first["edges"], json!([]));
            assert!(first["matched_team_ids"].is_null());
            let found = get_json(&app, format!("{url}&q=%20mEmBeR10%20")).await;
            assert_eq!(found["snapshot_id"], first["snapshot_id"]);
            assert_eq!(found["matched_team_ids"], json!([id(6)]));
            assert_eq!(found["displayed_teams"], 2);
            assert_eq!(found["displayed_edges"], 1);
            assert_eq!(found["edges"][0]["weight"], 2);
            assert!(found["edges"][0].get("paper_ids").is_none());
            let team = &found["teams"][1];
            assert_eq!(team["team_id"], json!(id(6)));
            assert_eq!(team["primary_org"]["name"], "甲大学");
            assert_eq!(team["primary_topic"]["name"], "工程");
            assert!(team["x"].as_f64().unwrap().abs() <= 1.75);
            assert!(team["y"].as_f64().unwrap().abs() <= 1.);
            assert!(
                team["leaders"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|l| l["name"] != "Member10")
            );
        }
        for query in [
            "max_teams=0",
            "max_teams=3501",
            "unknown=x",
            "year_from=999",
            "granularity=other",
        ] {
            team_error(
                &app,
                &format!("{TEAMS}?{query}"),
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
            )
            .await;
        }
        team_error(
            &app,
            &format!("{TEAMS}?q={}", "x".repeat(101)),
            StatusCode::BAD_REQUEST,
            "INVALID_REQUEST",
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn atlas_refresh_is_atomic_and_tightening_precedes_cache_hits() {
    with_scratch_database(|pool| async move {
        let state = team_fixture(&pool).await;
        let app = app(state.clone());
        assert_eq!(get_json(&app, TEAMS.into()).await["source"], "realtime");
        assert_eq!(
            share_mod_stats::refresh_team_atlases(&state).await.unwrap(),
            1
        );
        assert_eq!(
            share_mod_stats::refresh_team_atlases(&state).await.unwrap(),
            0
        );
        let counts: (i32, i64) = sqlx::query_as(
            "SELECT total_teams,
            (SELECT count(*) FROM coauthor_team_members WHERE atlas_key='global:real')
            FROM coauthor_team_atlas WHERE atlas_key='global:real'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(counts, (4, 20));
        for scale in ["coarse", "fine"] {
            let page = get_json(&app, format!("{TEAMS}?granularity={scale}")).await;
            assert_eq!(page["source"], "atlas");
        }
        let atlas = get_json(&app, format!("{TEAMS}?q=member10")).await;
        assert_eq!(atlas["source"], "atlas");
        assert_eq!(atlas["matched_team_ids"], json!([id(6)]));
        let detail = format!("{TEAMS}/{}?data_version={}", id(1), atlas["data_version"]);
        let first = get_json(&app, detail.clone()).await;
        assert_eq!(first["nodes"][0]["bridge_teams"][0]["weight"], 2);
        assert_eq!(get_json(&app, detail.clone()).await, first);
        let limited = get_json(&app, format!("{detail}&limit=10")).await;
        assert_ne!(first["data_version"], limited["data_version"]);
        hide_bridge(&pool).await;
        for url in [TEAMS, &detail] {
            team_error(
                &app,
                url,
                StatusCode::SERVICE_UNAVAILABLE,
                "VIEW_REBUILDING",
            )
            .await;
        }
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let fresh = get_json(&app, TEAMS.into()).await;
        assert_eq!(fresh["source"], "realtime");
        assert_eq!(fresh["edges"][0]["weight"], 1);
        assert_ne!(fresh["snapshot_id"], atlas["snapshot_id"]);
    })
    .await;
}

#[tokio::test]
async fn team_detail_issues_scholar_evidence_version() {
    with_scratch_database(|pool| async move {
        let app = app(team_fixture(&pool).await);
        let teams = get_json(&app, TEAMS.into()).await;
        let v = &teams["data_version"];
        let detail = get_json(&app, format!("{TEAMS}/{}?data_version={v}", id(1))).await;
        assert_eq!(detail["team"], teams["teams"][0]);
        assert_eq!(detail["displayed_members"], 5);
        assert_eq!(detail["truncated"], false);
        assert_eq!(detail["nodes"][0]["degree"], 4);
        assert_eq!(detail["nodes"][3]["is_leader"], false);
        assert_eq!(
            detail["nodes"][0]["bridge_teams"],
            json!([{"team_id":id(6),"title":"Member6、Member7 团队","weight":2}])
        );
        assert_eq!(detail["edges"].as_array().unwrap().len(), 10);
        assert_eq!(
            detail["edges"][0],
            json!({"source_id":id(1),"target_id":id(2),"weight":12})
        );
        assert_ne!(detail["data_version"], *v);
        let evidence = get_json(
            &app,
            format!(
                "/api/v1/collaboration/edges/{}/{}/evidence?data_version={}",
                id(1),
                id(2),
                detail["data_version"]
            ),
        )
        .await;
        assert_eq!(evidence["items"].as_array().unwrap().len(), 12);
        team_error(
            &app,
            &format!("{TEAMS}/{}?data_version=0", id(1)),
            StatusCode::GONE,
            "CURSOR_EXPIRED",
        )
        .await;
        team_error(
            &app,
            &format!("{TEAMS}/{}?data_version={v}", id(99)),
            StatusCode::NOT_FOUND,
            "RESOURCE_NOT_FOUND",
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn team_evidence_rechecks_each_page_after_takedown() {
    with_scratch_database(|pool| async move {
        let state = team_fixture(&pool).await;
        share_mod_stats::refresh_team_atlases(&state).await.unwrap();
        let app = app(state.clone());
        let teams = get_json(&app, TEAMS.into()).await;
        let url = |a, b| {
            format!(
                "/api/v1/collaboration/team-edges/{}/{}/evidence?data_version={}&page_size=1",
                id(a),
                id(b),
                teams["data_version"]
            )
        };
        let first = get_json(&app, url(1, 6)).await;
        assert_eq!(first["total"], 2);
        assert_eq!(first["items"][0]["id"], json!(id(256 + 41)));
        let next = format!(
            "{}&cursor={}",
            url(6, 1),
            first["next_cursor"].as_str().unwrap()
        );
        team_error(
            &app,
            &format!("{next}0"),
            StatusCode::BAD_REQUEST,
            "INVALID_REQUEST",
        )
        .await;
        team_error(&app, &url(1, 1), StatusCode::BAD_REQUEST, "INVALID_REQUEST").await;
        team_error(
            &app,
            &url(1, 11),
            StatusCode::NOT_FOUND,
            "RESOURCE_NOT_FOUND",
        )
        .await;
        hide_bridge(&pool).await;
        team_error(
            &app,
            &next,
            StatusCode::SERVICE_UNAVAILABLE,
            "VIEW_REBUILDING",
        )
        .await;
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let last = get_json(&app, next).await;
        assert_eq!(last["items"], json!([]));
        assert_eq!(last["total"], 2);
        assert_eq!(last["removed_in_page"], 1);
        assert_eq!(last["visibility_adjusted"], true);
        assert!(last["next_cursor"].is_null());
    })
    .await;
}

#[tokio::test]
async fn atlas_refreshes_when_only_simulated_visibility_advances() {
    with_scratch_database(|pool| async move {
        let state = team_fixture(&pool).await;
        let refresh = || share_mod_stats::refresh_team_atlases(&state);
        assert_eq!(refresh().await.unwrap(), 1);
        let versions = || sqlx::query_as::<_, (i64, i64)>(
            "SELECT graph_version, visibility_ver FROM coauthor_team_atlas WHERE atlas_key='global:real'"
        ).fetch_one(&pool);
        let (graph, visibility) = versions().await.unwrap();
        publish(
            &pool,
            "INSERT INTO scholars(public_id,name,normalized_name,data_scope,publication_status)
             VALUES ('00000000-0000-0000-0000-000000000099','模拟学者','模拟学者','simulated','hidden')",
            outbox_events::object_kind::SCHOLAR,
            outbox_events::event_type::SCHOLAR_HIDDEN,
            id(0x99),
            json!({"data_scope":"simulated"}),
        ).await;
        let expected: i64 = sqlx::query_scalar("SELECT max(id) FROM outbox_events WHERE priority=1")
            .fetch_one(&pool).await.unwrap();
        assert!(expected > visibility);
        assert_eq!(refresh().await.unwrap(), 1);
        assert_eq!(versions().await.unwrap(), (graph, expected));
        assert_eq!(refresh().await.unwrap(), 0);
        assert_eq!(get_json(&app(state), TEAMS.into()).await["source"], "atlas");
    }).await;
}

#[tokio::test]
async fn team_evidence_rechecks_year_topic_and_both_teams_affiliations() {
    with_scratch_database(|pool| async move {
        let app = app(team_fixture(&pool).await);
        // 第二队只有成员 6 参与 p41。他在队内论文上署名甲大学，两篇合著均未标注机构。
        sqlx::raw_sql(
            "DELETE FROM contributions WHERE achievement_id=41 AND scholar_id BETWEEN 7 AND 10;
             UPDATE contributions SET affiliation_org_id=NULL WHERE scholar_id=6 AND achievement_id IN (41,42)"
        ).execute(&pool).await.unwrap();
        let (org, topic): (Uuid, Uuid) = sqlx::query_as(
            "SELECT o.public_id, t.public_id FROM organizations o CROSS JOIN topics t"
        ).fetch_one(&pool).await.unwrap();
        let teams = get_json(&app, format!("{TEAMS}?year_from=2024&year_to=2024&org_id={org}&topic_id={topic}")).await;
        let url = format!("/api/v1/collaboration/team-edges/{}/{}/evidence?data_version={}", id(1), id(6), teams["data_version"]);
        let first = get_json(&app, url.clone()).await;
        assert_eq!(first["items"].as_array().unwrap().len(), 2);
        assert_eq!(first["items"][0]["id"], json!(id(256 + 41)));
        assert_eq!(first["removed_in_page"], 0);
        assert_eq!(first["visibility_adjusted"], false);
        assert!(first.get("snapshot_id").is_none() && first.get("expires_at").is_none());
        for (change, removed) in [
            ("UPDATE achievements SET statistical_year=2023 WHERE title='p41'", 1),
            ("UPDATE achievements SET statistical_year=2025 WHERE title='p41'", 1),
            ("UPDATE achievements SET statistical_year=2024 WHERE title='p41';
             DELETE FROM achievement_classifications WHERE achievement_id=41", 1),
            ("INSERT INTO achievement_classifications(achievement_id,topic_id) SELECT 41,id FROM topics;
             UPDATE contributions SET affiliation_org_id=NULL WHERE scholar_id=6", 1),
            ("UPDATE contributions SET affiliation_org_id=NULL WHERE scholar_id BETWEEN 7 AND 10", 2),
        ] {
            sqlx::raw_sql(change).execute(&pool).await.unwrap();
            let page = get_json(&app, url.clone()).await;
            assert_eq!(page["removed_in_page"], removed);
            assert_eq!(page["visibility_adjusted"], true);
            if removed == 1 {
                assert_eq!(page["items"][0]["id"], json!(id(256 + 42)));
            }
        }
    }).await;
}

#[tokio::test]
async fn atlas_counts_merged_affiliations_once_and_prunes_below_threshold() {
    with_scratch_database(|pool| async move {
        let state = team_fixture(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organizations(canonical_name, normalized_name, status, merged_into_id)
             VALUES ('旧校名', '旧校名', 'merged', 1), ('原学院', '原学院', 'merged', 2);
             INSERT INTO scholars(name, normalized_name, publication_status)
             SELECT '成员'||i, '成员'||i, 'published' FROM generate_series(21,10000) i;
             INSERT INTO achievements(type, title, normalized_title, publication_status)
             VALUES ('paper','合著','合著','published');
             INSERT INTO contributions(achievement_id, scholar_id, raw_name, role_code, status, affiliation_org_id)
             SELECT 43, id, name, 'author', 'confirmed', 3 FROM scholars WHERE id >= 20"
        ).execute(&pool).await.unwrap();
        assert_eq!(share_mod_stats::refresh_team_atlases(&state).await.unwrap(), 2);
        let counts = || sqlx::query_as::<_, (i64, i64)>(
            "SELECT (SELECT count(*) FROM coauthor_team_atlas WHERE atlas_key LIKE 'org:%:real'),
                    (SELECT count(*) FROM coauthor_team_members WHERE atlas_key LIKE 'org:%:real')"
        ).fetch_one(&pool);
        assert_eq!(counts().await.unwrap(), (1, 20));
        let org: Uuid = sqlx::query_scalar("SELECT public_id FROM organizations WHERE status='active'")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(share_mod_stats::refresh_team_atlases(&state).await.unwrap(), 0);
        for scale in ["coarse", "fine"] {
            let page = get_json(&app(state.clone()), format!("{TEAMS}?org_id={org}&granularity={scale}")).await;
            assert_eq!(page["source"], "atlas");
        }
        let page = get_json(&app(state.clone()), format!("{TEAMS}?org_id={org}")).await;
        assert_eq!(page["source"], "atlas");
        assert_eq!(page["eligible_scholar_count"], 10_000);
        sqlx::query("UPDATE scholars SET publication_status='hidden' WHERE id=10000")
            .execute(&pool).await.unwrap();
        share_mod_stats::refresh_team_atlases(&state).await.unwrap();
        assert_eq!(counts().await.unwrap(), (0, 0));
        for table in ["coauthor_team_atlas", "coauthor_team_members", "coauthor_teams"] {
            let sql = format!("SELECT count(*) FROM {table} WHERE atlas_key LIKE 'org:%'");
            assert_eq!(sqlx::query_scalar::<_, i64>(&sql).fetch_one(&pool).await.unwrap(), 0);
        }
    }).await;
}

#[tokio::test]
async fn urgent_takedown_wakes_immediately_for_hidden_and_coalesces_fresh_merges() {
    with_scratch_database(|pool| async move {
        use outbox_events::{event_type, object_kind};
        assert!(!share_mod_stats::has_urgent_takedown_pending(&pool).await.unwrap());

        // 新鲜的 SCHOLAR_MERGED（<5s）允许短暂合批，不立刻打断合并窗口。
        publish(
            &pool,
            "SELECT 1",
            object_kind::SCHOLAR,
            event_type::SCHOLAR_MERGED,
            id(1),
            json!({"data_scope": "real", "survivor_id": id(1), "absorbed_ids": [id(2)]}),
        )
        .await;
        assert!(!share_mod_stats::has_urgent_takedown_pending(&pool).await.unwrap());

        // 超过 5 秒的 SCHOLAR_MERGED 必须立即唤醒重建（远优于 60s SLA）。
        sqlx::query("UPDATE outbox_events SET created_at = clock_timestamp() - interval '6 seconds'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(share_mod_stats::has_urgent_takedown_pending(&pool).await.unwrap());

        // 标记该合并事件已处理后，真正的下架事件（ACHIEVEMENT_HIDDEN）必须 0 秒立即唤醒。
        sqlx::query("UPDATE outbox_consumer_deliveries SET status = 'succeeded'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(!share_mod_stats::has_urgent_takedown_pending(&pool).await.unwrap());

        publish(
            &pool,
            "SELECT 1",
            object_kind::ACHIEVEMENT,
            event_type::ACHIEVEMENT_HIDDEN,
            id(0x101),
            json!({"data_scope": "real"}),
        )
        .await;
        assert!(share_mod_stats::has_urgent_takedown_pending(&pool).await.unwrap());
    })
    .await;
}

#[tokio::test]
async fn stats_projector_commits_under_concurrent_scholar_no_key_update() {
    with_scratch_database(|pool| async move {
        use outbox_events::{event_type, object_kind};
        sqlx::raw_sql(
            "INSERT INTO scholars (public_id, name, normalized_name, publication_status)
             VALUES ('00000000-0000-0000-0000-000000000001', 's1', 's1', 'published'),
                    ('00000000-0000-0000-0000-000000000002', 's2', 's2', 'published');
             INSERT INTO achievements (public_id, type, title, normalized_title, statistical_year, publication_status)
             VALUES ('00000000-0000-0000-0000-000000000101', 'paper', 'p1', 'p1', 2024, 'published');
             INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
             VALUES (1, 1, 's1', 'author', 'confirmed'), (1, 2, 's2', 'author', 'confirmed');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        share_mod_stats::run_projector_tick(&state).await.unwrap();

        publish(
            &pool,
            "UPDATE scholars SET version = version + 1 WHERE id = 1",
            object_kind::SCHOLAR,
            event_type::SCHOLAR_MERGED,
            id(1),
            json!({"data_scope": "real", "survivor_id": id(1), "absorbed_ids": [id(2)]}),
        )
        .await;

        // 模拟 AI 治理事务正在持有目标学者的 FOR NO KEY UPDATE 锁（且随后提交更新）：
        // stats_projector 在 READ COMMITTED 下插入 coauthor_edge_evidences（外键 FOR KEY SHARE）既不阻塞也不报 40001。
        let mut writer = pool.begin().await.unwrap();
        sqlx::query("SELECT id, version FROM scholars WHERE id = 1 FOR NO KEY UPDATE")
            .fetch_one(&mut *writer)
            .await
            .unwrap();
        sqlx::query("UPDATE scholars SET version = version + 1, updated_at = now() WHERE id = 1")
            .execute(&mut *writer)
            .await
            .unwrap();

        let processed = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            share_mod_stats::run_projector_tick(&state),
        )
        .await
        .expect("stats_projector must not block on FOR NO KEY UPDATE")
        .expect("stats_projector must not abort with 40001 under concurrent scholar update");
        assert_eq!(processed, 1);
        writer.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn scholar_merge_and_link_skip_rewriting_untouched_survivor_papers() {
    with_scratch_database(|pool| async move {
        use outbox_events::{event_type, object_kind};
        // s1 (survivor) 与 s3 合著 p1；s2 (absorbed) 与 s3 合著 p2；s4 为候选学者与 s3 合著 p3。
        sqlx::raw_sql(
            "INSERT INTO scholars (public_id, name, normalized_name, publication_status)
             VALUES ('00000000-0000-0000-0000-000000000001', 's1', 's1', 'published'),
                    ('00000000-0000-0000-0000-000000000002', 's2', 's2', 'published'),
                    ('00000000-0000-0000-0000-000000000003', 's3', 's3', 'published'),
                    ('00000000-0000-0000-0000-000000000004', 's4', 's4', 'candidate');
             INSERT INTO achievements (public_id, type, title, normalized_title, statistical_year, publication_status)
             VALUES ('00000000-0000-0000-0000-000000000101', 'paper', 'p1', 'p1', 2024, 'published'),
                    ('00000000-0000-0000-0000-000000000102', 'paper', 'p2', 'p2', 2024, 'published'),
                    ('00000000-0000-0000-0000-000000000103', 'paper', 'p3', 'p3', 2024, 'published');
             INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
             VALUES (1, 1, 's1', 'author', 'confirmed'), (1, 3, 's3', 'author', 'confirmed'),
                    (2, 2, 's2', 'author', 'confirmed'), (2, 3, 's3', 'author', 'confirmed'),
                    (3, 4, 's4', 'author', 'confirmed'), (3, 3, 's3', 'author', 'confirmed');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        share_mod_stats::run_projector_tick(&state).await.unwrap();

        let p1_ctid_before: String = sqlx::query_scalar(
            "SELECT ctid::text FROM coauthor_edge_evidences WHERE achievement_id = 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        // 模拟 s2 合并进 s1（仅转移 p2）：s1 的旧论文 p1 不应被删除重写（ctid 保持不变），而 p2 应迁移至 (s1, s3)。
        publish(
            &pool,
            "UPDATE contributions SET scholar_id = 1 WHERE achievement_id = 2 AND scholar_id = 2;
             UPDATE scholars SET publication_status = 'merged', merged_into_id = 1, version = version + 1 WHERE id = 2;
             UPDATE scholars SET version = version + 1 WHERE id = 1;",
            object_kind::SCHOLAR,
            event_type::SCHOLAR_MERGED,
            id(1),
            json!({
                "data_scope": "real",
                "change_kind": "merge_scholar",
                "survivor_id": id(1),
                "absorbed_ids": [id(2)],
                "before_scholar_ids": [id(1), id(2)],
                "after_scholar_ids": [id(1)],
                "affected_scholar_ids": [id(1), id(2)],
                "affected_achievement_ids": [id(0x102)]
            }),
        )
        .await;
        share_mod_stats::run_projector_tick(&state).await.unwrap();

        let p1_ctid_after: String = sqlx::query_scalar(
            "SELECT ctid::text FROM coauthor_edge_evidences WHERE achievement_id = 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            p1_ctid_before, p1_ctid_after,
            "合并幸存者未变动的旧论文 p1 不应被重写"
        );
        let p2_edge: (i64, i64) = sqlx::query_as(
            "SELECT scholar_a_id, scholar_b_id FROM coauthor_edge_evidences WHERE achievement_id = 2",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(p2_edge, (1, 3), "被吸收学者转移的论文 p2 必须更新至幸存者 s1");

        // 模拟向已公开学者 s1 归属新论文时发出的 ACHIEVEMENT_UPSERTED(contribution_link)：
        // 不得因 payload 含 affected_scholar_ids=[s1] 而误重算 s1 未变动的旧论文 p1。
        publish(
            &pool,
            "SELECT 1",
            object_kind::ACHIEVEMENT,
            event_type::ACHIEVEMENT_UPSERTED,
            id(0x102),
            json!({
                "data_scope": "real",
                "achievement_type": "paper",
                "change_kind": "contribution_link",
                "before_scholar_ids": [],
                "after_scholar_ids": [id(1)],
                "affected_scholar_ids": [id(1)],
                "affected_achievement_ids": [id(0x102)]
            }),
        )
        .await;
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let p1_ctid_after_link: String = sqlx::query_scalar(
            "SELECT ctid::text FROM coauthor_edge_evidences WHERE achievement_id = 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            p1_ctid_before, p1_ctid_after_link,
            "ACHIEVEMENT_UPSERTED(contribution_link) 不应重写目标学者未变动的旧论文 p1"
        );

        // 模拟候选学者 s4 因关联成果由 candidate 升为 published（尚无合著行）：partial_people 必须自动兜底展开其历史论文 p3。
        publish(
            &pool,
            "UPDATE scholars SET publication_status = 'published', version = version + 1 WHERE id = 4;",
            object_kind::SCHOLAR,
            event_type::SCHOLAR_UPSERTED,
            id(4),
            json!({
                "data_scope": "real",
                "change_kind": "contribution_link",
                "before_scholar_ids": [],
                "after_scholar_ids": [id(4)],
                "affected_scholar_ids": [id(4)],
                "affected_achievement_ids": []
            }),
        )
        .await;
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let p3_edge: (i64, i64) = sqlx::query_as(
            "SELECT scholar_a_id, scholar_b_id FROM coauthor_edge_evidences WHERE achievement_id = 3",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(p3_edge, (3, 4), "由 candidate 转为 published 的学者必须补建其历史论文 p3 合著边");
    })
    .await;
}

#[tokio::test]
async fn mixed_keyword_trend_ta_matches_exact_merge_semantics() {
    with_scratch_database(|pool| async move {
        // 2022: 仅 real；2023: 仅 simulated；2024: real + simulated 混合，含双侧均在 Top-(N+1) 之外的跨界冠军 hidden_winner (4+4=8 > 6)。
        sqlx::raw_sql(
            "INSERT INTO achievements (type, data_scope, title, normalized_title, statistical_year, publication_status, keywords)
             SELECT 'paper', 'real', 'r2022-'||i, 'r2022-'||i, 2022, 'published',
                    CASE WHEN i <= 4 THEN ARRAY['only_real_a'] ELSE ARRAY['only_real_b'] END
             FROM generate_series(1, 6) i;

             INSERT INTO achievements (type, data_scope, title, normalized_title, statistical_year, publication_status, keywords)
             SELECT 'paper', 'simulated', 's2023-'||i, 's2023-'||i, 2023, 'published',
                    CASE WHEN i <= 3 THEN ARRAY['only_sim_a'] ELSE ARRAY['only_sim_b'] END
             FROM generate_series(1, 5) i;

             -- 2024 real: r1=6, r2=5, r3=5 (Top-3, tau_r=5), hidden_winner=4, tie_z=4
             INSERT INTO achievements (type, data_scope, title, normalized_title, statistical_year, publication_status, keywords)
             SELECT 'paper', 'real', 'r2024-r1-'||i, 'r2024-r1-'||i, 2024, 'published', ARRAY['r1'] FROM generate_series(1, 6) i
             UNION ALL
             SELECT 'paper', 'real', 'r2024-r2-'||i, 'r2024-r2-'||i, 2024, 'published', ARRAY['r2'] FROM generate_series(1, 5) i
             UNION ALL
             SELECT 'paper', 'real', 'r2024-r3-'||i, 'r2024-r3-'||i, 2024, 'published', ARRAY['r3'] FROM generate_series(1, 5) i
             UNION ALL
             SELECT 'paper', 'real', 'r2024-hw-'||i, 'r2024-hw-'||i, 2024, 'published', ARRAY['hidden_winner'] FROM generate_series(1, 4) i
             UNION ALL
             SELECT 'paper', 'real', 'r2024-tz-'||i, 'r2024-tz-'||i, 2024, 'published', ARRAY['tie_z'] FROM generate_series(1, 4) i;

             -- 2024 simulated: s1=6, s2=5, s3=5 (Top-3, tau_s=5), hidden_winner=4, tail_s=1
             INSERT INTO achievements (type, data_scope, title, normalized_title, statistical_year, publication_status, keywords)
             SELECT 'paper', 'simulated', 's2024-s1-'||i, 's2024-s1-'||i, 2024, 'published', ARRAY['s1'] FROM generate_series(1, 6) i
             UNION ALL
             SELECT 'paper', 'simulated', 's2024-s2-'||i, 's2024-s2-'||i, 2024, 'published', ARRAY['s2'] FROM generate_series(1, 5) i
             UNION ALL
             SELECT 'paper', 'simulated', 's2024-s3-'||i, 's2024-s3-'||i, 2024, 'published', ARRAY['s3'] FROM generate_series(1, 5) i
             UNION ALL
             SELECT 'paper', 'simulated', 's2024-hw-'||i, 's2024-hw-'||i, 2024, 'published', ARRAY['hidden_winner'] FROM generate_series(1, 4) i
             UNION ALL
             SELECT 'paper', 'simulated', 's2024-ts-1', 's2024-ts-1', 2024, 'published', ARRAY['tail_s'];",
        )
        .execute(&pool)
        .await
        .unwrap();

        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let router = app(state);

        let (status, body) = post(
            &router,
            "/api/v1/statistics/query",
            json!({
                "statistics_query": {
                    "statistic": "keyword_trend",
                    "type": "paper",
                    "data_scope": "mixed",
                    "top_n": 2
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["has_more"], json!(true));
        let rows = body["rows"].as_array().unwrap();
        let by_year = |year: i64| -> Vec<(String, i64, i64)> {
            rows.iter()
                .filter(|r| r["year"].as_i64() == Some(year))
                .map(|r| {
                    (
                        r["keyword"].as_str().unwrap().to_owned(),
                        r["count"].as_i64().unwrap(),
                        r["rank"].as_i64().unwrap(),
                    )
                })
                .collect()
        };
        assert_eq!(
            by_year(2022),
            vec![
                ("only_real_a".into(), 4, 1),
                ("only_real_b".into(), 2, 2),
            ]
        );
        assert_eq!(
            by_year(2023),
            vec![
                ("only_sim_a".into(), 3, 1),
                ("only_sim_b".into(), 2, 2),
            ]
        );
        // 2024: hidden_winner (4+4=8) 必须超越 r1(6)/s1(6) 登顶第 1；第 2 名按 COLLATE "C" 为 r1(6)（r1 < s1）。
        assert_eq!(
            by_year(2024),
            vec![
                ("hidden_winner".into(), 8, 1),
                ("r1".into(), 6, 2),
            ]
        );

        // 额外验证非对称分布（tau_r > tau_s 且 real 论文远多于 simulated）：
        // 2025 real: a_hi=20, b_hi=15, c_hi=12 (tau_r=12), asym_winner=11
        // 2025 simulated: s_hi=6, s_mid=5, s_lo=4 (tau_s=4), asym_winner=4 => 11+4=15（与 b_hi=15 并列，COLLATE "C" asym_winner < b_hi）
        sqlx::raw_sql(
            "INSERT INTO achievements (type, data_scope, title, normalized_title, statistical_year, publication_status, keywords)
             SELECT 'paper', 'real', 'r2025-a-'||i, 'r2025-a-'||i, 2025, 'published', ARRAY['a_hi'] FROM generate_series(1, 20) i
             UNION ALL
             SELECT 'paper', 'real', 'r2025-b-'||i, 'r2025-b-'||i, 2025, 'published', ARRAY['b_hi'] FROM generate_series(1, 15) i
             UNION ALL
             SELECT 'paper', 'real', 'r2025-c-'||i, 'r2025-c-'||i, 2025, 'published', ARRAY['c_hi'] FROM generate_series(1, 12) i
             UNION ALL
             SELECT 'paper', 'real', 'r2025-aw-'||i, 'r2025-aw-'||i, 2025, 'published', ARRAY['asym_winner'] FROM generate_series(1, 11) i
             UNION ALL
             SELECT 'paper', 'simulated', 's2025-1-'||i, 's2025-1-'||i, 2025, 'published', ARRAY['s_hi'] FROM generate_series(1, 6) i
             UNION ALL
             SELECT 'paper', 'simulated', 's2025-2-'||i, 's2025-2-'||i, 2025, 'published', ARRAY['s_mid'] FROM generate_series(1, 5) i
             UNION ALL
             SELECT 'paper', 'simulated', 's2025-3-'||i, 's2025-3-'||i, 2025, 'published', ARRAY['s_lo'] FROM generate_series(1, 4) i
             UNION ALL
             SELECT 'paper', 'simulated', 's2025-aw-'||i, 's2025-aw-'||i, 2025, 'published', ARRAY['asym_winner'] FROM generate_series(1, 4) i;",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM stat_summary_meta").execute(&pool).await.unwrap();
        let state2 = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        share_mod_stats::run_projector_tick(&state2).await.unwrap();
        let router2 = app(state2);
        let (status2, body2) = post(
            &router2,
            "/api/v1/statistics/query",
            json!({
                "statistics_query": {
                    "statistic": "keyword_trend",
                    "type": "paper",
                    "data_scope": "mixed",
                    "year_from": 2025,
                    "year_to": 2025,
                    "top_n": 2
                }
            }),
        )
        .await;
        assert_eq!(status2, StatusCode::OK);
        let rows2: Vec<(String, i64, i64)> = body2["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["keyword"].as_str().unwrap().to_owned(),
                    r["count"].as_i64().unwrap(),
                    r["rank"].as_i64().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            rows2,
            vec![
                ("a_hi".into(), 20, 1),
                ("asym_winner".into(), 15, 2),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn atlas_in_memory_overview_seeds_match_sql_overview_exactly() {
    with_scratch_database(|pool| async move {
        // 构造含重复署名、单人论文、多合著平局的图谱，校验 Rust 内存计算与 SQL overview_seeds_unfiltered 完全一致。
        sqlx::raw_sql(
            "INSERT INTO organizations (public_id, canonical_name, normalized_name, status)
             VALUES ('00000000-0000-0000-0000-000000000901', 'Alpha Lab', 'alpha lab', 'active');
             INSERT INTO scholars (public_id, name, normalized_name, publication_status, data_scope)
             VALUES
               ('00000000-0000-0000-0000-000000000001', 'S1', 's1', 'published', 'real'),
               ('00000000-0000-0000-0000-000000000002', 'S2', 's2', 'published', 'real'),
               ('00000000-0000-0000-0000-000000000003', 'S3', 's3', 'published', 'real'),
               ('00000000-0000-0000-0000-000000000004', 'Solo', 'solo', 'published', 'real');
             INSERT INTO achievements (public_id, type, data_scope, title, normalized_title, statistical_year, publication_status)
             VALUES
               ('00000000-0000-0000-0000-000000000101', 'paper', 'real', 'P1', 'p1', 2024, 'published'),
               ('00000000-0000-0000-0000-000000000102', 'paper', 'real', 'P2', 'p2', 2024, 'published'),
               ('00000000-0000-0000-0000-000000000103', 'paper', 'real', 'P3', 'p3', 2024, 'published');
             INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status, affiliation_org_id)
             SELECT a.id, s.id, s.name, 'author', 'confirmed', (SELECT id FROM organizations LIMIT 1)
             FROM (VALUES
               ('P1','S1'), ('P1','S1'), ('P1','S2'),
               ('P2','S1'), ('P2','S2'), ('P2','S3'),
               ('P3','Solo')
             ) v(p, s)
             JOIN achievements a ON a.title = v.p
             JOIN scholars s ON s.name = v.s;",
        )
        .execute(&pool)
        .await
        .unwrap();

        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let router = app(state.clone());

        // 1. 先经 SQL 路径（带 year 筛选或清除 atlas 前对比）与 atlas 预计算路径分别调用 /collaboration/overview
        let (st_sql, body_sql) = get(&router, "/api/v1/collaboration/overview?year_from=2024&year_to=2024").await;
        assert_eq!(st_sql, StatusCode::OK, "{body_sql}");

        // 2. 触发 team_atlas 刷新（走 Rust compute_overview_seeds 写入 coauthor_team_atlas.overview_seeds）
        share_mod_stats::refresh_team_atlases(&state).await.unwrap();
        let stored_seeds: Option<Value> = sqlx::query_scalar(
            "SELECT overview_seeds FROM coauthor_team_atlas WHERE atlas_key = 'global:real'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(stored_seeds.is_some(), "global:real must persist overview_seeds");

        let (st_atlas, body_atlas) = get(&router, "/api/v1/collaboration/overview").await;
        assert_eq!(st_atlas, StatusCode::OK, "{body_atlas}");
        assert_eq!(body_atlas["eligible_scholar_count"], json!(4));
        assert_eq!(body_atlas["eligible_scholar_count"], body_sql["eligible_scholar_count"]);
        assert_eq!(body_atlas["nodes"], body_sql["nodes"]);
        assert_eq!(body_atlas["edges"], body_sql["edges"]);
    })
    .await;
}

#[tokio::test]
async fn filtered_statistics_resolve_merged_names_and_intersect_descendants() {
    with_scratch_database(|pool| async move {
        sqlx::raw_sql(
            "INSERT INTO organizations(canonical_name, normalized_name) VALUES ('甲校','甲校'), ('乙校','乙校');
             INSERT INTO organizations(canonical_name, normalized_name, status, merged_into_id)
             VALUES ('旧名','旧名','merged',1), ('别名','别名','merged',1);
             INSERT INTO topics(system,system_version,code,name)
             VALUES ('topic','topic-v1','root','工学');
             INSERT INTO topics(system,system_version,code,name,parent_id)
             VALUES ('topic','topic-v1','child','计算机',1);
             INSERT INTO achievements(type,title,normalized_title,publication_status,statistical_year)
             VALUES ('paper','甲','甲','published',2024), ('paper','乙','乙','published',2024),
                    ('paper','丙','丙','published',2024);
             INSERT INTO achievement_classifications(achievement_id,topic_id) VALUES (1,2),(2,2);
             INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code,confirmed)
             SELECT a,o,'学校','affiliation',true FROM (VALUES (1,1),(1,4),(2,2),(3,4)) v(a,o);",
        ).execute(&pool).await.unwrap();
        let (org, topic): (Uuid, Uuid) = sqlx::query_as(
            "SELECT o.public_id,t.public_id FROM organizations o,topics t WHERE o.id=3 AND t.id=1"
        ).fetch_one(&pool).await.unwrap();
        let router = app(AppState::new(pool, AppConfig::from_env().unwrap()));
        for (orgs, topics, expected) in [
            (vec![org], vec![], 2),
            (vec![], vec![topic], 2),
            (vec![org], vec![topic], 1),
        ] {
            let filters = json!({"organization_ids":orgs, "topic_ids":topics});
            let (status, body) = post(&router, "/api/v1/statistics/keyword-insights", filters.clone()).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["total_achievements"], expected);
            for kind in ["topic_distribution", "institution_ranking", "keyword_trend"] {
                let mut q = filters.clone();
                q["statistic"] = json!(kind);
                let (status, body) = post(&router, "/api/v1/statistics/query", json!({"statistics_query":q})).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                assert_eq!(body["unknown_organization_count"], 0);
                assert_eq!(body["total_achievements"], expected);
                if kind == "topic_distribution" && !topics.is_empty() {
                    assert_eq!(body["rows"][0]["topic_id"], json!(topic));
                    assert_eq!(body["rows"][0]["count"], expected);
                }
            }
        }
    }).await;
}

#[tokio::test]
async fn keyword_insights_match_exact_filters_and_follow_takedowns() {
    with_scratch_database(|pool| async move {
        sqlx::raw_sql(
            "INSERT INTO organizations (canonical_name,normalized_name) VALUES ('甲大学','甲大学');
             INSERT INTO topics (system,system_version,code,name) VALUES ('topic','topic-v1','root','工学');
             INSERT INTO topics (system,system_version,code,name,parent_id)
             SELECT 'topic','topic-v1','child','计算机',id FROM topics WHERE code='root';
             INSERT INTO achievements(type,title,normalized_title,publication_status,statistical_year,keywords,data_scope)
             VALUES ('paper','甲','甲','published',2021,ARRAY['LLM','LLM','China'],'real'),
                    ('paper','乙','乙','published',2023,ARRAY['large language model'],'real'),
                    ('paper','丙','丙','published',2023,'{}','real'),
                    ('paper','丁','丁','published',2023,ARRAY['LLM'],'simulated');
             INSERT INTO achievement_classifications (achievement_id,topic_id)
             SELECT a.id,t.id FROM achievements a CROSS JOIN topics t;
             INSERT INTO achievement_organizations (achievement_id,organization_id,raw_organization_name,role_code,confirmed)
             SELECT a.id,o.id,n,'affiliation',true FROM achievements a CROSS JOIN organizations o
             CROSS JOIN unnest(ARRAY['甲大学','University A']) n;",
        )
        .execute(&pool)
        .await
        .unwrap();
        let (org, topic, work): (Uuid, Uuid, Uuid) = sqlx::query_as(
            "SELECT o.public_id,t.public_id,a.public_id FROM organizations o,topics t,achievements a
             WHERE t.code='root' AND a.title='乙'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        let router = app(state.clone());
        let path = "/api/v1/statistics/keyword-insights";
        let filters = json!({"organization_ids":[org],"topic_ids":[topic]});
        let (status, exact) = post(&router, path, filters.clone()).await;
        assert_eq!(status, StatusCode::OK, "{exact}");
        assert_eq!(exact["total_achievements"], 3);
        assert_eq!(exact["items"][0]["total_count"], 2);
        assert_eq!(exact["items"][0]["series"][1]["count"], 0);
        share_mod_stats::rebuild_statistics(&pool).await.unwrap();
        for q in [
            json!({}),
            json!({"topic_ids":[topic]}),
            json!({"organization_ids":[org]}),
            filters,
        ] {
            let (status, body) = post(&router, path, q).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            for key in ["year_totals", "keyword_coverage", "items"] {
                assert_eq!(body[key], exact[key]);
            }
        }
        let (_, mixed) = post(&router, path, json!({"data_scope":"mixed"})).await;
        assert_eq!(mixed["items"][0]["total_count"], 3);
        sqlx::query("DROP TABLE coauthor_team_atlas").execute(&pool).await.unwrap();
        let (status, home) = get(&router, "/api/v1/public/home-overview").await;
        assert_eq!(status, StatusCode::OK, "{home}");
        assert_eq!(home["totals"]["achievements"], 3);
        assert_eq!(home["top_topics"][0]["count"], 3);
        assert_eq!(home["top_organizations"][0]["count"], 3);
        assert_eq!(home["recent_achievements"].as_array().unwrap().len(), 3);
        assert_eq!(home["collaboration_snapshot"]["sample_teams"], json!([]));
        publish(
            &pool,
            "UPDATE achievements SET publication_status='hidden',version=2 WHERE title='乙'",
            outbox_events::object_kind::ACHIEVEMENT,
            outbox_events::event_type::ACHIEVEMENT_HIDDEN,
            work,
            json!({"data_scope":"real","affected_years":[2023]}),
        )
        .await;
        let q = json!({"topic_ids":[topic]});
        let (status, blocked) = post(&router, path, q.clone()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(blocked["code"], "VIEW_REBUILDING");
        let (status, partial) = get(&router, "/api/v1/public/home-overview").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(partial["rising_keywords"], json!([]));
        assert_eq!(partial["top_topics"], json!([]));
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let (_, body) = post(&router,path,q).await;
        assert_eq!(body["items"][0]["total_count"],1);
        assert_eq!(body["total_achievements"],2);
    }).await;
}

#[tokio::test]
async fn keyword_upgrade_backfills_dimensions_and_keeps_normal_updates_on_summaries() {
    with_scratch_database(|pool| async move {
        sqlx::raw_sql(
            "INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学');
             INSERT INTO achievements(type,title,normalized_title,publication_status,statistical_year,keywords)
             SELECT 'paper','论文'||i,'论文'||i,'published',2023,ARRAY['LLM'] FROM generate_series(1,3) i;
             INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code,confirmed)
             SELECT a.id,o.id,'甲大学','affiliation',true FROM achievements a CROSS JOIN organizations o;",
        )
        .execute(&pool).await.unwrap();
        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        let router = app(state.clone());
        let path = "/api/v1/statistics/keyword-insights";
        let home = "/api/v1/public/home-overview";
        let org: Uuid = sqlx::query_scalar("SELECT public_id FROM organizations").fetch_one(&pool).await.unwrap();
        share_mod_stats::rebuild_statistics(&pool).await.unwrap();
        sqlx::query("TRUNCATE stat_keyword_dimension_totals, stat_keyword_org_yearly")
            .execute(&pool).await.unwrap();
        let (_, exact) = post(&router, path, json!({"organization_ids":[org]})).await;
        assert_eq!(exact["items"][0]["total_count"], 3);
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let n: i32 = sqlx::query_scalar("SELECT achievement_count FROM stat_keyword_org_yearly")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(n, 3);

        let mut tx = pool.begin().await.unwrap();
        let work: Uuid = sqlx::query_scalar(
            "INSERT INTO achievements(type,title,normalized_title,publication_status,statistical_year,keywords)
             VALUES ('paper','新增','新增','published',2023,ARRAY['LLM']) RETURNING public_id",
        ).fetch_one(&mut *tx).await.unwrap();
        share_storage::publish_outbox_in_tx(&mut tx, share_storage::OutboxEventInput {
            object_kind: outbox_events::object_kind::ACHIEVEMENT,
            object_public_id: work,
            object_version: 1,
            event_type: outbox_events::event_type::ACHIEVEMENT_UPSERTED,
            priority: outbox_events::PRIORITY_NORMAL,
            payload: json!({"data_scope":"real","achievement_type":"paper","statistical_year":2023}),
            consumers: &[OutboxConsumer::StatsProjector],
        }).await.unwrap();
        tx.commit().await.unwrap();
        for sort in ["latest", "growth", "total"] {
            let (_, body) = post(&router, path, json!({"sort_by":sort})).await;
            assert_eq!(body["items"][0]["total_count"], 3, "{body}");
        }
        // 关键查询恢复后应立即重试，不能命中降级时的空榜单。
        sqlx::query("ALTER TABLE stat_keyword_yearly RENAME TO saved_keywords").execute(&pool).await.unwrap();
        let (_, partial) = get(&router, home).await;
        assert_eq!(partial["totals"]["papers"], 3);
        assert_eq!(partial["rising_keywords"], json!([]));
        sqlx::query("ALTER TABLE saved_keywords RENAME TO stat_keyword_yearly").execute(&pool).await.unwrap();
        let (_, recovered) = get(&router, home).await;
        assert_eq!(recovered["rising_keywords"][0]["latest_count"], 3);
        share_mod_stats::request_statistics_rebuild(&pool).await.unwrap();
        share_mod_stats::run_projector_tick(&state).await.unwrap();
        let (_, refreshed) = post(&router, path, json!({})).await;
        assert_eq!(refreshed["items"][0]["total_count"], 4);
    }).await;
}

#[tokio::test]
async fn normal_achievement_upsert_pending_keeps_statistics_on_summaries_and_partitioned_rebuild() {
    with_scratch_database(|pool| async move {
        use outbox_events::{event_type, object_kind};
        sqlx::raw_sql(
            "INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学');
             INSERT INTO achievements(public_id,type,title,normalized_title,publication_status,statistical_year,keywords)
             VALUES ('00000000-0000-0000-0000-000000000201','paper','p2024','p2024','published',2024,ARRAY['alpha']),
                    ('00000000-0000-0000-0000-000000000202','paper','p2025','p2025','published',2025,ARRAY['beta']);
             INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code,confirmed)
             SELECT a.id,o.id,'甲大学','affiliation',true FROM achievements a CROSS JOIN organizations o;",
        )
        .execute(&pool)
        .await
        .unwrap();
        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        let router = app(state.clone());
        share_mod_stats::run_projector_tick(&state).await.unwrap();

        let stats_uri = "/api/v1/statistics/query";
        let q = json!({"statistics_query":{"statistic":"institution_ranking","type":"paper"}});
        let (status, initial) = post(&router, stats_uri, q.clone()).await;
        assert_eq!(status, StatusCode::OK, "{initial}");
        assert_eq!(initial["total_achievements"], 2);

        // 模拟普通 priority=10 写入（v=2 且未携带 before_statistical_year，同年更新）：
        // 1. 投影前，/api/v1/statistics/query 应继续命中 ready 预聚合与缓存（total=2），不被普通写入击穿；
        // 2. 投影后，同年更新仅走分区重算（2024 分区的 ctid 不变），并推进版本刷新为 total=3。
        let ctid_2024_before: String = sqlx::query_scalar(
            "SELECT ctid::text FROM stat_yearly_totals
             WHERE data_scope='real' AND achievement_type='paper' AND stat_year=2024",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        let mut tx = pool.begin().await.unwrap();
        let added: Uuid = sqlx::query_scalar(
            "INSERT INTO achievements(type,title,normalized_title,publication_status,statistical_year,keywords,version)
             VALUES ('paper','p2025-new','p2025-new','published',2025,ARRAY['gamma'],2) RETURNING public_id",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code,confirmed)
             SELECT a.id,o.id,'甲大学','affiliation',true
             FROM achievements a CROSS JOIN organizations o WHERE a.public_id=$1",
        )
        .bind(added)
        .execute(&mut *tx)
        .await
        .unwrap();
        share_storage::publish_outbox_in_tx(
            &mut tx,
            share_storage::OutboxEventInput {
                object_kind: object_kind::ACHIEVEMENT,
                object_public_id: added,
                object_version: 2,
                event_type: event_type::ACHIEVEMENT_UPSERTED,
                priority: outbox_events::PRIORITY_NORMAL,
                payload: json!({"data_scope":"real","achievement_type":"paper","statistical_year":2025}),
                consumers: &[OutboxConsumer::StatsProjector],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let (status, cached) = post(&router, stats_uri, q.clone()).await;
        assert_eq!(status, StatusCode::OK, "{cached}");
        assert_eq!(cached["total_achievements"], 2, "普通写入积压不应击穿预聚合与缓存: {cached}");

        assert_eq!(share_mod_stats::run_projector_tick(&state).await.unwrap(), 1);
        let ctid_2024_after: String = sqlx::query_scalar(
            "SELECT ctid::text FROM stat_yearly_totals
             WHERE data_scope='real' AND achievement_type='paper' AND stat_year=2024",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            ctid_2024_after, ctid_2024_before,
            "同年 v=2 ACHIEVEMENT_UPSERTED 应走分区重算，不应重写无关年份 2024"
        );
        let (status, refreshed) = post(&router, stats_uri, q.clone()).await;
        assert_eq!(status, StatusCode::OK, "{refreshed}");
        assert_eq!(refreshed["total_achievements"], 3);

        // 模拟跨年迁移（2024 -> 2025）且未携带 before_statistical_year：
        // 逐分区 has_drift 必须检出 2024 漂移并自动回退全量重算，避免 2024 残留幽灵计数。
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("UPDATE achievements SET statistical_year=2025, version=2 WHERE public_id=$1")
            .bind(id(0x201))
            .execute(&mut *tx)
            .await
            .unwrap();
        share_storage::publish_outbox_in_tx(
            &mut tx,
            share_storage::OutboxEventInput {
                object_kind: object_kind::ACHIEVEMENT,
                object_public_id: id(0x201),
                object_version: 2,
                event_type: event_type::ACHIEVEMENT_UPSERTED,
                priority: outbox_events::PRIORITY_NORMAL,
                payload: json!({"data_scope":"real","achievement_type":"paper","statistical_year":2025}),
                consumers: &[OutboxConsumer::StatsProjector],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(share_mod_stats::run_projector_tick(&state).await.unwrap(), 1);
        let count_2024: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(year_total), 0)::bigint FROM stat_yearly_totals
             WHERE data_scope='real' AND achievement_type='paper' AND stat_year=2024",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count_2024, 0, "跨年迁移未带旧年份时 has_drift 必须回退全量重算清理旧年份");

        // 硬下架 priority=1 必须立刻失效缓存并返回 503 VIEW_REBUILDING。
        publish(
            &pool,
            "UPDATE achievements SET publication_status='hidden', version=3 WHERE public_id='00000000-0000-0000-0000-000000000201'",
            object_kind::ACHIEVEMENT,
            event_type::ACHIEVEMENT_HIDDEN,
            id(0x201),
            json!({"data_scope":"real","achievement_type":"paper","statistical_year":2025}),
        )
        .await;
        let (status, blocked) = post(&router, stats_uri, q).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{blocked}");
        assert_eq!(blocked["code"], "VIEW_REBUILDING");
    })
    .await;
}

#[tokio::test]
async fn contribution_link_advances_cutoff_without_masking_raw_table_edits() {
    with_scratch_database(|pool| async move {
        use outbox_events::{event_type, object_kind};
        let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
        sqlx::raw_sql(
            "INSERT INTO organizations (public_id, canonical_name, normalized_name, status)
             VALUES ('00000000-0000-0000-0000-000000000401', 'Watermark Org', 'watermark org', 'active');
             INSERT INTO achievements (public_id, type, title, normalized_title, statistical_year,
                 keywords, publication_status, data_scope, updated_at)
             VALUES
                 ('00000000-0000-0000-0000-000000000411', 'paper', 'Paper A', 'paper a', 2025,
                  ARRAY['ai'], 'published', 'real', now() - interval '2 hours'),
                 ('00000000-0000-0000-0000-000000000412', 'patent', 'Patent B', 'patent b', 2025,
                  ARRAY['chip'], 'published', 'real', now() - interval '2 hours');
             INSERT INTO achievement_organizations
                 (achievement_id, organization_id, raw_organization_name, role_code, confirmed)
             SELECT a.id, o.id, o.canonical_name, 'affiliation', true
             FROM achievements a CROSS JOIN organizations o
             WHERE o.public_id = '00000000-0000-0000-0000-000000000401';",
        )
        .execute(&pool)
        .await
        .unwrap();

        share_mod_stats::rebuild_statistics(&pool).await.unwrap();
        // 将 cutoff_at 锚定在 1 小时前，模拟已有历史统计基线。
        sqlx::query(
            "UPDATE stat_summary_meta SET cutoff_at = now() - interval '1 hour'
             WHERE summary_key IN ('stats:real', 'stats:mixed')",
        )
        .execute(&pool)
        .await
        .unwrap();

        // 1. paper 与 patent 的 contribution_link 同事务推进 achievements.updated_at：
        // 消费后 stat_summary_meta.cutoff_at 必须同步推进且不重写预聚合表。
        sqlx::raw_sql(
            "ALTER TABLE stat_org_yearly ADD CHECK (false) NOT VALID;
             ALTER TABLE stat_keyword_yearly ADD CHECK (false) NOT VALID;",
        )
        .execute(&pool)
        .await
        .unwrap();

        for (aid, ty) in [(id(0x411), "paper"), (id(0x412), "patent")] {
            let mut tx = pool.begin().await.unwrap();
            sqlx::query("UPDATE achievements SET updated_at = now() WHERE public_id = $1")
                .bind(aid)
                .execute(&mut *tx)
                .await
                .unwrap();
            share_storage::publish_outbox_in_tx(
                &mut tx,
                share_storage::OutboxEventInput {
                    object_kind: object_kind::ACHIEVEMENT,
                    object_public_id: aid,
                    object_version: 2,
                    event_type: event_type::ACHIEVEMENT_UPSERTED,
                    priority: outbox_events::PRIORITY_NORMAL,
                    payload: json!({"data_scope": "real", "achievement_type": ty, "change_kind": "contribution_link"}),
                    consumers: &[OutboxConsumer::StatsProjector],
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        assert_eq!(share_mod_stats::run_projector_tick(&state).await.unwrap(), 2);

        let behind: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM achievements a
             WHERE a.publication_status = 'published' AND a.data_scope = 'real'
               AND a.updated_at > (SELECT cutoff_at FROM stat_summary_meta WHERE summary_key = 'stats:real')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(behind, 0, "contribution_link 消费后 cutoff_at 必须覆盖本批成果的 updated_at");

        // 2. 若另有成果绕过 outbox 裸 SQL 修改（updated_at > cutoff_at），
        // 后续 contribution_link 严禁把 cutoff_at 推过该裸改时间，必须保留实时回退保护。
        let before_cutoff: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
            "SELECT cutoff_at FROM stat_summary_meta WHERE summary_key = 'stats:real'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE achievements SET keywords = ARRAY['bare-edit'], updated_at = $2 + interval '5 seconds'
             WHERE public_id = $1",
        )
        .bind(id(0x412))
        .bind(before_cutoff)
        .execute(&pool)
        .await
        .unwrap();

        let mut tx = pool.begin().await.unwrap();
        sqlx::query("UPDATE achievements SET updated_at = $2 + interval '10 seconds' WHERE public_id = $1")
            .bind(id(0x411))
            .bind(before_cutoff)
            .execute(&mut *tx)
            .await
            .unwrap();
        share_storage::publish_outbox_in_tx(
            &mut tx,
            share_storage::OutboxEventInput {
                object_kind: object_kind::ACHIEVEMENT,
                object_public_id: id(0x411),
                object_version: 3,
                event_type: event_type::ACHIEVEMENT_UPSERTED,
                priority: outbox_events::PRIORITY_NORMAL,
                payload: json!({"data_scope": "real", "achievement_type": "paper", "change_kind": "contribution_link"}),
                consumers: &[OutboxConsumer::StatsProjector],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(share_mod_stats::run_projector_tick(&state).await.unwrap(), 1);
        let after_cutoff: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
            "SELECT cutoff_at FROM stat_summary_meta WHERE summary_key = 'stats:real'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            after_cutoff, before_cutoff,
            "存在绕过 outbox 的裸改记录时，contribution_link 不得误推进 cutoff_at"
        );
    })
    .await;
}
