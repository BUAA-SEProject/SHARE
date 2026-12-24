use super::*;
use crate::{envelope::parse_line, paper::clean_paper};
use serde_json::{Value, json};
use share_storage::AppConfig;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

async fn pool() -> PgPool {
    let config = AppConfig::from_env().expect("local test configuration");
    let options = config
        .database_url
        .parse::<PgConnectOptions>()
        .unwrap()
        .options([("search_path", "pg_temp")]);
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TEMP TABLE data_sources (LIKE public.data_sources INCLUDING ALL);
         CREATE TEMP TABLE collection_tasks (LIKE public.collection_tasks INCLUDING ALL);
         CREATE TEMP TABLE source_records (LIKE public.source_records INCLUDING ALL);
         CREATE TEMP TABLE achievements (LIKE public.achievements INCLUDING ALL);
         CREATE TEMP TABLE scholars (LIKE public.scholars INCLUDING ALL);
         CREATE TEMP TABLE scholar_source_mappings (LIKE public.scholar_source_mappings INCLUDING ALL);
         CREATE TEMP TABLE disambiguation_exclusions (LIKE public.disambiguation_exclusions INCLUDING ALL);
         CREATE TEMP TABLE organization_relations (LIKE public.organization_relations INCLUDING ALL);
         CREATE TEMP TABLE scholar_org_memberships (LIKE public.scholar_org_memberships INCLUDING ALL);
         CREATE TEMP TABLE scholar_name_keys (LIKE public.scholar_name_keys INCLUDING ALL);
         CREATE TEMP TABLE governance_dirty_buckets (LIKE public.governance_dirty_buckets INCLUDING ALL);
         CREATE TEMP TABLE achievement_organizations (LIKE public.achievement_organizations INCLUDING ALL);
         CREATE TEMP TABLE contributions (LIKE public.contributions INCLUDING ALL);
         CREATE TEMP TABLE organizations (LIKE public.organizations INCLUDING ALL);
         CREATE TEMP TABLE organization_source_mappings (LIKE public.organization_source_mappings INCLUDING ALL);
         CREATE TEMP TABLE achievement_classifications (LIKE public.achievement_classifications INCLUDING ALL);
         CREATE TEMP TABLE topics (LIKE public.topics INCLUDING ALL);
         INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,entrypoints,allowed_hosts,use_basis,mapping_version,status)
         VALUES ('openalex','OpenAlex','api',ARRAY['paper'],ARRAY['https://api.openalex.org/works'],ARRAY['api.openalex.org'],'test','v1','enabled');
         INSERT INTO collection_tasks(source_id,data_scope,mapping_version,created_by,status,lease_token,lease_until,started_at)
         VALUES (1,'real','v1',1,'running',gen_random_uuid(),now()+interval '1 hour',now());"
    ).execute(&pool).await.unwrap();
    pool
}

async fn fixture(
    tx: &mut PgTx<'_>,
    key: &str,
    status: &str,
    authors: Value,
) -> (Uuid, Cleaned, SourceRecord) {
    let row = parse_line(
        &serde_json::to_vec(&json!({
            "source":"openalex","kind":"paper","source_record_id":key,
            "source_url":"https://openalex.org/W123","title":"A title",
            "source_fields":{"type":"article","publication_year":2024,"authorships":authors}
        }))
        .unwrap(),
    )
    .unwrap();
    let id:Uuid=sqlx::query_scalar(
        "WITH work AS (INSERT INTO achievements(type,title,normalized_title,publication_status,statistical_year)
            VALUES ('paper','A title','a title',$2,2024) RETURNING id)
         INSERT INTO source_records(source_id,source_record_key,payload_hash,raw_object_key,use_basis,data_scope,rule_version,quality_status,achievement_id,task_id,fetched_at)
         SELECT 1,$1,repeat('a',64),'private','test','real','v1','normalized',id,1,now() FROM work RETURNING public_id")
        .bind(key).bind(status).fetch_one(&mut **tx).await.unwrap();
    let cleaned = Cleaned::Paper(clean_paper(&row, 2026).unwrap());
    (id, cleaned, row)
}

