use super::tests::setup;
use super::*;
use crate::{envelope::parse_line, source::tests::prepare};
use serde_json::{Value, json};

fn record(kind: &str, source: &str, key: &str, fields: Value) -> PreparedSource {
    let row = json!({
        "kind":kind, "title":"A Study", "source":source, "source_record_id":key,
        "source_url":"https://example.org/list", "source_fields":fields
    });
    let prepared = prepare(&parse_line(&serde_json::to_vec(&row).unwrap()).unwrap());
    assert_eq!(prepared.quality(), crate::source::Quality::Normalized);
    prepared
}

async fn assert_quarantined(tx: &mut PgTx<'_>, outcome: &Outcome) {
    assert_eq!(outcome.disposition, Disposition::Quarantined);
    assert!(outcome.achievement.is_none() && !outcome.reviews.is_empty());
    let unlinked: bool =
        sqlx::query_scalar("SELECT achievement_id IS NULL FROM source_records WHERE public_id=$1")
            .bind(outcome.source_id)
            .fetch_one(&mut **tx)
            .await
            .unwrap();
    assert!(unlinked);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn annual_grants_append_and_a_mixed_conflict_rolls_back_the_entire_observation() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let grant = |year: i32, amount: &str| {
        json!({
            "year":year, "external_grant_id":"f", "amount":amount, "currency":"CNY"
        })
    };
    let project = |key: &str, events: Value, program: Option<&str>| {
        record(
            "project",
            "file",
            key,
            json!({
                "funder":"F", "approval_number":"007", "start_on":"2022-01",
                "program":program, "funding_events":events
            }),
        )
    };
    let first = project("p1", json!([grant(2023, "151.01")]), None);
    let created = ingest(&mut tx, task, first, "raw/p1").await.unwrap();
    assert_eq!(created.disposition, Disposition::New);
    let (id, _) = created.achievement.unwrap();
    let second = project("p2", json!([grant(2024, "10.23")]), None);
    let updated = ingest(&mut tx, task, second, "raw/p2").await.unwrap();
    assert_eq!(updated.disposition, Disposition::Updated);
    assert_eq!(updated.achievement, Some((id, 2)));

    // Do not let a new year or a previously empty program survive a conflicting amount.
    let mixed = project(
        "p3",
        json!([grant(2025, "2.00"), grant(2023, "159.00")]),
        Some("Extra"),
    );
    let conflict = ingest(&mut tx, task, mixed, "raw/p3").await.unwrap();
    assert_quarantined(&mut tx, &conflict).await;
    let grants: Vec<(i16, i64, Uuid)> = sqlx::query_as(
        "SELECT f.fiscal_year,(f.amount*100)::bigint,r.public_id
         FROM project_annual_fundings f JOIN source_records r ON r.id=f.source_record_id
         JOIN achievements a ON a.id=f.achievement_id AND r.achievement_id=a.id
         WHERE a.public_id=$1 AND f.currency='CNY' ORDER BY f.fiscal_year",
    )
    .bind(id.into_inner())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        grants,
        [
            (2023, 15101, created.source_id),
            (2024, 1023, updated.source_id)
        ]
    );
    let state: (i64,i64,i64,bool) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM achievements), (SELECT count(*) FROM project_annual_fundings),
         version, (type_details->>'program' IS NULL AND NOT type_details ? 'funding_events')
         FROM achievements WHERE public_id=$1"
    ).bind(id.into_inner()).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(state, (1, 2, 2, true));
    tx.rollback().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM project_annual_fundings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn a_prior_publication_adds_a_version_without_displacing_the_verified_grant() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let grant = record(
        "patent",
        "file",
        "grant",
        json!({
            "office":"CN","application_number":"202010123456.X","publication_number":"CN112345678B",
            "published_on":"2024-02-01","granted_on":"2024-02-01",
            "grant_evidence_url":"https://example.org/grant"
        }),
    );
    let created = ingest(&mut tx, task, grant, "raw/grant").await.unwrap();
    assert_eq!(created.disposition, Disposition::New);
    let (id, _) = created.achievement.unwrap();
    let disclosure = record(
        "patent",
        "file",
        "disclosure",
        json!({
            "office":"CN","application_number":"202010123456.x","publication_number":"CN112345678A",
            "published_on":"2021-03-12"
        }),
    );
    let updated = ingest(&mut tx, task, disclosure, "raw/disclosure")
        .await
        .unwrap();
    assert_eq!(updated.disposition, Disposition::Updated);
    assert_eq!(updated.achievement, Some((id, 2)));
    let versions: Vec<(String, bool, String, Uuid)> = sqlx::query_as(
        "SELECT v.publication_number,v.is_grant,v.published_on::text,r.public_id
         FROM patent_publication_versions v JOIN source_records r ON r.id=v.source_record_id
         JOIN achievements a ON a.id=v.achievement_id AND r.achievement_id=a.id
         WHERE a.public_id=$1 ORDER BY v.publication_number",
    )
    .bind(id.into_inner())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        versions,
        [
            (
                "CN112345678A".into(),
                false,
                "2021-03-12".into(),
                updated.source_id
            ),
            (
                "CN112345678B".into(),
                true,
                "2024-02-01".into(),
                created.source_id
            )
        ]
    );
    let (year, precision, details): (i16, String, Value) = sqlx::query_as(
        "SELECT statistical_year,date_precision,type_details FROM achievements
         WHERE public_id=$1 AND publication_status='published'",
    )
    .bind(id.into_inner())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((year, precision.as_str()), (2024, "day"));
    assert_eq!(details["granted_on"], "2024-02-01");
    assert_eq!(details["grant_evidence_url"], "https://example.org/grant");
    assert!(details.get("publication_versions").is_none());
    let numbers = details["publication_numbers"].as_array().unwrap();
    assert_eq!(numbers.len(), 2);
    assert!(numbers.contains(&json!("CN112345678A")) && numbers.contains(&json!("CN112345678B")));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn an_orphan_supplement_cannot_create_a_patent_or_a_publication() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let orphan = record(
        "patent",
        "google_patents",
        "CN112345678B",
        json!({
            "application_number_raw":"CN202010123456.XA","publication_number_raw":"CN112345678B",
            "grant_publication_date":["2024-02-01"]
        }),
    );
    let result = ingest(&mut tx, task, orphan, "raw/supplement")
        .await
        .unwrap();
    assert_quarantined(&mut tx, &result).await;
    let counts: (i64,i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM achievements),(SELECT count(*) FROM patent_publication_versions)"
    ).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(counts, (0, 0));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn a_renumbered_award_on_the_same_list_requires_review_before_publication() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let award = |seq: &str| {
        record(
            "award",
            "cie_award",
            &format!("2024:科技进步奖:一等奖:{seq}"),
            json!({
                "award_year":2024,"category":"科技进步奖","grade":"一等奖",
                "release_status":"official","local_sequence":seq
            }),
        )
    };
    let created = ingest(&mut tx, task, award("1"), "raw/list-1")
        .await
        .unwrap();
    assert_eq!(created.disposition, Disposition::New);
    let (id, _) = created.achievement.unwrap();
    let shifted = ingest(&mut tx, task, award("2"), "raw/list-2")
        .await
        .unwrap();
    assert_quarantined(&mut tx, &shifted).await;
    let state: (i64, i64, String) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM achievements WHERE publication_status='published'),
         version,type_details->>'local_sequence' FROM achievements
         WHERE public_id=$1 AND publication_status='published'",
    )
    .bind(id.into_inner())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(state, (1, 1, "1".into()));
}
