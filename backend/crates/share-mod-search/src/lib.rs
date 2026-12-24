//! 模块 `share-mod-search`（OpenSpec Change: `openspec/changes/04-search-projection/`）
//! 职责：OpenSearch 检索投影、加权 BM25、PIT 与逐页核对
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

mod cursor;
mod error;
mod handlers;
mod mock;
mod opensearch_index;
mod pg_authority;
mod policy;
mod ports;
mod projector;
mod query;
mod rank;
mod response;
mod service;
mod text;
mod visibility;

pub use cursor::{SearchCursorPayload, decode_cursor, encode_cursor};
pub use error::{
    cursor_expired, invalid_argument, invalid_cursor, not_found, query_changed,
    search_backend_unavailable,
};
pub use mock::{InMemorySearchBackend, MockAchievementDoc, MockScholarDoc};
pub use opensearch_index::OpenSearchIndex;
pub use pg_authority::PgAuthorityStore;
pub use policy::{
    HTTP_AUTH, HTTP_IDEMPOTENT, HTTP_MAY_WRITE_AUTHORITY_TABLES, HTTP_OPERATIONS,
    HTTP_READ_PATH_EMITS_AUDIT, HTTP_REQUIRES_IDEMPOTENCY_KEY, SEARCH_PROJECTOR_CONSUMER,
};
pub use ports::{
    AchievementSearchHits, AuthorityAchievementRecord, AuthorityScholarRecord, AuthorityStore,
    IndexedAchievementHit, IndexedScholarHit, ScholarSearchHits, SearchIndex, SearchServices,
    SnapshotStats, UnimplementedAuthorityStore, UnimplementedSearchIndex,
};
pub use query::{
    OrganizationRole, SearchMode, SearchQuery, SearchQueryBody, SearchSort,
};
pub use rank::{
    AchievementSortInput, AchievementSortKey, HitLevel, ScholarSortInput, ScholarSortKey,
    achievement_hit_level, achievement_sort_key, scholar_hit_level, scholar_sort_key,
};
pub use response::{
    PUBLIC_ACHIEVEMENT_KEYS, PUBLIC_SCHOLAR_KEYS, strip_to_public_achievement,
    strip_to_public_scholar,
};
pub use text::{ParsedQueryText, normalize_title_for_match, parse_query_text, try_canonicalize_doi};
pub use visibility::{
    VisibilityPage, achievement_publicly_listed, filter_achievement_page, filter_scholar_page,
    scholar_publicly_listed,
};

use axum::{
    Extension, Router,
    routing::{get, post},
};
use share_core::{AppError, AppState};
use std::sync::Arc;

pub const MODULE_ID: &str = "04-search-projection";

/// 挂载至 `/api/v1` 下的模块子路由（独立挂载时从 `AppState` 装配服务）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/search/achievements", post(handlers::search_achievements))
        .route("/search/scholars", post(handlers::search_scholars))
        .route(
            "/achievements/{achievement_id}",
            get(handlers::get_achievement),
        )
        .route("/scholars/{scholar_id}", get(handlers::get_scholar))
        .route(
            "/scholars/{scholar_id}/achievements/search",
            post(handlers::list_scholar_achievements),
        )
}

/// 所有检索路由共用同一组服务，测试时可注入模拟实现。
pub fn router_with_services(services: SearchServices) -> Router<AppState> {
    router().layer(Extension(Arc::new(services)))
}

