use super::*;
use crate::{
    envelope::parse_line,
    ingest::{self, Disposition},
    source::tests::prepare,
};
use serde_json::{Value, json};
use share_domain::{
    OutboxConsumer, ScholarId, TaskId,
    outbox_events::{PRIORITY_NORMAL, event_type, object_kind},
};
use sqlx::PgPool;
use uuid::Uuid;

async fn setup() -> (PgPool, TaskId) {
    let (pool, task) = ingest::tests::setup().await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE ownership_bindings (LIKE public.ownership_bindings INCLUDING ALL);
         CREATE TEMP TABLE outbox_events (LIKE public.outbox_events INCLUDING ALL);
         CREATE TEMP TABLE outbox_consumer_deliveries (LIKE public.outbox_consumer_deliveries INCLUDING ALL);")
        .execute(&pool).await.unwrap();
    (pool, task)
}

async fn article(
    tx: &mut PgTx<'_>,
    task: TaskId,
    key: &str,
    scope: &str,
    year: Option<i32>,
) -> Outcome {
    let row = json!({"kind":"paper","title":"Private fixture","source":"file","source_record_id":key,
        "source_fields":{"type":"article","doi":"10.1234/fixture","publication_year":year},
        "source_url":"https://example.org/item","data_scope":scope});
    let input = parse_line(row.to_string().as_bytes()).unwrap();
    ingest::ingest(tx, task, prepare(&input), "raw/a")
        .await
        .unwrap()
}