fn author(n: u64) -> Value {
    json!({"author":{"id":format!("https://openalex.org/A{n}"),"display_name":"Example Person"}})
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn strong_ids_are_independent_and_replays_respect_prior_decisions() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    let (s, c, r) = fixture(
        &mut tx,
        "W1",
        "pending_review",
        json!([author(1), author(2), "Example Person"]),
    )
    .await;
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(
        (
            a.contributions,
            a.scholars,
            a.published.len(),
            a.reviews.len()
        ),
        (3, 2, 0, 0)
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM scholar_source_mappings
        WHERE origin_scholar_id=scholar_id AND version=1"
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap(),
        2
    );
    let replay = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(
        (replay.contributions, replay.scholars, replay.reviews.len()),
        (0, 0, 0)
    );
    let (s, c, r) = fixture(&mut tx, "W2", "published", json!([author(2), author(1)])).await;
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!((a.contributions, a.scholars, a.published.len()), (2, 0, 2));
    assert_ne!(a.published[0].0, a.published[1].0);
    sqlx::raw_sql("UPDATE contributions SET status='rejected',version=version+1 WHERE achievement_id=2 AND author_order=1;
        UPDATE scholar_source_mappings SET status=CASE WHEN scholar_id=1 THEN 'rejected' ELSE 'reassigned' END;")
        .execute(&mut *tx).await.unwrap();
    let replay = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(
        (
            replay.contributions,
            replay.scholars,
            replay.published.len()
        ),
        (0, 0, 0)
    );
    let (s, c, r) = fixture(&mut tx, "W3", "published", json!([author(1), author(2)])).await;
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(
        (
            a.contributions,
            a.scholars,
            a.published.len(),
            a.reviews.len()
        ),
        (2, 0, 0, 2)
    );
    let counts:(i64,i64,i64)=sqlx::query_as(
        "SELECT count(*) FILTER(WHERE status='rejected'),count(*) FILTER(WHERE status='unresolved' AND scholar_id IS NULL),
         count(*) FILTER(WHERE status='confirmed') FROM contributions")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(counts, (1, 3, 3));
    tx.rollback().await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM scholars")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn upload_orcid_and_ambiguous_names_cannot_claim_identity() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    sqlx::raw_sql("UPDATE data_sources SET acquisition_method='file'; UPDATE collection_tasks SET preview_id=4;
        INSERT INTO scholars(name,normalized_name,orcid,publication_status)
        VALUES ('Example Person','example person','0000-0002-1825-0097','published');").execute(&mut *tx).await.unwrap();
    let mut person = author(7);
    person["author"]["orcid"] = json!("https://orcid.org/0000-0002-1825-0097");
    let (s, c, r) = fixture(&mut tx, "W1", "published", json!([person])).await;
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(
        (
            a.contributions,
            a.scholars,
            a.published.len(),
            a.reviews.len()
        ),
        (1, 0, 0, 0)
    );
    sqlx::raw_sql("UPDATE data_sources SET acquisition_method='api'; UPDATE collection_tasks SET preview_id=NULL;").execute(&mut *tx).await.unwrap();
    let (s, c, r) = fixture(
        &mut tx,
        "W2",
        "published",
        json!([
            {"author":{"id":"https://openalex.org/A1","display_name":"Example Person 123"}},
            {"author":{"id":"https://openalex.org/A2","display_name":"署名（示例大学）"}}
        ]),
    )
    .await;
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(
        (
            a.contributions,
            a.scholars,
            a.published.len(),
            a.reviews.len()
        ),
        (2, 0, 0, 0)
    );
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM contributions WHERE status='unresolved' AND scholar_id IS NULL",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(n, 3);
    sqlx::query("UPDATE achievements SET data_scope='simulated'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(matches!(
        save(&mut tx, s, &c, &r).await,
        Err(sqlx::Error::RowNotFound)
    ));
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn contemporaneous_organizations_coauthors_and_topics_only_rank_reviews() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    sqlx::raw_sql("INSERT INTO organizations(canonical_name,normalized_name) VALUES ('Institute','institute');
        INSERT INTO organization_source_mappings(source_id,external_org_key,organization_id) VALUES (1,'I1',1);
        INSERT INTO topics(system,system_version,code,name) VALUES ('platform','topic-v1','AI','AI');")
        .execute(&mut *tx).await.unwrap();
    let mut first = author(1);
    first["institutions"] = json!([{"id":"I1","display_name":"Institute"}]);
    let mut peer = author(2);
    peer["author"]["display_name"] = json!("Other Person");
    let (s, c, r) = fixture(&mut tx, "W1", "published", json!([first, peer])).await;
    sqlx::query("INSERT INTO achievement_classifications(achievement_id,topic_id) VALUES (1,1)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let initial = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(initial.published.len(), 2);
    let weak = json!({"author":{"display_name":"EXAMPLE Person"},"institutions":[{"id":"I1","display_name":"Institute"}]});
    let (s, c, r) = fixture(&mut tx, "W2", "published", json!([weak, peer])).await;
    sqlx::query("INSERT INTO achievement_classifications(achievement_id,topic_id) VALUES (2,1)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!((a.contributions, a.scholars, a.reviews.len()), (2, 0, 1));
    let high = &a.reviews[0];
    assert_eq!(high.severity, "S1");
    let candidate = &high.candidates[0];
    assert_eq!(
        candidate["target_id"],
        json!(initial.published[0].0.into_inner())
    );
    assert!(
        candidate["evidence"][0]["explanation"]
            .as_str()
            .unwrap()
            .contains("1.000")
    );
    let unlinked:bool=sqlx::query_scalar("SELECT status='unresolved' AND scholar_id IS NULL AND affiliation_org_id=1 FROM contributions WHERE achievement_id=2 AND author_order=1").fetch_one(&mut *tx).await.unwrap();
    assert!(unlinked);
    let (s, c, r) = fixture(&mut tx, "W3", "published", json!([weak])).await;
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(a.reviews[0].severity, "S2");
    assert!(
        a.reviews[0].candidates[0]["evidence"][0]["explanation"]
            .as_str()
            .unwrap()
            .contains("0.650")
    );
    let (s, c, r) = fixture(&mut tx, "W4", "published", json!([weak])).await;
    sqlx::query("UPDATE achievements SET statistical_year=2025 WHERE id=4")
        .execute(&mut *tx)
        .await
        .unwrap();
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert!(a.reviews.is_empty());
    tx.rollback().await.unwrap();
}

#[test]
fn sp02_missing_sets_do_not_get_redistributed() {
    let zero = Ids::new();
    assert_eq!(similarity(&zero, &zero), None);
    assert_eq!(similarity(&zero, &Ids::from([7])), None);
    assert_eq!(similarity(&Ids::from([1, 2]), &Ids::from([1])), Some(0.5));
    let name = rank(None, None, None);
    assert_eq!(name.score, 0.4);
    assert!(name.explanation.contains("A=缺失 C=缺失 T=缺失"));
    let normal = rank(Some(1.0), Some(0.5), Some(0.5));
    assert!((normal.score - 0.825).abs() < 1e-10);
    assert!(rank(Some(1.0), Some(1.0), None).score >= 0.85);
    assert!(rank(None, Some(1.0), None).score >= 0.60);
}

#[test]
fn mixed_providers_simulations_long_and_reserved_keys_do_not_collide() {
    let mut row=parse_line(br#"{"source":"one","kind":"paper","source_record_id":"a","title":"title","source_url":"https://example.org/work","source_fields":{}}"#).unwrap();
    let key = "员".repeat(240);
    assert_eq!(external_key("author", "one", &row, &key), key);
    let long = external_key("author", "one", &row, &format!("{key}甲"));
    assert!(long.starts_with("~etl:author:"));
    assert_ne!(
        long,
        external_key("author", "one", &row, &format!("{key}乙"))
    );
    assert_ne!(long, external_key("author", "one", &row, &long));
    let vendor = external_key("author", "file", &row, "42");
    row.source = "two".into();
    let other = external_key("author", "file", &row, "42");
    assert_ne!(vendor, other);
    assert_ne!(other, external_key("org", "file", &row, "42"));
    row.data_scope = DataScope::Simulated;
    assert_ne!(other, external_key("author", "file", &row, "42"));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn hidden_cross_scope_or_contradicted_people_cannot_seed_matches() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    let (s, c, r) = fixture(
        &mut tx,
        "W1",
        "published",
        json!([author(1), author(2), author(3)]),
    )
    .await;
    assert!(mapped_authors(&mut tx, s, &c, &r).await.unwrap().is_empty());
    let original = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(original.published.len(), 3);
    let mut changed = author(3);
    changed["author"]["orcid"] = json!("0000-0002-1825-0097");
    let (s, c, r) = fixture(
        &mut tx,
        "W2",
        "published",
        json!([author(1), author(2), changed]),
    )
    .await;
    assert_eq!(
        mapped_authors(&mut tx, s, &c, &r).await.unwrap(),
        vec![1, 2, 3]
    );
    sqlx::raw_sql(
        "UPDATE scholars SET publication_status='hidden' WHERE id=1;
        UPDATE scholars SET data_scope='simulated' WHERE id=2;
        UPDATE scholars SET orcid='0000-0001-2345-6789' WHERE id=3;",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    assert!(mapped_authors(&mut tx, s, &c, &r).await.unwrap().is_empty());
    let result = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(
        (
            result.scholars,
            result.contributions,
            result.published.len(),
            result.reviews.len()
        ),
        (0, 3, 0, 3)
    );
    assert!(
        result
            .reviews
            .iter()
            .all(|v| v.case_type == "identifier_conflict" && v.candidates == json!([]))
    );
    let kept: bool =
        sqlx::query_scalar("SELECT publication_status='hidden' FROM scholars WHERE id=1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(kept);
    sqlx::raw_sql("INSERT INTO source_records(source_id,source_record_key,content_version,payload_hash,raw_object_key,use_basis,data_scope,rule_version,quality_status,achievement_id,task_id,fetched_at)
        VALUES(1,'W2',2,repeat('b',64),'private','test','real','v1','normalized',2,1,now());").execute(&mut *tx).await.unwrap();
    assert!(matches!(
        save(&mut tx, s, &c, &r).await,
        Err(sqlx::Error::RowNotFound)
    ));
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn rejection_blocks_publication_when_the_work_later_becomes_public() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    let (s, c, r) = fixture(
        &mut tx,
        "W1",
        "pending_review",
        json!([author(1), author(2)]),
    )
    .await;
    let first = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!((first.scholars, first.published.len()), (2, 0));
    sqlx::raw_sql(
        "UPDATE achievements SET publication_status='published';
          UPDATE scholar_source_mappings SET status='rejected' WHERE scholar_id=1;",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let replay = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(replay.published.len(), 1);
    let status: Vec<String> =
        sqlx::query_scalar("SELECT publication_status FROM scholars ORDER BY id")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(status, vec!["candidate", "published"]);
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn only_pinned_internal_file_allows_new_real_mappings() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    sqlx::raw_sql("UPDATE data_sources SET source_code='bundle',acquisition_method='file';
         UPDATE collection_tasks SET scope_params=jsonb_build_object('dataset_name','unknown.jsonl');")
        .execute(&mut *tx).await.unwrap();
    let (s, c, r) = fixture(&mut tx, "W1", "published", json!([author(1)])).await;
    assert_eq!(save(&mut tx, s, &c, &r).await.unwrap().scholars, 0);
    sqlx::query("UPDATE collection_tasks SET scope_params=jsonb_build_object('dataset_name','normalized-records.jsonl')")
        .execute(&mut *tx).await.unwrap();
    let (s, c, r) = fixture(&mut tx, "W2", "published", json!([author(1)])).await;
    let real = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(real.scholars, 1);
    let (s, c, mut r) = fixture(&mut tx, "W3", "published", json!([author(1)])).await;
    r.source = "second".into();
    let other = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(other.scholars, 1);
    assert_ne!(real.published[0].0, other.published[0].0);
    sqlx::query("UPDATE collection_tasks SET preview_id=17")
        .execute(&mut *tx)
        .await
        .unwrap();
    let (s, c, r) = fixture(&mut tx, "W4", "published", json!([author(11)])).await;
    assert_eq!(save(&mut tx, s, &c, &r).await.unwrap().scholars, 0);
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn a_changed_byline_never_reassigns_an_existing_scholar() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    let (s, c, r) = fixture(&mut tx, "W1", "published", json!([author(1)])).await;
    let first = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(first.published.len(), 1);
    let (s, c, r) = fixture(&mut tx, "W2", "published", json!([author(1)])).await;
    sqlx::query("UPDATE source_records SET achievement_id=1 WHERE public_id=$1")
        .bind(s)
        .execute(&mut *tx)
        .await
        .unwrap();
    for _ in 0..2 {
        let repeated = save(&mut tx, s, &c, &r).await.unwrap();
        assert_eq!(
            (
                repeated.scholars,
                repeated.contributions,
                repeated.reviews.len(),
                repeated.published.len()
            ),
            (0, 0, 0, 0)
        );
    }
    let (s, c, r) = fixture(&mut tx, "W3", "published", json!([author(2)])).await;
    sqlx::query("UPDATE source_records SET achievement_id=1 WHERE public_id=$1")
        .bind(s)
        .execute(&mut *tx)
        .await
        .unwrap();
    let conflict = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!(
        (
            conflict.scholars,
            conflict.contributions,
            conflict.reviews.len()
        ),
        (0, 0, 1)
    );
    assert_eq!(conflict.reviews[0].case_type, "identifier_conflict");
    let evidence: Value = sqlx::query_scalar(
        "SELECT evidence FROM contributions WHERE scholar_id=1 AND status='confirmed'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(evidence.as_array().unwrap().len(), 2);
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn local_nsfc_person_is_a_principal_investigator_without_a_public_identity() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    let (s, _, _) = fixture(&mut tx, "123", "published", json!([])).await;
    let r = parse_line(
        &serde_json::to_vec(&json!({
            "kind":"project","source":"nju_projects","source_record_id":"123","title":"Title",
            "persons":["Example Person"],"source_url":"https://example.org/p","source_fields":{}
        }))
        .unwrap(),
    )
    .unwrap();
    let c = Cleaned::Project(crate::project::clean_project(&r, 2026).unwrap());
    sqlx::raw_sql("UPDATE data_sources SET source_code='bundle',acquisition_method='file',allowed_types=ARRAY['project'];
        UPDATE achievements SET type='project';").execute(&mut *tx).await.unwrap();
    let a = save(&mut tx, s, &c, &r).await.unwrap();
    assert_eq!((a.scholars, a.contributions, a.reviews.len()), (0, 1, 0));
    let role: String = sqlx::query_scalar(
        "SELECT role_code FROM contributions WHERE status='unresolved' AND scholar_id IS NULL",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(role, "principal_investigator");
    tx.rollback().await.unwrap();
}

#[test]
fn orcid_reuse_requires_visible_status_and_compatible_name() {
    assert!(compatible_owner(
        "candidate",
        "Person, E.",
        "example person"
    ));
    assert!(compatible_owner("published", "李明", "李明"));
    assert!(compatible_owner("published", "李明", "ming li"));
    assert!(!compatible_owner(
        "published",
        "Other Name",
        "example person"
    ));
    for status in ["hidden", "merged", "rejected"] {
        assert!(!compatible_owner(
            status,
            "Example Person",
            "example person"
        ));
    }
}

#[test]
fn observed_orcid_and_multiple_organizations_are_source_evidence() {
    let mut empty = json!([]);
    merge_author_signals(&mut empty, None, "openalex", &Ids::new());
    assert_eq!(empty, json!([]));
    merge_author_signals(&mut empty, None, "openalex", &Ids::from([3, 1]));
    assert_eq!(empty, json!([{"org_ids":[1,3]}]));
    let mut evidence = json!([{"kind":"source_record"}]);
    merge_author_signals(
        &mut evidence,
        Some("0000-0002-1825-009X"),
        "openalex",
        &Ids::from([2, 1]),
    );
    assert_eq!(
        evidence,
        json!([{"kind":"source_record","orcid":"0000-0002-1825-009X",
        "orcid_source":"openalex","orcid_verified":false,"org_ids":[1,2]}])
    );
}

#[tokio::test]
#[ignore = "需要已应用 0009 迁移的本地 PostgreSQL"]
async fn orcid_persistence_reuse_hidden_and_occupied_mapping() {
    let db = pool().await;
    let mut tx = db.begin().await.unwrap();
    sqlx::raw_sql("INSERT INTO organizations(canonical_name,normalized_name) VALUES ('One','one'),('Two','two');
        INSERT INTO organization_source_mappings(source_id,external_org_key,organization_id)
        VALUES (1,'I1',1),(1,'R2',2);")
        .execute(&mut *tx).await.unwrap();
    let with_id = |n| {
        let mut p = author(n);
        p["author"]["orcid"] = json!("HTTP://ORCID.ORG/0000-0002-1825-009x");
        p["institutions"] = json!([{"name":"One","id":"I1"},{"name":"Two","id":"I2","ror":"R2"}]);
        p
    };
    for (key, person, created) in [
        ("W1", with_id(1), 1),
        ("W2", with_id(2), 0),
        ("W3", author(3), 1),
        ("W4", with_id(3), 0),
    ] {
        let (s, c, r) = fixture(&mut tx, key, "published", json!([person])).await;
        assert_eq!(save(&mut tx, s, &c, &r).await.unwrap().scholars, created);
    }
    sqlx::query("UPDATE scholars SET publication_status='hidden' WHERE id=1")
        .execute(&mut *tx)
        .await
        .unwrap();
    let (s, c, r) = fixture(&mut tx, "W5", "published", json!([with_id(4)])).await;
    assert_eq!(save(&mut tx, s, &c, &r).await.unwrap().scholars, 1);
    let mut free = author(3);
    free["author"]["orcid"] = json!("0000-0002-1825-0097");
    let (s, c, r) = fixture(&mut tx, "W6", "published", json!([free])).await;
    save(&mut tx, s, &c, &r).await.unwrap();
    let people: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT publication_status,orcid FROM scholars ORDER BY id")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(
        people,
        vec![
            ("hidden".into(), Some("0000-0002-1825-009X".into())),
            ("published".into(), Some("0000-0002-1825-0097".into())),
            ("published".into(), None),
        ]
    );
    let rows: Vec<(i64, Option<i64>, Value)> = sqlx::query_as(
        "SELECT scholar_id,affiliation_org_id,evidence FROM contributions WHERE achievement_id IN (1,2,4,5) ORDER BY id")
        .fetch_all(&mut *tx).await.unwrap();
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 1, 2, 3]);
    for (_, org, evidence) in rows {
        assert_eq!(org, None);
        assert_eq!(evidence[0]["org_ids"], json!([1, 2]));
        assert_eq!(evidence[0]["orcid_verified"], false);
        assert_eq!(evidence[0]["orcid"], "0000-0002-1825-009X");
    }
}