/// 由 `apps/share-projector` 循环调用的 `search_projector` Outbox 消费 tick。
pub async fn run_projector_tick(state: &AppState) -> Result<usize, AppError> {
    projector::run_projector_tick(state).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use serde_json::{Value, json};
    use share_core::request_id_and_no_store_middleware;
    use share_domain::{AchievementStatus, DataScope, ScholarStatus};
    use share_storage::AppConfig;
    use tower::ServiceExt;
    use uuid::Uuid;

    fn test_config() -> AppConfig {
        AppConfig {
            app_env: "test".to_string(),
            api_host: "127.0.0.1".to_string(),
            api_port: 0,
            app_secret: "test-app-secret-for-search-module-p0".to_string(),
            public_base_url: None,
            trust_proxy_headers: false,
            database_url: "postgres://unused:unused@127.0.0.1:1/share".to_string(),
            opensearch_url: "http://127.0.0.1:9200".to_string(),
            opensearch_works_index: "share_works".to_string(),
            opensearch_scholars_index: "share_scholars".to_string(),
            s3_endpoint: None,
            s3_region: "us-east-1".to_string(),
            s3_access_key: None,
            s3_secret_key: None,
            s3_bucket_raw_sources: "share-raw-sources".to_string(),
            s3_bucket_claim_proofs: "share-claim-proofs".to_string(),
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

    fn test_app_with(services: SearchServices) -> Router {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://unused:unused@127.0.0.1:1/share")
            .expect("lazy pool");
        let state = AppState::new(pool, test_config());
        Router::new()
            .nest("/api/v1", router_with_services(services))
            .layer(axum::middleware::from_fn(request_id_and_no_store_middleware))
            .with_state(state)
    }

    fn test_app() -> Router {
        // 单元测默认注入未实现端口，避免误连本机已启动的中间件。
        test_app_with(SearchServices::unimplemented())
    }

    async fn post_json_app(app: Router, uri: &str, body: &str) -> (StatusCode, String) {
        let req = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    async fn post_json(uri: &str, body: &str) -> (StatusCode, String) {
        post_json_app(test_app(), uri, body).await
    }

    fn ach_summary(id: Uuid, title: &str, year: i32) -> Value {
        json!({
            "id": id,
            "type": "paper",
            "title": title,
            "statistical_year": year,
            "authors_display": ["A"],
            "confirmed_scholar_ids": [],
            "organization_roles": [],
            "source_names": ["openalex"],
            "data_scope": "real",
            "missing_fields": []
        })
    }

    fn ach_detail(id: Uuid, title: &str, year: i32, private: bool) -> Value {
        let mut v = json!({
            "id": id,
            "type": "paper",
            "title": title,
            "statistical_year": year,
            "date_precision": "year",
            "data_scope": "real",
            "type_details": {},
            "identifiers": {},
            "authors_display": ["A"],
            "confirmed_scholars": [],
            "organization_relations": [],
            "classifications": [],
            "keywords": [],
            "source_refs": [],
            "updated_at": "2024-01-01T00:00:00Z"
        });
        if private {
            v.as_object_mut().unwrap().insert(
                "quality_notes".into(),
                json!("internal quality remark"),
            );
            v.as_object_mut()
                .unwrap()
                .insert("field_decisions".into(), json!([{"field":"title"}]));
        }
        v
    }

    fn seed_achievement(
        backend: &InMemorySearchBackend,
        id: Uuid,
        title: &str,
        year: i32,
        orgs: &[Uuid],
        scholars: &[Uuid],
        status: AchievementStatus,
    ) {
        backend.upsert_achievement(MockAchievementDoc {
            public_id: id,
            title: title.to_string(),
            year: Some(year),
            organization_ids: orgs.to_vec(),
            confirmed_scholar_ids: scholars.to_vec(),
            status,
            data_scope: DataScope::Real,
            summary: {
                let mut summary = ach_summary(id, title, year);
                summary["confirmed_scholar_ids"] = json!(scholars);
                summary
            },
            detail_body: ach_detail(id, title, year, true),
            replacement_ids: vec![],
            public_message: None,
        });
    }

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "04-search-projection");
        let _r: Router<AppState> = router();
        fn assert_authority<T: AuthorityStore>() {}
        fn assert_index<T: SearchIndex>() {}
        assert_authority::<PgAuthorityStore>();
        assert_index::<OpenSearchIndex>();
        let _ = OpenSearchIndex::from_config(&test_config());
    }

    #[tokio::test]
    async fn search_achievements_rejects_unknown_field_422() {
        let (status, body) = post_json(
            "/api/v1/search/achievements",
            r#"{"search_query":{"mode":"achievement","extra":1}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("INVALID_ARGUMENT"));
    }

    #[tokio::test]
    async fn search_scholars_rejects_wrong_mode_422() {
        let (status, body) = post_json(
            "/api/v1/search/scholars",
            r#"{"search_query":{"mode":"achievement"}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("INVALID_ARGUMENT"));
    }

    #[tokio::test]
    async fn search_achievements_rejects_damaged_cursor_400() {
        let (status, body) = post_json(
            "/api/v1/search/achievements",
            r#"{"search_query":{"mode":"achievement","cursor":"not-a-cursor"}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("INVALID_CURSOR"));
    }

    #[tokio::test]
    async fn search_achievements_valid_request_returns_503_until_backend_ready() {
        let (status, body) = post_json(
            "/api/v1/search/achievements",
            r#"{"search_query":{"mode":"achievement","q":"graph"}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("SEARCH_BACKEND_UNAVAILABLE"));
    }

    #[tokio::test]
    async fn get_achievement_without_backend_returns_503() {
        let app = test_app();
        let id = Uuid::nil();
        let req = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/achievements/{id}?data_scope=real"))
            .body(Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    /// AC11（mock）：同一快照翻页期间新增文档，不改变原 total / 顺序。
    #[tokio::test]
    async fn ac11_snapshot_pagination_stable_under_insert() {
        let backend = InMemorySearchBackend::new();
        let ids: Vec<Uuid> = (0..10).map(|_| Uuid::new_v4()).collect();
        for (i, id) in ids.iter().enumerate() {
            seed_achievement(
                &backend,
                *id,
                &format!("Paper {i}"),
                2020 + i as i32,
                &[],
                &[],
                AchievementStatus::Published,
            );
        }
        let app = test_app_with(backend.clone().services());

        let (status, body) = post_json_app(
            app.clone(),
            "/api/v1/search/achievements",
            r#"{"search_query":{"mode":"achievement","page_size":5}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let page1: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(page1["total"], 10);
        assert_eq!(page1["results"].as_array().unwrap().len(), 5);
        let snapshot = page1["snapshot_id"].as_str().unwrap().to_string();
        let cursor = page1["next_cursor"].as_str().unwrap().to_string();
        let query: SearchQuery = serde_json::from_value(json!({
            "mode": "achievement", "page_size": 5
        })).unwrap();
        let payload = decode_cursor(
            &test_config().app_secret, &cursor, &query.fingerprint(), chrono::Utc::now(),
        ).unwrap();
        assert_eq!(payload.total, Some(10));
        assert!(payload.stats.is_some());
        let order1: Vec<String> = page1["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_string())
            .collect();

        // 翻页期间新增一项
        let new_id = Uuid::new_v4();
        seed_achievement(
            &backend,
            new_id,
            "Paper NEW",
            2030,
            &[],
            &[],
            AchievementStatus::Published,
        );

        let (status, body) = post_json_app(
            app.clone(),
            "/api/v1/search/achievements",
            &format!(
                r#"{{"search_query":{{"mode":"achievement","page_size":5,"cursor":"{cursor}"}}}}"#
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let page2: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(page2["total"], 10);
        assert_eq!(page2["snapshot_id"], snapshot);
        assert_eq!(page2["expires_at"], page1["expires_at"]);
        assert_eq!(page2["results"].as_array().unwrap().len(), 5);
        let order2: Vec<String> = page2["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_string())
            .collect();
        assert!(order1.iter().all(|id| !order2.contains(id)));
        assert!(!order2.iter().any(|id| id == &new_id.to_string()));

        // 新查询可见新增
        let (status, body) = post_json_app(
            app,
            "/api/v1/search/achievements",
            r#"{"search_query":{"mode":"achievement","page_size":20}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let fresh: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(fresh["total"], 11);
    }

    /// AC13（mock）：机构+年份联合筛选；同名分行；代表成果最多 2 条。
    #[tokio::test]
    async fn ac13_org_year_filter_and_representative_max2() {
        let backend = InMemorySearchBackend::new();
        let org = Uuid::new_v4();
        let other_org = Uuid::new_v4();
        let s1 = Uuid::new_v4();
        let s2 = Uuid::new_v4();

        let a1 = Uuid::new_v4();
        let a2 = Uuid::new_v4();
        let a3 = Uuid::new_v4();
        let rep = |ids: &[Uuid]| {
            ids.iter()
                .map(|id| ach_detail(*id, "rep", 2022, false))
                .collect::<Vec<_>>()
        };

        backend.upsert_scholar(MockScholarDoc {
            public_id: s1,
            name: "Zhang Wei".into(),
            organization_ids: vec![org],
            years: vec![2020, 2021, 2022],
            status: ScholarStatus::Published,
            data_scope: DataScope::Real,
            summary: json!({
                "id": s1,
                "name": "Zhang Wei",
                "source_affiliation_and_years": ["OrgA/2020"],
                "representative_achievements": rep(&[a2, a1, a3]),
                "claim_state": "unclaimed",
                "portal_url": "/scholars/s1",
                "missing_fields": []
            }),
            detail_body: json!({"id": s1, "name": "Zhang Wei", "aliases": [], "biography": "", "data_scope": "real", "updated_at": "2024-01-01T00:00:00Z", "missing_fields": []}),
            replacement_ids: vec![],
            public_message: None,
            confirmed_link_edges: vec![],
        });
        backend.upsert_scholar(MockScholarDoc {
            public_id: s2,
            name: "Zhang Wei".into(),
            organization_ids: vec![other_org],
            years: vec![2018],
            status: ScholarStatus::Published,
            data_scope: DataScope::Real,
            summary: json!({
                "id": s2,
                "name": "Zhang Wei",
                "source_affiliation_and_years": ["OrgB/2018"],
                "representative_achievements": [],
                "claim_state": "unclaimed",
                "portal_url": "/scholars/s2",
                "missing_fields": []
            }),
            detail_body: json!({"id": s2, "name": "Zhang Wei", "aliases": [], "biography": "", "data_scope": "real", "updated_at": "2024-01-01T00:00:00Z", "missing_fields": []}),
            replacement_ids: vec![],
            public_message: None,
            confirmed_link_edges: vec![],
        });

        seed_achievement(
            &backend,
            a1,
            "Work A",
            2021,
            &[org],
            &[s1],
            AchievementStatus::Published,
        );
        seed_achievement(
            &backend,
            a2,
            "Work B",
            2022,
            &[org],
            &[s1],
            AchievementStatus::Published,
        );
        seed_achievement(
            &backend,
            a3,
            "Work C",
            2019,
            &[org],
            &[s1],
            AchievementStatus::Published,
        );

        let app = test_app_with(backend.clone().services());
        let body = format!(
            r#"{{"search_query":{{"mode":"scholar","q":"Zhang","organization_ids":["{org}"],"year_from":2020,"year_to":2022}}}}"#
        );
        let (status, resp) =
            post_json_app(app.clone(), "/api/v1/search/scholars", &body).await;
        assert_eq!(status, StatusCode::OK);
        let page: Value = serde_json::from_str(&resp).unwrap();
        let results = page["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["id"], s1.to_string());
        assert_eq!(
            results[0]["representative_achievements"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        let list_body = r#"{"search_query":{"mode":"achievement","year_from":2020,"year_to":2022}}"#;
        let (status, resp) = post_json_app(
            app.clone(),
            &format!("/api/v1/scholars/{s1}/achievements/search"),
            list_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let listed: Value = serde_json::from_str(&resp).unwrap();
        // 联合年份：2019 的 C 不应出现
        let titles: Vec<&str> = listed["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["title"].as_str().unwrap())
            .collect();
        assert!(titles.contains(&"Work A"));
        assert!(titles.contains(&"Work B"));
        assert!(!titles.contains(&"Work C"));

        // 索引尚有两项代表成果，两端都公开，但符合联合条件的署名已撤销。
        for (id, year) in [(a1, 2021), (a2, 2022)] {
            seed_achievement(
                &backend,
                id,
                "撤销关联",
                year,
                &[org],
                &[],
                AchievementStatus::Published,
            );
        }
        let (status, resp) = post_json_app(app, "/api/v1/search/scholars", &body).await;
        assert_eq!(status, StatusCode::OK);
        let page: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(page["results"], json!([]));
        assert_eq!(page["total"], 1);
        assert_eq!(page["removed_in_page"], 1);
    }

    #[tokio::test]
    async fn portal_order_applies_before_pagination() {
        let backend = InMemorySearchBackend::new();
        let app = test_app_with(backend.clone().services());
        let sid = Uuid::new_v4();
        let portal = format!("/api/v1/scholars/{sid}/achievements/search");
        let pinned = Uuid::new_v4();
        let recent = Uuid::new_v4();
        seed_achievement(&backend, recent, "新作", 2025, &[], &[sid], AchievementStatus::Published);
        seed_achievement(&backend, pinned, "代表作", 2018, &[], &[sid], AchievementStatus::Published);
        let mut scholar = MockScholarDoc {
            public_id: sid, name: "李".into(), organization_ids: vec![], years: vec![],
            status: ScholarStatus::Published, data_scope: DataScope::Real,
            summary: json!({}), detail_body: json!({"ordered_achievement_ids":[pinned]}),
            replacement_ids: vec![], public_message: None, confirmed_link_edges: vec![],
        };
        backend.upsert_scholar(scholar.clone());
        let mut body = json!({"search_query":{"mode":"achievement","page_size":1}});
        let (_, page) = post_json_app(app.clone(), &portal, &body.to_string()).await;
        let page: Value = serde_json::from_str(&page).unwrap();
        assert_eq!(page["results"][0]["title"], "代表作");
        body["search_query"]["cursor"] = page["next_cursor"].clone();
        let (_, next) = post_json_app(app.clone(), &portal, &body.to_string()).await;
        let next: Value = serde_json::from_str(&next).unwrap();
        assert_eq!(next["results"][0]["title"], "新作");
        assert_eq!(next["next_cursor"], Value::Null);
        scholar.detail_body = json!({"ordered_achievement_ids":[recent]});
        backend.upsert_scholar(scholar);
        assert_eq!(post_json_app(app, &portal, &body.to_string()).await.0, StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn portal_visibility_and_cursor_binding() {
        let backend = InMemorySearchBackend::new();
        let app = test_app_with(backend.clone().services());
        let sid = Uuid::new_v4();
        let portal = format!("/api/v1/scholars/{sid}/achievements/search");
        let body = r#"{"search_query":{"mode":"achievement","page_size":1}}"#;
        assert_eq!(
            post_json_app(app.clone(), &portal, body).await.0,
            StatusCode::NOT_FOUND
        );
        let hidden = Uuid::new_v4();
        let visible = Uuid::new_v4();
        for (id, status) in [
            (hidden, AchievementStatus::Hidden),
            (visible, AchievementStatus::Published),
        ] {
            seed_achievement(&backend, id, "成果", 2024, &[], &[sid], status);
        }
        let mut scholar = MockScholarDoc {
            public_id: sid,
            name: "李".into(),
            organization_ids: vec![],
            years: vec![],
            status: ScholarStatus::Published,
            data_scope: DataScope::Real,
            summary: json!({"id":sid,"representative_achievements":[
                {"id":hidden,"title":"隐藏"}, {"id":visible,"title":"公开"}]}),
            detail_body: json!({}),
            replacement_ids: vec![],
            public_message: None,
            confirmed_link_edges: vec![],
        };
        backend.upsert_scholar(scholar.clone());
        let (_, page) = post_json_app(
            app.clone(),
            "/api/v1/search/scholars",
            r#"{"search_query":{"mode":"scholar"}}"#,
        )
        .await;
        let page: Value = serde_json::from_str(&page).unwrap();
        assert_eq!(
            page["results"][0]["representative_achievements"],
            json!([{"id":visible,"title":"公开"}])
        );
        assert_eq!(page["removed_in_page"], 1);
        assert_eq!(page["visibility_adjusted"], true);
        let (_, page) = post_json_app(app.clone(), &portal, body).await;
        let page: Value = serde_json::from_str(&page).unwrap();
        assert!(page["next_cursor"].is_string());
        let next = json!({"search_query":{"mode":"achievement","page_size":1,"cursor":page["next_cursor"]}}).to_string();
        assert_eq!(
            post_json_app(app.clone(), &portal, &next).await.0,
            StatusCode::OK
        );
        for path in [
            "/api/v1/search/achievements".into(),
            format!("/api/v1/scholars/{}/achievements/search", Uuid::new_v4()),
        ] {
            assert_eq!(
                post_json_app(app.clone(), &path, &next).await.0,
                StatusCode::CONFLICT
            );
        }
        scholar.status = ScholarStatus::Hidden;
        backend.upsert_scholar(scholar);
        assert_eq!(
            post_json_app(app.clone(), &portal, &next).await.0,
            StatusCode::NOT_FOUND
        );
        let (_, page) = post_json_app(
            app,
            "/api/v1/search/achievements",
            r#"{"search_query":{"mode":"achievement"}}"#,
        )
        .await;
        let page: Value = serde_json::from_str(&page).unwrap();
        assert_eq!(page["results"][0]["confirmed_scholar_ids"], json!([]));
        assert_eq!(page["results"][0]["authors_display"], json!(["A"]));
    }

    /// AC09（mock）：同名学者分行；确认前无合并边；确认后只关联指定学者。
    #[tokio::test]
    async fn ac09_same_name_scholars_remain_separate_until_link_confirmed() {
        let backend = InMemorySearchBackend::new();
        let s1 = Uuid::new_v4();
        let s2 = Uuid::new_v4();
        for (id, tag) in [(s1, "a"), (s2, "b")] {
            backend.upsert_scholar(MockScholarDoc {
                public_id: id,
                name: "Li Ming".into(),
                organization_ids: vec![],
                years: vec![2020],
                status: ScholarStatus::Published,
                data_scope: DataScope::Real,
                summary: json!({
                    "id": id,
                    "name": "Li Ming",
                    "source_affiliation_and_years": [tag],
                    "representative_achievements": [],
                    "claim_state": "unclaimed",
                    "portal_url": format!("/scholars/{id}"),
                    "missing_fields": []
                }),
                detail_body: json!({"id": id, "name": "Li Ming", "aliases": [], "biography": "", "data_scope": "real", "updated_at": "2024-01-01T00:00:00Z", "missing_fields": []}),
                replacement_ids: vec![],
                public_message: None,
                confirmed_link_edges: vec![],
            });
        }
        let work = Uuid::new_v4();
        // 确认前：成果尚未确认关联任一学者
        seed_achievement(
            &backend,
            work,
            "Shared Name Paper",
            2020,
            &[],
            &[],
            AchievementStatus::Published,
        );

        let app = test_app_with(backend.clone().services());
        let (status, resp) = post_json_app(
            app.clone(),
            "/api/v1/search/scholars",
            r#"{"search_query":{"mode":"scholar","q":"Li Ming"}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let page: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(page["results"].as_array().unwrap().len(), 2);
        // 确认前：两学者门户成果列表均为空（无同名合并边）
        for sid in [s1, s2] {
            let (st, body) = post_json_app(
                app.clone(),
                &format!("/api/v1/scholars/{sid}/achievements/search"),
                r#"{"search_query":{"mode":"achievement"}}"#,
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            let listed: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(listed["total"], 0);
        }

        // 确认后：仅关联 s1
        seed_achievement(
            &backend,
            work,
            "Shared Name Paper",
            2020,
            &[],
            &[s1],
            AchievementStatus::Published,
        );
        let (st, body) = post_json_app(
            app.clone(),
            &format!("/api/v1/scholars/{s1}/achievements/search"),
            r#"{"search_query":{"mode":"achievement"}}"#,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let listed: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(listed["total"], 1);

        let (st, body) = post_json_app(
            app,
            &format!("/api/v1/scholars/{s2}/achievements/search"),
            r#"{"search_query":{"mode":"achievement"}}"#,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let listed: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(listed["total"], 0);
    }

    /// AC46（mock）：公众 get_achievement 只得 PublicAchievement，不含质量备注/字段决定。
    #[tokio::test]
    async fn ac46_public_get_achievement_strips_private_fields() {
        let backend = InMemorySearchBackend::new();
        let id = Uuid::new_v4();
        seed_achievement(
            &backend,
            id,
            "Public Title",
            2024,
            &[],
            &[],
            AchievementStatus::Published,
        );
        let app = test_app_with(backend.services());
        let req = Request::builder()
            .method("GET")
            .uri(format!("/api/v1/achievements/{id}?data_scope=real"))
            .body(Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["kind"], "detail");
        let ach = body["achievement"].as_object().unwrap();
        assert_eq!(ach.get("title").and_then(|v| v.as_str()), Some("Public Title"));
        assert!(!ach.contains_key("quality_notes"));
        assert!(!ach.contains_key("field_decisions"));
    }

    #[tokio::test]
    async fn visibility_removes_hidden_from_page_without_backfill() {
        let backend = InMemorySearchBackend::new();
        let visible = Uuid::new_v4();
        let hidden = Uuid::new_v4();
        seed_achievement(
            &backend,
            visible,
            "Visible",
            2022,
            &[],
            &[],
            AchievementStatus::Published,
        );
        seed_achievement(
            &backend,
            hidden,
            "Hidden",
            2021,
            &[],
            &[],
            AchievementStatus::Hidden,
        );
        let app = test_app_with(backend.services());
        let (status, body) = post_json_app(
            app,
            "/api/v1/search/achievements",
            r#"{"search_query":{"mode":"achievement","page_size":10}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let page: Value = serde_json::from_str(&body).unwrap();
        // total 仍为查询时刻索引命中（含 hidden）；本页移除不补位
        assert_eq!(page["total"], 2);
        assert_eq!(page["removed_in_page"], 1);
        assert_eq!(page["visibility_adjusted"], true);
        assert_eq!(page["results"].as_array().unwrap().len(), 1);
        assert_eq!(page["results"][0]["id"], visible.to_string());
    }
}
