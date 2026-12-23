//! DI15: exercise the public writer with a caller-owned transaction.
use crate::classification_tx_writer;
use serde_json::Value;
use share_core::AppError;
use share_storage::PgTx;
use sqlx::PgPool;
use uuid::Uuid;

async fn setup() -> (PgPool, Uuid, Uuid) {
    let (pool, _) = crate::ingest::tests::setup().await;
    sqlx::raw_sql(
        "INSERT INTO achievements(type,title,normalized_title,publication_status)
             VALUES ('paper','Test','test','published');
         INSERT INTO topics(system,system_version,code,name)
             VALUES ('topic','topic-v1','A','Old'),('topic','topic-v2','B','New'),
                    ('topic','topic-v1','C','Other'),('moe','moe-v1','D','Other system');
         INSERT INTO classification_mappings(source_system,source_version,source_code,
             target_topic_id,target_system_version,status,approved_at,retired_at)
             VALUES ('catalog','2024','source-x',1,'topic-v1','retired',now()-interval '1 day',now()),
                    ('catalog','2024','source-x',2,'topic-v2','approved',now(),NULL),
                    ('catalog','2024','source-y',3,'topic-v1','approved',now(),NULL),
                    ('catalog','2024','source-x',4,'moe-v1','approved',now(),NULL);
         INSERT INTO achievement_classifications(achievement_id,topic_id,mapping_id,
             mapping_version,source_label,confirmed_by_human)
             VALUES (1,1,1,'edition-1','private label',false),
                    (1,3,3,'edition-1','other',true),(1,4,4,'edition-1','manual',true);",
    ).execute(&pool).await.unwrap();
    let (work, target) = sqlx::query_as(
        "SELECT a.public_id,t.public_id FROM achievements a CROSS JOIN topics t WHERE t.id=2",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    (pool, work, target)
}

async fn snapshot(tx: &mut PgTx<'_>) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_agg(to_jsonb(c) ORDER BY id) FROM achievement_classifications c",
    )
    .fetch_one(&mut **tx)
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn reclassifies_only_matching_source_and_replay_never_writes_twice() {
    let (pool, work, target) = setup().await;
    let writer = classification_tx_writer();
    let mut tx = pool.begin().await.unwrap();
    let before = snapshot(&mut tx).await;
    let (old_topic, old_mapping, new_mapping): (Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT t.public_id,m.public_id,n.public_id FROM topics t
         JOIN classification_mappings m ON m.target_topic_id=t.id
         CROSS JOIN classification_mappings n WHERE t.id=1 AND n.id=2",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(
        writer
            .apply_reclassification(&mut tx, work, target, "edition-2")
            .await
            .unwrap()
    );
    let after = snapshot(&mut tx).await;
    assert_eq!(after.as_array().unwrap().len(), 3);
    assert_eq!(after[0]["topic_id"], 2);
    assert_eq!(after[0]["mapping_id"], 2);
    assert_eq!(after[0]["mapping_version"], "edition-2");
    assert_eq!(after[0]["source_label"], "private label");
    assert_eq!(after[1], before[1]);
    assert_eq!(after[2], before[2]);
    assert!(
        writer
            .apply_reclassification(&mut tx, work, target, "edition-2")
            .await
            .unwrap()
    );
    assert_eq!(snapshot(&mut tx).await, after);
    let events: Vec<Value> = sqlx::query_scalar(
        "SELECT details FROM audit_logs WHERE target_public_id=$1
           AND operation_id='reclassify_records' AND actor_kind='system'",
    )
    .bind(work)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(events.len(), 1);
    let audit = &events[0];
    assert_eq!(audit["before"]["topic_id"], old_topic.to_string());
    assert_eq!(audit["before"]["mapping_id"], old_mapping.to_string());
    assert_eq!(audit["after"]["topic_id"], target.to_string());
    assert_eq!(audit["after"]["mapping_id"], new_mapping.to_string());
    assert_eq!(
        audit["before"]["version_sha256"],
        share_storage::sha256_hex(b"edition-1")
    );
    assert_eq!(
        audit["after"]["version_sha256"],
        share_storage::sha256_hex(b"edition-2")
    );
    let serialized = audit.to_string();
    for private in ["private label", "source-x", "edition-1", "edition-2"] {
        assert!(!serialized.contains(private));
    }
    let governance: (i64, String, i64) = sqlx::query_as(
        "SELECT version,publication_status,(SELECT count(*) FROM review_cases) FROM achievements",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(governance, (1, "published".into(), 0));
    tx.rollback().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(snapshot(&mut tx).await, before);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_logs")
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn manual_decisions_skip_instead_of_overwriting_or_reintroducing_a_topic() {
    let (pool, work, target) = setup().await;
    let changes = [
        "UPDATE achievement_classifications SET confirmed_by_human=true WHERE topic_id=1",
        "INSERT INTO achievement_classifications(achievement_id,topic_id,confirmed_by_human) VALUES(1,2,true)",
        "INSERT INTO review_cases(case_type,severity,target_type,target_public_id,status,decision,decision_payload,reviewer_account_id,resolved_at)
         SELECT 'governance','S2','achievement',a.public_id,'resolved','correct',
         jsonb_build_object('governance_proposal',jsonb_build_object('kind','classification','action','remove','topic_id',t.public_id)),1,now()
         FROM achievements a JOIN topics t ON t.id=2",
        "INSERT INTO review_cases(case_type,severity,target_type,target_public_id,status,decision,proposal,reviewer_account_id,resolved_at)
         SELECT 'governance','S2','achievement',a.public_id,'resolved','correct',
         jsonb_build_object('kind','classification','action','add','topic_id',t.public_id),1,now()
         FROM achievements a JOIN topics t ON t.id=1",
    ];
    for change in changes {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(change).execute(&mut *tx).await.unwrap();
        let before = snapshot(&mut tx).await;
        assert!(
            !classification_tx_writer()
                .apply_reclassification(&mut tx, work, target, "edition-2")
                .await
                .unwrap()
        );
        assert_eq!(before, snapshot(&mut tx).await);
        tx.rollback().await.unwrap();
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn refuses_ambiguous_retired_unrelated_or_stale_targets_without_writes() {
    let (pool, work, target) = setup().await;
    let changes = [
        "UPDATE classification_mappings SET status='retired',retired_at=now() WHERE id=2",
        "UPDATE classification_mappings SET retired_at=now() WHERE id=2",
        "UPDATE classification_mappings SET approved_at=NULL WHERE id=2",
        "UPDATE classification_mappings SET status='draft' WHERE id=2",
        "UPDATE classification_mappings SET approved_at=now()+interval '1 day' WHERE id=2",
        "UPDATE classification_mappings SET target_system_version='other' WHERE id=2",
        "UPDATE topics SET active=false WHERE id=2",
        "INSERT INTO classification_mappings(source_system,source_version,source_code,target_topic_id,target_system_version,status,approved_at)
         VALUES('another','2024','source-x',2,'topic-v2','approved',now())",
        "UPDATE classification_mappings SET source_version='other' WHERE id=1",
        "UPDATE classification_mappings SET source_system='other' WHERE id=1",
        "UPDATE classification_mappings SET source_code='other' WHERE id=1",
        "UPDATE achievement_classifications SET mapping_id=NULL WHERE topic_id=1",
        "UPDATE classification_mappings SET target_topic_id=3 WHERE id=1",
        "UPDATE classification_mappings SET target_system_version='wrong' WHERE id=1",
        "UPDATE classification_mappings SET status='draft' WHERE id=1",
        "UPDATE classification_mappings SET approved_at=NULL WHERE id=1",
        "UPDATE classification_mappings SET approved_at=now()+interval '1 day' WHERE id=1",
        "UPDATE classification_mappings SET retired_at=approved_at-interval '1 day' WHERE id=1",
        "INSERT INTO achievement_classifications(achievement_id,topic_id,mapping_id)
         VALUES(1,2,3)",
        "INSERT INTO achievement_classifications(achievement_id,topic_id,mapping_id)
         VALUES(1,2,2)",
        "UPDATE achievements SET publication_status='rejected'",
    ];
    for change in changes {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(change).execute(&mut *tx).await.unwrap();
        let before = snapshot(&mut tx).await;
        let attempt = classification_tx_writer()
            .apply_reclassification(&mut tx, work, target, "edition-2")
            .await;
        assert!(
            matches!(attempt, Err(AppError::Conflict { .. })),
            "{change}: {attempt:?}"
        );
        assert_eq!(snapshot(&mut tx).await, before);
        tx.rollback().await.unwrap();
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn mapping_version_is_independent_of_topic_edition_and_bounded_by_characters() {
    let (pool, work, target) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let writer = classification_tx_writer();
    for version in ["", " ", "x\0", &"a".repeat(65)] {
        assert!(matches!(
            writer
                .apply_reclassification(&mut tx, work, target, version)
                .await,
            Err(AppError::Unprocessable { .. })
        ));
    }
    let version = "版".repeat(64);
    assert!(
        writer
            .apply_reclassification(&mut tx, work, target, &version)
            .await
            .unwrap()
    );
    assert_eq!(snapshot(&mut tx).await[0]["mapping_version"], version);
    assert!(
        writer
            .apply_reclassification(&mut tx, work, target, "edition-3")
            .await
            .unwrap()
    );
    assert_eq!(snapshot(&mut tx).await[0]["mapping_version"], "edition-3");
}
