mod support;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use share_core::{AppState, request_id_and_no_store_middleware};
use share_domain::{OutboxConsumer, outbox_events};
use share_mod_stats::router;
use share_storage::AppConfig;
use sqlx::PgPool;
use support::with_scratch_database;
use tower::ServiceExt;
use uuid::Uuid;

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

async fn call(app: &axum::Router, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(response.headers().contains_key("x-request-id"));
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

#[tokio::test]
async fn path_and_edge_evidence_follow_published_papers() {
    with_scratch_database(check_published_papers).await;
}

async fn check_published_papers(pool: PgPool) {
    let [a, b, c] = [1, 2, 3].map(id);
    let papers = [
        (101, vec![a, b]),
        (102, vec![a, b]),
        (103, vec![b, c]),
        (104, vec![c]),
    ];
    for scholar in [a, b, c] {
        sqlx::query("INSERT INTO scholars (public_id, name, normalized_name, publication_status) VALUES ($1, $2, $2, 'published')")
            .bind(scholar).bind(scholar.to_string()).execute(&pool).await.unwrap();
    }
    for (paper, authors) in papers {
        let paper_id: i64 = sqlx::query_scalar(
            "INSERT INTO achievements (public_id, type, title, normalized_title, publication_status)
             VALUES ($1, 'paper', $2, $2, 'published') RETURNING id",
        )
        .bind(id(paper))
        .bind(format!("fixture-paper-{paper}"))
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
             SELECT $1, id, name, 'author', 'confirmed' FROM scholars WHERE public_id = ANY($2)",
        )
        .bind(paper_id)
        .bind(&authors)
        .execute(&pool)
        .await
        .unwrap();
    }

    let state = AppState::new(pool.clone(), AppConfig::from_env().unwrap());
    assert_eq!(
        share_mod_stats::run_projector_tick(&state).await.unwrap(),
        0
    );
    let app = axum::Router::new()
        .nest("/api/v1", router())
        .layer(axum::middleware::from_fn(
            request_id_and_no_store_middleware,
        ))
        .with_state(state.clone());
    let path_uri = "/api/v1/collaboration/shortest-path";
    let request_path = json!({"source_scholar_id":a,"target_scholar_id":c,"graph_query":{}});
    let (status, graph) = call(
        &app,
        Method::POST,
        "/api/v1/collaboration/graph",
        json!({"graph_query": {}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{graph}");
    assert_eq!(graph["total_nodes"], 3);
    assert_eq!(graph["total_edges"], 2);
    assert_eq!(graph["nodes"][0]["id"], json!(b));
    let from_graph = json!({
        "source_scholar_id": a, "target_scholar_id": c,
        "graph_query": {"data_version": graph["snapshot_id"]}
    });
    let (status, selected) = call(&app, Method::POST, path_uri, from_graph).await;
    assert_eq!(status, StatusCode::OK, "{selected}");
    assert_eq!(selected["data_version"], graph["data_version"]);
    let invalid_request =
        json!({"source_scholar_id":a,"target_scholar_id":c,"graph_query":{"year_from":null}});
    let (status, error) = call(&app, Method::POST, path_uri, invalid_request).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "INVALID_INPUT");
    let (status, path) = call(&app, Method::POST, path_uri, request_path.clone()).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["ordered_scholar_ids"], json!([a, b, c]));
    assert_eq!(path["edges"][0]["evidence_total"], 2);
    assert_eq!(path["hops"], 2);
    let version = path["data_version"].as_i64().unwrap();
    let evidence_uri = |x, y| {
        format!("/api/v1/collaboration/edges/{x}/{y}/evidence?data_version={version}&page_size=1")
    };
    let (status, first) = call(&app, Method::GET, &evidence_uri(a, b), Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["items"][0]["title"], "fixture-paper-101");
    assert_eq!(first["total"], 2);
    let next = first["next_cursor"].as_str().unwrap();
    let next_uri = format!("{}&cursor={next}", evidence_uri(b, a));
    let (status, second) = call(&app, Method::GET, &next_uri, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["items"][0]["title"], "fixture-paper-102");
    assert_eq!(second["data_version"], version);

    let changed = next_uri.replace("page_size=1", "page_size=2");
    let (status, error) = call(&app, Method::GET, &changed, Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "QUERY_CHANGED");
    let tampered = format!("{next_uri}0");
    let (status, error) = call(&app, Method::GET, &tampered, Value::Null).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["code"], "INVALID_CURSOR");

    let org_id: i64 = sqlx::query_scalar(
        "INSERT INTO organizations (public_id, canonical_name, normalized_name)
         VALUES ($1, 'Fixture university', 'fixture university') RETURNING id",
    )
    .bind(id(201))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE contributions c SET affiliation_org_id = $1
         FROM achievements a, scholars s
         WHERE c.achievement_id = a.id AND c.scholar_id = s.id
           AND (s.public_id, a.public_id) IN (($2, $3), ($4, $5), ($6, $7))",
    )
    .bind(org_id)
    .bind(a)
    .bind(id(101))
    .bind(b)
    .bind(id(102))
    .bind(c)
    .bind(id(104))
    .execute(&pool)
    .await
    .unwrap();
    let filters = json!({"organization_ids":[id(201)]});
    let scoped = json!({"source_scholar_id":a,"target_scholar_id":c,"graph_query":filters});
    let (status, path) = call(&app, Method::POST, path_uri, scoped).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(path["ordered_scholar_ids"], json!([a, b, c]));
    assert_eq!(path["edges"][0]["evidence_total"], 2);

    sqlx::query("UPDATE achievements SET publication_status = 'hidden' WHERE public_id = $1")
        .bind(id(103))
        .execute(&pool)
        .await
        .unwrap();
    let (status, evidence) = call(&app, Method::GET, &evidence_uri(b, c), Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{evidence}");
    assert_eq!(evidence["items"], json!([]));
    assert_eq!(evidence["visibility_adjusted"], true);
    assert_eq!(evidence["removed_in_page"], 1);
    let reused = json!({
        "source_scholar_id": a, "target_scholar_id": c,
        "graph_query": {"data_version": version.to_string()}
    });
    let (status, updated) = call(&app, Method::POST, path_uri, reused).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["found"], false);
    assert_eq!(updated["data_version"], version);
    let (status, updated) = call(&app, Method::POST, path_uri, request_path).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["found"], false);

    // AC29: use the simulated scope so the long chain does not affect the real-paper fixture.
    sqlx::raw_sql(
        "INSERT INTO scholars (public_id, name, normalized_name, data_scope, publication_status)
         SELECT ('00000000-0000-0000-0000-' || lpad(to_hex(i),12,'0'))::uuid,
                'Chain scholar ' || i, 'chain-scholar-' || i, 'simulated', 'published'
         FROM generate_series(1001,1250) AS i;
         INSERT INTO achievements (public_id, type, title, normalized_title, data_scope, publication_status)
         SELECT ('00000000-0000-0000-0000-' || lpad(to_hex(i),12,'0'))::uuid,
                'paper', 'Chain paper ' || i, 'chain-paper-' || i, 'simulated', 'published'
         FROM generate_series(3001,3249) AS i;
         INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, status)
         SELECT a.id, s.id, s.name, 'author', 'confirmed'
         FROM generate_series(1001,1249) AS i
         JOIN achievements a ON a.normalized_title = 'chain-paper-' || (i + 2000)
         JOIN scholars s ON s.normalized_name IN ('chain-scholar-' || i, 'chain-scholar-' || (i + 1));
         INSERT INTO coauthor_edge_evidences (scholar_a_id, scholar_b_id, achievement_id, data_scope)
         SELECT min(c.scholar_id), max(c.scholar_id), a.id, 'simulated'
         FROM achievements a JOIN contributions c ON c.achievement_id = a.id
         WHERE a.data_scope = 'simulated'
         GROUP BY a.id;
         ANALYZE",
    )
    .execute(&pool)
    .await
    .unwrap();
    let long_path = json!({
        "source_scholar_id": id(1001), "target_scholar_id": id(1250),
        "graph_query": {"data_scope":"simulated"}
    });
    let (status, long) = call(&app, Method::POST, path_uri, long_path).await;
    assert_eq!(status, StatusCode::OK, "{long}");
    assert_eq!(long["hops"], 249);
    assert_eq!(long["ordered_scholar_ids"].as_array().unwrap().len(), 250);
    assert_eq!(long["edges"].as_array().unwrap().len(), 249);
    assert_eq!(long["graph_omitted"], true);
    assert!(long["display_graph"].is_null());

    let stats_uri = "/api/v1/statistics/query";
    sqlx::raw_sql(
        "UPDATE achievements SET statistical_year = 2024, keywords = ARRAY['rust','sql','rust']
         WHERE normalized_title = 'fixture-paper-101';
         UPDATE achievements SET statistical_year = 2024, keywords = ARRAY['rust','sql','web']
         WHERE normalized_title = 'fixture-paper-102';
         INSERT INTO achievements (type, title, normalized_title, statistical_year, publication_status)
         VALUES ('paper','Empty keywords','empty-keywords',2024,'published');
         INSERT INTO organizations (canonical_name, normalized_name)
         VALUES ('Two','fixture-two'), ('Three','fixture-three');
         INSERT INTO achievement_organizations (achievement_id, organization_id, raw_organization_name, role_code, confirmed)
         SELECT a.id, o.id, o.canonical_name, 'affiliation', true
         FROM achievements a CROSS JOIN organizations o
         WHERE (a.normalized_title IN ('fixture-paper-101', 'fixture-paper-102')
                AND o.normalized_name IN ('fixture university','fixture-two'))
            OR (a.normalized_title = 'fixture-paper-104' AND o.normalized_name = 'fixture-three');
         INSERT INTO topics (system, system_version, code, name)
         VALUES ('topic','topic-v1','parent','Parent');
         INSERT INTO topics (system, system_version, code, name, parent_id)
         SELECT 'topic','topic-v1', children.code, children.code, p.id FROM topics p
         CROSS JOIN (VALUES ('child-a'),('child-b')) AS children(code) WHERE p.code = 'parent';
         INSERT INTO achievement_classifications (achievement_id,topic_id)
         SELECT a.id,t.id FROM achievements a CROSS JOIN topics t
         WHERE a.normalized_title = 'fixture-paper-101' AND t.code IN ('child-a','child-b')",
    ).execute(&pool).await.unwrap();

    let (status, result) = call(
        &app,
        Method::POST,
        stats_uri,
        json!({"statistics_query":{"statistic":"institution_ranking","top_n":2}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["total_achievements"], 4);
    assert_eq!(result["unknown_year_count"], 1);
    assert_eq!(result["unknown_organization_count"], 1);
    assert_eq!(result["has_more"], true);
    let rows = result["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row["rank"] == 1 && row["count"] == 2));
    // AC27: equal ranks are ordered by ID, and the next one is third.
    assert!(rows[0]["organization_id"].as_str() < rows[1]["organization_id"].as_str());
    let third = json!({"statistics_query":{"statistic":"institution_ranking","top_n":3}});
    let (_, result) = call(&app, Method::POST, stats_uri, third).await;
    assert_eq!(result["rows"][2]["rank"], 3, "{result}");
    assert_eq!(result["has_more"], false);

    let (status, result) = call(
        &app,
        Method::POST,
        stats_uri,
        json!({"statistics_query":{"statistic":"topic_distribution"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let rows = result["rows"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|row| row["name"] == "Parent" && row["count"] == 1)
    );
    assert!(
        rows.iter()
            .any(|row| row["topic_id"].is_null() && row["count"] == 3)
    );

    let (status, result) = call(
        &app,
        Method::POST,
        stats_uri,
        json!({"statistics_query":{"statistic":"keyword_trend","top_n":2}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["keyword_coverage"], 0.5);
    let rows = result["rows"].as_array().unwrap();
    assert_eq!(rows[0]["keyword"], "rust");
    assert_eq!(rows[1]["keyword"], "sql");
    assert!(
        rows.iter()
            .all(|row| row["year_total"] == 3 && row["rank"] == 1 && row["count"] == 2)
    );
    // AC51: the fixed limit hides the third keyword, whose rank is 3.
    assert_eq!(rows.len(), 2);
    assert_eq!(result["has_more"], true);
    let third = json!({"statistics_query":{"statistic":"keyword_trend","top_n":3}});
    let (_, result) = call(&app, Method::POST, stats_uri, third).await;
    assert_eq!(result["rows"][2]["keyword"], "web", "{result}");
    assert_eq!(result["rows"][2]["rank"], 3);

    let absorbed_org: Uuid = sqlx::query_scalar(
        "UPDATE organizations SET status = 'merged', merged_into_id = $1
         WHERE normalized_name = 'fixture-two' RETURNING public_id",
    )
    .bind(org_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let ranking_for = |organization| {
        json!({
            "statistics_query":{"statistic":"institution_ranking","organization_ids":[organization]}
        })
    };
    let (status, ranking) = call(&app, Method::POST, stats_uri, ranking_for(absorbed_org)).await;
    assert_eq!(status, StatusCode::OK, "{ranking}");
    assert_eq!(ranking["total_achievements"], 2);
    assert_eq!(ranking["rows"][0]["organization_id"], json!(id(201)));
    assert_eq!(ranking["rows"][0]["count"], 2);

    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "UPDATE achievements SET publication_status = 'hidden', version = 2 WHERE public_id = $1",
    )
    .bind(id(101))
    .execute(&mut *tx)
    .await
    .unwrap();
    let event = share_storage::publish_outbox_in_tx(
        &mut tx,
        share_storage::OutboxEventInput {
            object_kind: outbox_events::object_kind::ACHIEVEMENT,
            object_public_id: id(101),
            object_version: 2,
            event_type: outbox_events::event_type::ACHIEVEMENT_HIDDEN,
            priority: outbox_events::PRIORITY_VISIBILITY_TIGHTEN,
            payload: json!({"data_scope":"real","affected_years":[2024],
                        "affected_org_ids":[id(201)],"affected_topic_ids":[]}),
            consumers: &[
                OutboxConsumer::StatsProjector,
                OutboxConsumer::SearchProjector,
            ],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (status, result) = call(&app, Method::POST, stats_uri, ranking_for(absorbed_org)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{result}");
    assert_eq!(result["code"], "VIEW_REBUILDING");
    let (status, result) = call(
        &app, Method::POST, stats_uri,
        json!({"statistics_query":{"statistic":"institution_ranking","year_from":2022,"year_to":2022}}),
    ).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["total_achievements"], 0);

    let projection_sql = "SELECT data_version, (SELECT count(*) FROM coauthor_edge_evidences)
                          FROM stat_summary_meta WHERE summary_key = 'stats:real'";
    let committed_projection: (i64, i64) = sqlx::query_as(projection_sql)
        .fetch_one(&pool)
        .await
        .unwrap();
    let deliveries_sql = "SELECT consumer_name, status, processed_at IS NOT NULL
                          FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id = d.outbox_event_id
                          WHERE e.public_id = $1 ORDER BY consumer_name";
    sqlx::query(
        "ALTER TABLE outbox_consumer_deliveries ADD CONSTRAINT fixture_reject_ack
         CHECK (status <> 'succeeded') NOT VALID",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = share_mod_stats::run_projector_tick(&state)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("fixture_reject_ack"), "{error}");
    assert_eq!(
        sqlx::query_as::<_, (i64, i64)>(projection_sql)
            .fetch_one(&pool)
            .await
            .unwrap(),
        committed_projection
    );
    let deliver = |consumer: &str, status: &str, processed| {
        (consumer.to_owned(), status.to_owned(), processed)
    };
    let search_pending = deliver("search_projector", "pending", false);
    assert_eq!(
        sqlx::query_as::<_, (String, String, bool)>(deliveries_sql)
            .bind(event)
            .fetch_all(&pool)
            .await
            .unwrap(),
        [
            search_pending.clone(),
            deliver("stats_projector", "pending", false)
        ]
    );
    sqlx::query("ALTER TABLE outbox_consumer_deliveries DROP CONSTRAINT fixture_reject_ack")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        share_mod_stats::run_projector_tick(&state).await.unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_as::<_, (String, String, bool)>(deliveries_sql)
            .bind(event)
            .fetch_all(&pool)
            .await
            .unwrap(),
        [
            search_pending,
            deliver("stats_projector", "succeeded", true)
        ]
    );
    let (status, result) = call(&app, Method::POST, stats_uri, ranking_for(absorbed_org)).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["total_achievements"], 1);
    assert_eq!(result["rows"][0]["count"], 1);
    let (status, result) = call(
        &app,
        Method::POST,
        stats_uri,
        json!({"statistics_query":{"statistic":"institution_ranking"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["total_achievements"], 3);
    assert!(!result["affected_partitions_rebuilt_at"].is_null());
    let paper_101_edges: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM coauthor_edge_evidences e
         JOIN achievements a ON a.id = e.achievement_id
         WHERE a.public_id = $1",
    )
    .bind(id(101))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(paper_101_edges, 0);
    let projected_edges: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM coauthor_edge_evidences WHERE data_scope = 'real'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    // Paper 101 was incrementally removed; paper 103 was hidden via raw SQL without an outbox event.
    assert_eq!(projected_edges, 2);
    assert_eq!(
        share_mod_stats::run_projector_tick(&state).await.unwrap(),
        0
    );

    let refreshed_projection: (i64, i64) = sqlx::query_as(projection_sql)
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let legacy_event = share_storage::publish_outbox_in_tx(
        &mut tx,
        share_storage::OutboxEventInput {
            object_kind: outbox_events::object_kind::ACHIEVEMENT,
            object_public_id: id(101),
            object_version: 3,
            event_type: outbox_events::event_type::ACHIEVEMENT_HIDDEN,
            priority: outbox_events::PRIORITY_VISIBILITY_TIGHTEN,
            payload: json!({"data_scope":"real"}),
            consumers: &[OutboxConsumer::StatsProjector],
        },
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO stat_summary_meta (summary_key, data_scope, data_version)
         SELECT 'stats:event:' || id, 'mixed', $2 FROM outbox_events WHERE public_id = $1",
    )
    .bind(legacy_event)
    .bind(refreshed_projection.0)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        share_mod_stats::run_projector_tick(&state).await.unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_as::<_, (String, String, bool)>(deliveries_sql)
            .bind(legacy_event)
            .fetch_all(&pool)
            .await
            .unwrap(),
        [deliver("stats_projector", "succeeded", true)]
    );
    assert_eq!(
        sqlx::query_as::<_, (i64, i64)>(projection_sql)
            .fetch_one(&pool)
            .await
            .unwrap(),
        refreshed_projection
    );
}
