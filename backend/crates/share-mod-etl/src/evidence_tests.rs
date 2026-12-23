use super::*;
use crate::{
    envelope::{archive, parse_line},
    patent::clean_patent,
    project::clean_project,
};
use serde_json::{Value, json};
use share_storage::AppConfig;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn stale_sources_and_supplements_cannot_create_or_displace_grant_evidence() {
    let pool = pool().await;
    let row = record(
        "patent",
        json!({"office":"CN","application_number":"202010123456.X",
        "publication_number":"CN112345678B","granted_on":"2024-02-01",
        "grant_evidence_url":"https://example.org/grant"}),
    );
    let verified = clean_patent(&row, 2026).unwrap();
    let mut detail = record(
        "patent",
        json!({"application_number_raw":"CN202010123456.XA",
        "publication_number_raw":"CN112345678B","grant_publication_date":["2024-02-01"]}),
    );
    detail.source = "google_patents".into();
    detail.source_record_id = "CN112345678B".into();
    let supplement = clean_patent(&detail, 2026).unwrap();
    let aid = parent(&pool, "patent", &verified.primary_identifier).await;
    let stale = source(&pool, Some(aid), "r").await;
    let latest:Uuid=sqlx::query_scalar("INSERT INTO source_records
        (source_id,source_record_key,content_version,payload_hash,raw_object_key,use_basis,
         data_scope,rule_version,quality_status,achievement_id,fetched_at)
        VALUES (1,'r',2,repeat('a',64),'fixture','test','real','v1','normalized',$1,now()) RETURNING public_id")
        .bind(aid).fetch_one(&pool).await.unwrap();
    let manual = source(&pool, Some(aid), &detail.source_record_id).await;
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        save_publication(&mut tx, stale, &verified).await.unwrap(),
        Change::ReviewRequired
    );
    assert_eq!(
        save_publication(&mut tx, manual, &supplement)
            .await
            .unwrap(),
        Change::ReviewRequired
    );
    assert_eq!(
        save_publication(&mut tx, latest, &verified).await.unwrap(),
        Change::Applied
    );
    assert_eq!(
        save_publication(&mut tx, manual, &supplement)
            .await
            .unwrap(),
        Change::ReviewRequired
    );
    let proof: (bool, Uuid) = sqlx::query_as(
        "SELECT v.is_grant,r.public_id FROM patent_publication_versions v
        JOIN source_records r ON r.id=v.source_record_id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(proof, (true, latest));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn same_year_nih_applications_replay_as_two_fundings_on_one_project() {
    let pool = pool().await;
    let mut rows = vec![];
    for item in archive().unwrap() {
        let row = item.unwrap();
        if row.source == "nih" && row.source_fields["core_project_num"] == "R01HL162260" {
            rows.push(clean_project(&row, 2026).unwrap());
        }
    }
    assert_eq!(rows.len(), 2);
    let aid = parent(&pool, "project", &rows[0].primary_identifier).await;
    for p in &rows {
        let source = source(&pool, Some(aid), &p.source_record_key).await;
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            save_fundings(&mut tx, source, p).await.unwrap(),
            Change::Applied
        );
        assert_eq!(
            save_fundings(&mut tx, source, p).await.unwrap(),
            Change::Unchanged
        );
        tx.commit().await.unwrap();
    }
    let counts: (i64, i64, i64, i64) = sqlx::query_as("SELECT count(*),count(DISTINCT achievement_id),
        count(DISTINCT external_grant_id),count(amount) FROM project_annual_fundings WHERE fiscal_year=2025")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(counts, (2, 1, 2, 0));
}

async fn pool() -> PgPool {
    let config = AppConfig::from_env().expect("local test configuration");
    let options = config
        .database_url
        .parse::<PgConnectOptions>()
        .expect("database configuration")
        .options([("search_path", "pg_temp")]);
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TEMP TABLE achievements (LIKE public.achievements INCLUDING ALL);
         CREATE TEMP TABLE source_records (LIKE public.source_records INCLUDING ALL);
         CREATE TEMP TABLE project_annual_fundings (LIKE public.project_annual_fundings INCLUDING ALL);
         CREATE TEMP TABLE patent_publication_versions (LIKE public.patent_publication_versions INCLUDING ALL);"
    ).execute(&pool).await.unwrap();
    pool
}

async fn parent(pool: &PgPool, kind: &str, key: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO achievements(type,primary_identifier,title,normalized_title)
          VALUES ($1,$2,'Study','Study') RETURNING id",
    )
    .bind(kind)
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn source(pool: &PgPool, parent: Option<i64>, key: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO source_records(source_id,source_record_key,payload_hash,raw_object_key,
          use_basis, data_scope,rule_version,quality_status,achievement_id,fetched_at)
          VALUES (1,$1,repeat('0',64),'test','fixture','real','v1',
          CASE WHEN $2::bigint IS NULL THEN 'quarantined' ELSE 'normalized' END,$2,now()) RETURNING public_id")
        .bind(key).bind(parent).fetch_one(pool).await.unwrap()
}

fn record(kind: &str, fields: Value) -> SourceRecord {
    let row = json!({"kind":kind,"source":"file","source_record_id":"r","source_url":"https://example.org/list",
        "title":"Study","source_fields":fields});
    parse_line(row.to_string().as_bytes()).unwrap()
}

fn project(events: Value) -> Project {
    let row = record(
        "project",
        json!({"funder":"F","approval_number":"07","funding_events":events}),
    );
    clean_project(&row, 2026).unwrap()
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn repeat_funding_does_not_erase_or_duplicate_and_conflict_is_atomic() {
    let pool = pool().await;
    let mut p = project(
        json!([{"year":2024,"external_grant_id":"a","currency":"USD","amount":"123.01"},
                        {"year":2024,"external_grant_id":"b"}]),
    );
    let aid = parent(&pool, "project", &p.primary_identifier).await;
    let s1 = source(&pool, Some(aid), "r").await;
    let s2 = source(&pool, Some(aid), "s2").await;
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        save_fundings(&mut tx, s1, &p).await.unwrap(),
        Change::Applied
    );
    tx.commit().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    p.source_record_key = "s2".into();
    assert_eq!(
        save_fundings(&mut tx, s2, &p).await.unwrap(),
        Change::Unchanged
    );
    let mut fill =
        project(json!([{"year":2024,"external_grant_id":"b","amount":"0.03","currency":"USD"}]));
    fill.source_record_key = "s2".into();
    p.source_record_key = "r".into();
    assert_eq!(
        save_fundings(&mut tx, s2, &fill).await.unwrap(),
        Change::Applied
    );
    assert_eq!(
        save_fundings(&mut tx, s1, &p).await.unwrap(),
        Change::Unchanged
    );
    let mut conflict = project(json!([{"year":2025,"external_grant_id":"c"},
                      {"year":2024,"external_grant_id":"a","currency":"USD","amount":"999"}]));
    conflict.source_record_key = "s2".into();
    assert_eq!(
        save_fundings(&mut tx, s2, &conflict).await.unwrap(),
        Change::ReviewRequired
    );
    tx.commit().await.unwrap();
    let result: (i64, String) =
        sqlx::query_as("SELECT count(*),sum(amount)::text FROM project_annual_fundings")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(result, (2, "123.04".into()));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn evidence_needs_a_matching_live_parent_and_respects_caller_rollback() {
    let pool = pool().await;
    let mut p = project(json!([{"year":2024,"external_grant_id":"a"}]));
    let id = parent(&pool, "project", &p.primary_identifier).await;
    let source = source(&pool, Some(id), "r").await;
    let mut tx = pool.begin().await.unwrap();
    p.data_scope = share_domain::DataScope::Simulated;
    assert_eq!(
        save_fundings(&mut tx, source, &p).await.unwrap(),
        Change::ReviewRequired
    );
    p.data_scope = share_domain::DataScope::Real;
    assert_eq!(
        save_fundings(&mut tx, source, &p).await.unwrap(),
        Change::Applied
    );
    tx.rollback().await.unwrap();
    sqlx::query("UPDATE achievements SET publication_status='hidden'")
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        save_fundings(&mut tx, source, &p).await.unwrap(),
        Change::ReviewRequired
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM project_annual_fundings")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn publication_kind_is_part_of_the_stored_version_not_another_achievement() {
    let pool = pool().await;
    let version = |number: &str, day: &str| {
        clean_patent(&record("patent",json!({
        "office":"CN","application_number":"202010123456.X","publication_number":number,
        "published_on":day,"granted_on":"2024-02-01","grant_evidence_url":"https://example.org/grant"
    })),2026).unwrap()
    };
    let mut a = version("CN112345678A", "2022-02-01");
    let mut b = version("CN112345678B", "2024-02-01");
    let id = parent(&pool, "patent", &a.primary_identifier).await;
    a.source_record_key = "A".into();
    b.source_record_key = "B".into();
    let sa = source(&pool, Some(id), "A").await;
    let sb = source(&pool, Some(id), "B").await;
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        save_publication(&mut tx, sa, &a).await.unwrap(),
        Change::Applied
    );
    assert_eq!(
        save_publication(&mut tx, sb, &b).await.unwrap(),
        Change::Applied
    );
    assert_eq!(
        save_publication(&mut tx, sb, &b).await.unwrap(),
        Change::Unchanged
    );
    let mut other = version("CN112345678B", "2024-03-03");
    other.source_record_key = "B".into();
    assert_eq!(
        save_publication(&mut tx, sb, &other).await.unwrap(),
        Change::ReviewRequired
    );
    tx.commit().await.unwrap();
    let counts: (i64, i64, i64, String) = sqlx::query_as(
        "SELECT count(DISTINCT achievement_id),count(*),
        count(*) FILTER(WHERE is_grant),max(published_on)::text FROM patent_publication_versions",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (1, 2, 1, "2024-02-01".into()));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn all_64_missing_applications_stay_unlinked_even_with_duplicate_announcements() {
    let pool = pool().await;
    let mut refs = vec![];
    for record in archive().unwrap() {
        let r = record.unwrap();
        if r.source != "nhri_patents" {
            continue;
        }
        let source = source(&pool, None, &r.source_record_id).await;
        refs.push((source, r));
    }
    let mut tx = pool.begin().await.unwrap();
    for (id, r) in &refs {
        assert_eq!(
            mark_pending_patent(&mut tx, *id, r).await.unwrap(),
            Change::Applied
        );
        assert_eq!(
            mark_pending_patent(&mut tx, *id, r).await.unwrap(),
            Change::Unchanged
        );
    }
    assert_eq!(
        mark_pending_patent(&mut tx, refs[0].0, &refs[1].1)
            .await
            .unwrap(),
        Change::ReviewRequired
    );
    tx.commit().await.unwrap();
    let counts: (i64, i64, i64) = sqlx::query_as("SELECT count(*),(SELECT count(*) FROM achievements),
        (SELECT count(*) FROM patent_publication_versions) FROM source_records
        WHERE achievement_id IS NULL AND quality_status='pending_link' AND quarantine_reason='missing_application_number'")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(counts, (64, 0, 0));
}
