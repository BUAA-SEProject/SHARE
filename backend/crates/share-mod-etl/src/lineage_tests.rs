use crate::achievement_lineage_tx_writer;
use serde_json::{Value, json};
use share_core::tx_handoffs::AchievementSplitPartition as Group;
use share_domain::AchievementId;
use share_storage::PgTx;
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) async fn fixture(kind: &str, owners: &[i64]) -> (PgPool, Vec<AchievementId>, Vec<Uuid>) {
    let (pool, _) = crate::ingest::tests::setup().await;
    sqlx::query(
        "INSERT INTO achievements(type,title,normalized_title)
        SELECT $1,'Fixture','fixture' FROM generate_series(1,3)",
    )
    .bind(kind)
    .execute(&pool)
    .await
    .unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM achievements ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO source_records(source_id,source_record_key,content_version,payload_hash,
        raw_object_key,use_basis,data_scope,rule_version,quality_status,achievement_id,fetched_at)
        SELECT 1,'private-key',i,repeat('a',64),'private-object','fixture','real','sp01-v1',
        'normalized',owner,now() FROM unnest($1::bigint[]) WITH ORDINALITY AS t(owner,i) ORDER BY i")
        .bind(owners).execute(&pool).await.unwrap();
    let sources = sqlx::query_scalar("SELECT public_id FROM source_records ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    (pool, ids.into_iter().map(AchievementId).collect(), sources)
}

fn group(id: AchievementId, sources: &[Uuid]) -> Group {
    Group {
        replacement_id: id,
        source_record_ids: sources.to_vec(),
    }
}

fn proof(id: Uuid, version: i32) -> Value {
    json!({"kind":"source_record","source_record_id":id,"source_version":version,
        "explanation":"private-explanation"})
}

async fn owners(tx: &mut PgTx<'_>) -> Vec<i64> {
    sqlx::query_scalar("SELECT achievement_id FROM source_records ORDER BY id")
        .fetch_all(&mut **tx)
        .await
        .unwrap()
}

async fn relation(pool: &PgPool, owner: i64, org: Option<i64>, evidence: Value) {
    sqlx::query(
        "INSERT INTO achievement_organizations(achievement_id,organization_id,
            raw_organization_name,role_code,confirmed,evidence)
            VALUES($1,$2,'private-name','affiliation',$2 IS NOT NULL,$3)",
    )
    .bind(owner)
    .bind(org)
    .bind(evidence)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn merge_preserves_versions_distinct_institutions_and_human_classifications() {
    let (pool, a, s) = fixture("paper", &[1, 2, 2, 3]).await;
    relation(&pool, 1, Some(40), json!([proof(s[0], 1)])).await;
    relation(&pool, 2, Some(40), json!([proof(s[1], 2)])).await;
    relation(&pool, 3, Some(41), json!([proof(s[3], 4)])).await;
    sqlx::query("INSERT INTO achievement_classifications(achievement_id,topic_id,mapping_version,confirmed_by_human)
        VALUES(1,10,'selected',true),(2,10,'old',false),(3,11,'other',false)")
        .execute(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    achievement_lineage_tx_writer()
        .merge_sources_and_relations(&mut tx, a[0], &a[1..])
        .await
        .unwrap();
    assert_eq!(owners(&mut tx).await, [1; 4]);
    let rel: Vec<(i64, Value, bool)> = sqlx::query_as(
        "SELECT organization_id,evidence,confirmed
        FROM achievement_organizations WHERE achievement_id=1 ORDER BY organization_id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        rel,
        vec![
            (40, json!([proof(s[0], 1), proof(s[1], 2)]), true),
            (41, json!([proof(s[3], 4)]), true)
        ]
    );
    let topics: Vec<(String, bool)> = sqlx::query_as(
        "SELECT mapping_version,confirmed_by_human
        FROM achievement_classifications WHERE achievement_id=1 ORDER BY topic_id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        topics,
        vec![("selected".into(), true), ("other".into(), false)]
    );
    let audit: Value = sqlx::query_scalar(
        "SELECT details FROM audit_logs WHERE actor_kind='system'
        AND operation_id='merge_achievements' AND target_public_id=$1",
    )
    .bind(a[0].into_inner())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(!audit.to_string().contains("private"));
    assert!(audit.to_string().contains(&s[1].to_string()));
    assert!(audit.to_string().contains(&a[1].into_inner().to_string()));
    tx.rollback().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(owners(&mut tx).await, [1, 2, 2, 3]);
    let counts: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM audit_logs),
        (SELECT count(*) FROM achievement_organizations),(SELECT count(*) FROM achievement_classifications)")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(counts, (0, 3, 3));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn split_rebuilds_only_matching_source_versions_and_keeps_unattributed_links_pending() {
    let (pool, a, s) = fixture("paper", &[1; 4]).await;
    relation(&pool, 1, Some(40), json!([proof(s[0], 1), proof(s[3], 4)])).await;
    relation(&pool, 1, Some(41), json!([proof(s[1], 1)])).await;
    relation(
        &pool,
        1,
        Some(42),
        json!([{"kind":"public_url","url":"https://example.org/"}]),
    )
    .await;
    relation(&pool, 1, None, json!([proof(s[2], 3)])).await;
    let mut tx = pool.begin().await.unwrap();
    let groups = [group(a[1], &s[..2]), group(a[2], &s[2..])];
    achievement_lineage_tx_writer()
        .split_sources_and_relations(&mut tx, a[0], &groups)
        .await
        .unwrap();
    assert_eq!(owners(&mut tx).await, [2, 2, 3, 3]);
    let rows: Vec<(i64,Option<i64>,bool,Value)> = sqlx::query_as(
        "SELECT achievement_id,organization_id,confirmed,evidence
         FROM achievement_organizations WHERE achievement_id<>1 ORDER BY achievement_id,organization_id")
        .fetch_all(&mut *tx).await.unwrap();
    assert_eq!(
        rows,
        vec![
            (2, Some(40), true, json!([proof(s[0], 1)])),
            (3, Some(40), true, json!([proof(s[3], 4)])),
            (3, None, false, json!([proof(s[2], 3)]))
        ]
    );
    let pending: Vec<i64> = sqlx::query_scalar(
        "SELECT organization_id FROM achievement_organizations
        WHERE achievement_id=1 AND NOT confirmed ORDER BY organization_id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(pending, [41, 42]);
    tx.rollback().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(owners(&mut tx).await, [1; 4]);
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM audit_logs),
        (SELECT count(*) FROM achievement_organizations WHERE achievement_id=1 AND confirmed)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(counts, (0, 3));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn split_rejects_incomplete_overlapping_foreign_and_nonempty_destinations() {
    let (pool, a, s) = fixture("paper", &[1; 4]).await;
    let mut tx = pool.begin().await.unwrap();
    let w = achievement_lineage_tx_writer();
    let left = group(a[1], &s[..2]);
    let right = group(a[2], &s[2..]);
    for groups in [
        vec![left.clone()],
        vec![left.clone(), group(a[2], &[])],
        vec![left.clone(), group(a[0], &s[2..])],
        vec![left.clone(), group(a[1], &s[2..])],
        vec![left.clone(), group(a[2], &s[1..])],
        vec![group(a[1], &[s[0], s[0]]), right.clone()],
    ] {
        let err = w
            .split_sources_and_relations(&mut tx, a[0], &groups)
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), 422);
    }
    for last in [group(a[2], &s[2..3]), group(a[2], &[s[2], Uuid::new_v4()])] {
        let err = w
            .split_sources_and_relations(&mut tx, a[0], &[left.clone(), last])
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), 409);
    }
    sqlx::query("UPDATE source_records SET achievement_id=3 WHERE id=4")
        .execute(&mut *tx)
        .await
        .unwrap();
    let err = w
        .split_sources_and_relations(&mut tx, a[0], &[left, group(a[2], &s[2..3])])
        .await
        .unwrap_err();
    assert_eq!(err.status_code(), 409);
    assert_eq!(owners(&mut tx).await, [1, 1, 1, 3]);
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
async fn merge_rejects_invalid_identity_scope_status_or_source_without_side_effects() {
    let (pool, a, _) = fixture("paper", &[1, 2, 3]).await;
    let w = achievement_lineage_tx_writer();
    let mut tx = pool.begin().await.unwrap();
    for ids in [vec![], vec![a[0]], vec![a[1], a[1]]] {
        assert_eq!(
            w.merge_sources_and_relations(&mut tx, a[0], &ids)
                .await
                .unwrap_err()
                .status_code(),
            422
        );
    }
    for sql in [
        "UPDATE achievements SET type='patent' WHERE id=3",
        "UPDATE achievements SET type='paper',data_scope='simulated' WHERE id=3",
        "UPDATE achievements SET data_scope='real',publication_status='rejected' WHERE id=3",
        "UPDATE achievements SET publication_status='pending_review',doi='10.1234/'||id",
        "UPDATE achievements SET doi=NULL,primary_identifier='10.1234/'||id",
        "UPDATE achievements SET primary_identifier=NULL,publication_status='merged',merged_into_id=2 WHERE id=3",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
        let err = w
            .merge_sources_and_relations(&mut tx, a[0], &a[1..])
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), 409);
        assert_eq!(owners(&mut tx).await, [1, 2, 3]);
    }
    sqlx::query("UPDATE achievements SET primary_identifier=NULL,publication_status='pending_review',merged_into_id=NULL")
        .execute(&mut *tx).await.unwrap();
    sqlx::query("UPDATE source_records SET data_scope='simulated' WHERE id=3")
        .execute(&mut *tx)
        .await
        .unwrap();
    let err = w
        .merge_sources_and_relations(&mut tx, a[0], &a[1..])
        .await
        .unwrap_err();
    assert_eq!(err.status_code(), 409);
    assert_eq!(owners(&mut tx).await, [1, 2, 3]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn merge_refuses_to_resurrect_removed_relations_or_discard_excess_proof() {
    let (pool, a, s) = fixture("paper", &[1, 1, 1, 1, 1, 2]).await;
    relation(&pool, 2, Some(40), json!([proof(s[5], 6)])).await;
    sqlx::query(
        "INSERT INTO review_cases(case_type,severity,status,target_type,target_public_id,
            decision,reviewer_account_id,resolved_at,proposal)
        VALUES('governance','S2','resolved','achievement',$1,'correct',1,now(),$2)",
    )
    .bind(a[0].into_inner())
    .bind(json!({"kind":"organization_relation","action":"remove",
            "role":"affiliation","organization_name":"private-name"}))
    .execute(&pool)
    .await
    .unwrap();
    let w = achievement_lineage_tx_writer();
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        w.merge_sources_and_relations(&mut tx, a[0], &a[1..2])
            .await
            .unwrap_err()
            .status_code(),
        409
    );
    assert_eq!(owners(&mut tx).await, [1, 1, 1, 1, 1, 2]);
    tx.rollback().await.unwrap();
    sqlx::query("DELETE FROM review_cases")
        .execute(&pool)
        .await
        .unwrap();
    relation(
        &pool,
        1,
        Some(40),
        Value::Array((0..5).map(|i| proof(s[i], i as i32 + 1)).collect()),
    )
    .await;
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        w.merge_sources_and_relations(&mut tx, a[0], &a[1..2])
            .await
            .unwrap_err()
            .status_code(),
        409
    );
    assert_eq!(owners(&mut tx).await, [1, 1, 1, 1, 1, 2]);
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
async fn audit_failure_reverts_the_entire_writer_but_keeps_callers_transaction_usable() {
    let (pool, a, s) = fixture("paper", &[1, 2]).await;
    relation(&pool, 2, None, json!([proof(s[1], 2)])).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("ALTER TABLE audit_logs ADD CHECK (operation_id <> 'merge_achievements')")
        .execute(&mut *tx)
        .await
        .unwrap();
    let error = achievement_lineage_tx_writer()
        .merge_sources_and_relations(&mut tx, a[0], &a[1..2])
        .await
        .unwrap_err();
    assert_eq!(error.status_code(), 500);
    assert_eq!(owners(&mut tx).await, [1, 2]);
    let owner: i64 = sqlx::query_scalar("SELECT achievement_id FROM achievement_organizations")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(owner, 2);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn merge_does_not_turn_pending_proof_into_confirmed_evidence_for_a_future_split() {
    let (pool, a, s) = fixture("paper", &[1, 2]).await;
    relation(&pool, 1, Some(40), json!([proof(s[0], 1)])).await;
    relation(&pool, 2, Some(40), json!([proof(s[1], 2)])).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE achievement_organizations SET confirmed=false WHERE achievement_id=2")
        .execute(&mut *tx)
        .await
        .unwrap();
    let err = achievement_lineage_tx_writer()
        .merge_sources_and_relations(&mut tx, a[0], &a[1..2])
        .await
        .unwrap_err();
    assert_eq!(err.status_code(), 409);
    assert_eq!(owners(&mut tx).await, [1, 2]);
    let flags: Vec<bool> =
        sqlx::query_scalar("SELECT confirmed FROM achievement_organizations ORDER BY id")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(flags, [true, false]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn split_respects_existing_governance_links_and_never_broadcasts_topics() {
    let (pool, a, s) = fixture("paper", &[1, 1]).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO achievement_classifications(achievement_id,topic_id,confirmed_by_human)
        VALUES(1,1,true)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE achievements SET publication_status='split',split_into_ids=ARRAY[$1,$2]::uuid[]
            WHERE id=1",
    )
    .bind(a[2].into_inner())
    .bind(Uuid::new_v4())
    .execute(&mut *tx)
    .await
    .unwrap();
    let w = achievement_lineage_tx_writer();
    let groups = [group(a[1], &s[..1]), group(a[2], &s[1..])];
    assert_eq!(
        w.split_sources_and_relations(&mut tx, a[0], &groups)
            .await
            .unwrap_err()
            .status_code(),
        409
    );
    sqlx::query("UPDATE achievements SET split_into_ids[2]=$1 WHERE id=1")
        .bind(a[1].into_inner())
        .execute(&mut *tx)
        .await
        .unwrap();
    w.split_sources_and_relations(&mut tx, a[0], &groups)
        .await
        .unwrap();
    assert_eq!(owners(&mut tx).await, [2, 3]);
    let topics: Vec<i64> =
        sqlx::query_scalar("SELECT achievement_id FROM achievement_classifications")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(topics, [1]);
    let audit: Value = sqlx::query_scalar(
        "SELECT details FROM audit_logs WHERE operation_id='split_achievement'
        AND actor_kind='system' AND target_public_id=$1",
    )
    .bind(a[0].into_inner())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audit["moves"][1]["source_record_id"], s[1].to_string());
    assert_eq!(audit["moves"][1]["to"], a[2].into_inner().to_string());
    assert!(!audit.to_string().contains("private"));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn merge_refuses_removed_topic_and_rolls_back_an_earlier_detail_move() {
    let (pool, a, _) = fixture("patent", &[1, 2]).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql("INSERT INTO patent_publication_versions(achievement_id,office,publication_number,source_record_id)
        VALUES(2,'CN','123A',2);
        INSERT INTO topics(system,system_version,code,name) VALUES('topic','v1','c','Topic');
        INSERT INTO achievement_classifications(achievement_id,topic_id) VALUES(2,1);
        INSERT INTO review_cases(case_type,severity,status,target_type,target_public_id,
            decision,reviewer_account_id,resolved_at,decision_payload)
        SELECT 'governance','S2','resolved','achievement',a.public_id,'correct',1,now(),
            jsonb_build_object('governance_proposal',jsonb_build_object('kind','classification',
                'action','remove','topic_id',t.public_id))
        FROM achievements a CROSS JOIN topics t WHERE a.id=1").execute(&mut *tx).await.unwrap();
    let err = achievement_lineage_tx_writer()
        .merge_sources_and_relations(&mut tx, a[0], &a[1..2])
        .await
        .unwrap_err();
    assert_eq!(err.status_code(), 409);
    let before: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT achievement_id FROM patent_publication_versions),
        (SELECT achievement_id FROM achievement_classifications),(SELECT count(*) FROM audit_logs)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(before, (2, 2, 0));
    assert_eq!(owners(&mut tx).await, [1, 2]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn merge_rejects_excess_distinct_organization_relations_after_deduplication() {
    let (pool, a, _) = fixture("paper", &[1, 2]).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO achievement_organizations(achievement_id,role_code,raw_organization_name)
        SELECT 1+i%2,'affiliation','org-'||i FROM generate_series(1,501) i",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let err = achievement_lineage_tx_writer()
        .merge_sources_and_relations(&mut tx, a[0], &a[1..2])
        .await
        .unwrap_err();
    assert_eq!(err.status_code(), 409);
    assert_eq!(owners(&mut tx).await, [1, 2]);
}