async fn assert_deliveries(tx: &mut PgTx<'_>, count: i64) {
    let consumers: Vec<String> = sqlx::query_scalar(
        "SELECT consumer_name FROM outbox_consumer_deliveries
         WHERE status='pending' AND attempts=0 ORDER BY outbox_event_id,consumer_name",
    )
    .fetch_all(&mut **tx)
    .await
    .unwrap();
    let expected = [
        OutboxConsumer::SearchProjector.as_str(),
        OutboxConsumer::StatsProjector.as_str(),
    ];
    assert_eq!(consumers, expected.repeat(count as usize));
    let totals: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM outbox_events),count(*) FROM outbox_consumer_deliveries",
    )
    .fetch_one(&mut **tx)
    .await
    .unwrap();
    assert_eq!(totals, (count, count * 2));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn each_public_version_uses_its_own_year_and_minimal_payload() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let first = article(&mut tx, task, "a", "real", None).await;
    assert_eq!(publish(&mut tx, &first).await.unwrap(), 1);
    let duplicate = article(&mut tx, task, "a", "real", None).await;
    assert_eq!(duplicate.disposition, Disposition::Duplicate);
    assert_eq!(publish(&mut tx, &duplicate).await.unwrap(), 0);
    let next = article(&mut tx, task, "b", "real", Some(2021)).await;
    assert_eq!(next.disposition, Disposition::Updated);
    assert_eq!(publish(&mut tx, &next).await.unwrap(), 1);
    let (id, _) = first.achievement.unwrap();
    let events: Vec<(i64, Value)> = sqlx::query_as(
        "SELECT object_version,payload FROM outbox_events
         WHERE object_kind=$1 AND event_type=$2 AND priority=$3 AND object_public_id=$4
         ORDER BY object_version",
    )
    .bind(object_kind::ACHIEVEMENT)
    .bind(event_type::ACHIEVEMENT_UPSERTED)
    .bind(PRIORITY_NORMAL)
    .bind(id.into_inner())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        events,
        [
            (
                1,
                json!({"data_scope":"real","achievement_type":"paper","statistical_year":null})
            ),
            (
                2,
                json!({
                    "data_scope":"real",
                    "achievement_type":"paper",
                    "statistical_year":2021,
                    "before_statistical_year":null
                })
            ),
        ]
    );
    assert_deliveries(&mut tx, 2).await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn active_binding_alone_sets_claim_state_and_distinct_versions_are_delivered() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(
        "UPDATE collection_tasks SET data_scope='simulated';
         INSERT INTO scholars(name,normalized_name,data_scope,publication_status,version)
         VALUES ('A','a','simulated','published',3),('B','b','simulated','published',2);
         INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id,status,revoked_at,revoke_reason)
         VALUES (1,1,1,'active',NULL,NULL),(2,2,2,'revoked',now(),'released');")
        .execute(&mut *tx).await.unwrap();
    let mut out = article(&mut tx, task, "a", "simulated", Some(2023)).await;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM scholars ORDER BY id")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    out.published_scholars = vec![
        (ScholarId(ids[0]), 2),
        (ScholarId(ids[0]), 3),
        (ScholarId(ids[1]), 2),
    ];
    assert_eq!(publish(&mut tx, &out).await.unwrap(), 4);
    let events: Vec<(Uuid, i64, Value)> = sqlx::query_as(
        "SELECT object_public_id,object_version,payload FROM outbox_events
         WHERE object_kind=$1 AND event_type=$2 AND priority=$3 ORDER BY id",
    )
    .bind(object_kind::SCHOLAR)
    .bind(event_type::SCHOLAR_UPSERTED)
    .bind(PRIORITY_NORMAL)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let claimed = json!({"data_scope":"simulated","claim_state":"claimed"});
    assert_eq!(
        events,
        [
            (ids[0], 2, claimed.clone()),
            (ids[0], 3, claimed),
            (
                ids[1],
                2,
                json!({"data_scope":"simulated","claim_state":"unclaimed"})
            ),
        ]
    );
    assert_deliveries(&mut tx, 4).await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn pending_quarantined_and_stale_objects_never_reach_projection() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let pending = article(&mut tx, task, "a", "real", Some(3000)).await;
    assert!(pending.achievement.is_some() && !pending.published);
    assert_eq!(publish(&mut tx, &pending).await.unwrap(), 0);
    let conflict = article(&mut tx, task, "b", "real", Some(2020)).await;
    assert_eq!(conflict.disposition, Disposition::Quarantined);
    assert_eq!(publish(&mut tx, &conflict).await.unwrap(), 0);
    let mut stale = pending;
    stale.published = true;
    assert!(publish(&mut tx, &stale).await.is_err());
    sqlx::query("UPDATE achievements SET publication_status='published',version=2")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(publish(&mut tx, &stale).await.is_err());
    assert_deliveries(&mut tx, 0).await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn second_delivery_failure_rolls_back_ingest_and_first_delivery() {
    let (pool, task) = setup().await;
    sqlx::query(
        "CREATE UNIQUE INDEX only_one_consumer ON outbox_consumer_deliveries(outbox_event_id)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let out = article(&mut tx, task, "a", "real", Some(2021)).await;
    let err = publish(&mut tx, &out).await.unwrap_err();
    assert!(
        matches!(err,StorageError::Db(sqlx::Error::Database(ref e)) if e.constraint()==Some("only_one_consumer"))
    );
    tx.rollback().await.unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM achievements)+(SELECT count(*) FROM source_records)
           +(SELECT count(*) FROM audit_logs)+(SELECT count(*) FROM outbox_events)
           +(SELECT count(*) FROM outbox_consumer_deliveries)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn scholar_version_scope_and_publication_must_match_the_result() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let mut out = article(&mut tx, task, "a", "real", None).await;
    let id = sqlx::query_scalar(
        "INSERT INTO scholars(name,normalized_name,publication_status,version)
        VALUES ('A','a','published',3) RETURNING public_id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    out.published_scholars = vec![(ScholarId(id), 2)];
    assert!(publish(&mut tx, &out).await.is_err());
    out.published_scholars = vec![(ScholarId(id), 3)];
    sqlx::query("UPDATE scholars SET data_scope='simulated'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(publish(&mut tx, &out).await.is_err());
    sqlx::query("UPDATE scholars SET data_scope='real',publication_status='hidden'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(publish(&mut tx, &out).await.is_err());
    tx.rollback().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn only_confirmed_authors_on_public_work_produce_scholar_events() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE collection_tasks SET scope_params=jsonb_build_object('dataset_name','normalized-records.jsonl')")
        .execute(&mut *tx).await.unwrap();
    let row = json!({"kind":"paper","title":"Fixture","source":"openalex","source_record_id":"W1",
        "source_url":"https://example.org/current",
        "source_fields":{"type":"article","authorships":[
            {"author":{"display_name":"Example","id":"https://openalex.org/A1"}},
            {"author":{"display_name":"Unresolved"}}]}});
    let input = parse_line(row.to_string().as_bytes()).unwrap();
    let out = ingest::ingest(&mut tx, task, prepare(&input), "raw/1")
        .await
        .unwrap();
    assert_eq!(
        (
            out.contributions,
            out.published_scholars.len(),
            out.reviews.len()
        ),
        (2, 1, 0)
    );
    assert_eq!(publish(&mut tx, &out).await.unwrap(), 2);
    let (scholar, version) = out.published_scholars[0];
    let events: Vec<(Uuid, i64, Value)> = sqlx::query_as(
        "SELECT object_public_id,object_version,payload FROM outbox_events WHERE object_kind=$1",
    )
    .bind(object_kind::SCHOLAR)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        events,
        [(
            scholar.into_inner(),
            version,
            json!({"data_scope":"real","claim_state":"unclaimed"})
        )]
    );
    assert_deliveries(&mut tx, 2).await;
}
