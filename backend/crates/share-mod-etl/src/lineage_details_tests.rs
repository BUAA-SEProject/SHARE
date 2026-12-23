use crate::{achievement_lineage_tx_writer, lineage_tests::fixture};
use share_core::tx_handoffs::AchievementSplitPartition as Group;
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn patent_merge_preserves_survivor_id_full_number_office_and_all_sources() {
    let (pool, a, _) = fixture("patent", &[1, 2]).await;
    sqlx::query(
        "INSERT INTO patent_publication_versions
        (achievement_id,office,publication_number,kind_code,is_grant,source_record_id)
        VALUES (2,'CN','123A','A',false,2),(1,'CN','123A','A',false,1),
               (2,'CN','123B','B',true,2),(2,'US','123A','A',false,2)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let original: Uuid = sqlx::query_scalar(
        "SELECT public_id FROM patent_publication_versions WHERE achievement_id=1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    achievement_lineage_tx_writer()
        .merge_sources_and_relations(&mut tx, a[0], &a[1..2])
        .await
        .unwrap();
    let rows: Vec<(i64, i64, Uuid, bool)> = sqlx::query_as(
        "SELECT achievement_id,source_record_id,public_id,is_grant
        FROM patent_publication_versions ORDER BY office,publication_number",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], (1, 1, original, false));
    assert_eq!((rows[1].0, rows[1].1, rows[1].3), (1, 2, true));
    assert_eq!((rows[2].0, rows[2].1, rows[2].3), (1, 2, false));
    let sources: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM source_records WHERE achievement_id=1 ORDER BY id")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(sources, [1, 2]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn funding_merge_only_collapses_identical_events_with_known_year_and_grant_number() {
    let (pool, a, _) = fixture("project", &[1, 2]).await;
    sqlx::query(
        "INSERT INTO project_annual_fundings
        (achievement_id,fiscal_year,external_grant_id,amount,currency,source_record_id)
        VALUES (2,2024,'A',9999999999999999.99,'USD',2),(1,2024,'A',9999999999999999.99,'USD',1),
        (2,2025,'A',0.01,'USD',2),(2,2024,'B',NULL,NULL,2),
        (1,2024,NULL,NULL,NULL,1),(2,2024,NULL,NULL,NULL,2),
        (1,2024,' ',NULL,NULL,1),(2,2024,' ',NULL,NULL,2)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    achievement_lineage_tx_writer()
        .merge_sources_and_relations(&mut tx, a[0], &a[1..2])
        .await
        .unwrap();
    let rows: Vec<(i64,i64,Option<String>)> = sqlx::query_as(
        "SELECT achievement_id,source_record_id,amount::text FROM project_annual_fundings ORDER BY id")
        .fetch_all(&mut *tx).await.unwrap();
    assert_eq!(
        rows,
        vec![
            (1, 1, Some("9999999999999999.99".into())),
            (1, 2, Some("0.01".into())),
            (1, 2, None),
            (1, 1, None),
            (1, 2, None),
            (1, 1, None),
            (1, 2, None)
        ]
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn split_moves_each_detail_by_source_without_cross_target_deduplication() {
    for (kind,insert,select) in [
        ("patent", "INSERT INTO patent_publication_versions(achievement_id,source_record_id,office,publication_number)
        VALUES (1,1,'CN','123A'),(1,2,'CN','123B')",
        "SELECT achievement_id FROM patent_publication_versions ORDER BY source_record_id"),
        ("project","INSERT INTO project_annual_fundings(achievement_id,source_record_id,fiscal_year,external_grant_id,amount,currency)
        VALUES (1,1,2024,'A',1,'USD'),(1,2,2024,'A',2,'USD')",
        "SELECT achievement_id FROM project_annual_fundings ORDER BY source_record_id"),
    ]{
        let (pool,a,s) = fixture(kind,&[1,1]).await;
        sqlx::query(insert).execute(&pool).await.unwrap();
        let mut tx=pool.begin().await.unwrap();
        achievement_lineage_tx_writer().split_sources_and_relations(&mut tx,a[0],&[
            Group{replacement_id:a[1],source_record_ids:vec![s[1]]},
            Group{replacement_id:a[2],source_record_ids:vec![s[0]]},
        ]).await.unwrap();
        let owners:Vec<i64> = sqlx::query_scalar(select).fetch_all(&mut *tx).await.unwrap();
        assert_eq!(owners,[3,2]);
        tx.rollback().await.unwrap();
        let owners:Vec<i64> = sqlx::query_scalar(select).fetch_all(&pool).await.unwrap();
        assert_eq!(owners,[1,1]);
    }
}

async fn rejects_merge(kind: &str, insert: &str) {
    let (pool, a, _) = fixture(kind, &[1, 2, 3]).await;
    sqlx::query(insert).execute(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let snapshot = "SELECT jsonb_agg(to_jsonb(d) ORDER BY id)::text FROM (
        SELECT id,achievement_id,source_record_id FROM patent_publication_versions
        UNION ALL SELECT id,achievement_id,source_record_id FROM project_annual_fundings) d";
    let before: String = sqlx::query_scalar(snapshot)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let err = achievement_lineage_tx_writer()
        .merge_sources_and_relations(&mut tx, a[0], &a[1..2])
        .await
        .unwrap_err();
    assert_eq!(err.status_code(), 409);
    let after: String = sqlx::query_scalar(snapshot)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(before, after);
    let owners: Vec<i64> =
        sqlx::query_scalar("SELECT achievement_id FROM source_records ORDER BY id")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(owners, [1, 2, 3]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn merge_rejects_conflicting_patent_facts_and_a_single_cent_difference() {
    rejects_merge(
        "patent",
        "INSERT INTO patent_publication_versions
        (achievement_id,source_record_id,office,publication_number,published_on,date_precision)
        VALUES (1,1,'CN','123A','2024-01-01','day'),(2,2,'CN','123A','2024-01-01','year')",
    )
    .await;
    rejects_merge(
        "project",
        "INSERT INTO project_annual_fundings
        (achievement_id,source_record_id,fiscal_year,external_grant_id,amount,currency)
        VALUES (1,1,2024,'A',9999999999999999.99,'USD'),(2,2,2024,'A',9999999999999999.98,'USD')",
    )
    .await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn merge_rejects_wrong_type_or_mismatched_source_in_either_direction() {
    rejects_merge("project","INSERT INTO patent_publication_versions(achievement_id,source_record_id,office,publication_number)
        VALUES(2,2,'CN','123A')").await;
    rejects_merge(
        "patent",
        "INSERT INTO project_annual_fundings(achievement_id,source_record_id,fiscal_year)
        VALUES(2,2,2024)",
    )
    .await;
    rejects_merge("patent","INSERT INTO patent_publication_versions(achievement_id,source_record_id,office,publication_number)
        VALUES(3,2,'CN','123A')").await;
    rejects_merge(
        "project",
        "INSERT INTO project_annual_fundings(achievement_id,source_record_id,fiscal_year)
        VALUES(2,3,2024)",
    )
    .await;
    rejects_merge(
        "project",
        "INSERT INTO project_annual_fundings(achievement_id,source_record_id,fiscal_year)
        VALUES(2,1,2024)",
    )
    .await;
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn merge_rejects_more_than_thirty_versions_or_one_hundred_funding_events() {
    rejects_merge("patent","INSERT INTO patent_publication_versions(achievement_id,source_record_id,office,publication_number)
        SELECT i%2+1,i%2+1,'CN',i||'A' FROM generate_series(1,31) i").await;
    rejects_merge(
        "project",
        "INSERT INTO project_annual_fundings(achievement_id,source_record_id,fiscal_year)
        SELECT i%2+1,i%2+1,2024 FROM generate_series(1,101) i",
    )
    .await;
}

async fn histories(
    kind: &str,
    owners: &[i64],
) -> (sqlx::PgPool, Vec<share_domain::AchievementId>, Vec<Uuid>) {
    let (pool, mut a, sources) = fixture(kind, owners).await;
    let replacements: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO achievements(type,title,normalized_title)
         SELECT $1,'Replacement','replacement' FROM generate_series(1,3) RETURNING public_id",
    )
    .bind(kind)
    .fetch_all(&pool)
    .await
    .unwrap();
    a.extend(replacements.into_iter().map(share_domain::AchievementId));
    let insert = if kind == "patent" {
        "INSERT INTO patent_publication_versions(achievement_id,source_record_id,office,publication_number,kind_code,published_on,date_precision,is_grant)
         SELECT achievement_id,id,'CN','123PrivateB','B','2024-02-29','day',true FROM source_records"
    } else {
        "INSERT INTO project_annual_fundings(achievement_id,source_record_id,fiscal_year,external_grant_id,amount,currency)
         SELECT achievement_id,id,2024,'PrivateGrant',9999999999999999.99,'USD' FROM source_records"
    };
    sqlx::query(insert).execute(&pool).await.unwrap();
    (pool, a, sources)
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn split_after_merging_duplicate_evidence_restores_each_original_id_and_source() {
    for (kind,query) in [
        ("patent","SELECT public_id,source_record_id,office||publication_number||kind_code||published_on::text||date_precision||is_grant::text
            FROM patent_publication_versions ORDER BY source_record_id"),
        ("project","SELECT public_id,source_record_id,fiscal_year::text||external_grant_id||amount::text||currency
            FROM project_annual_fundings ORDER BY source_record_id")
    ] {
        let (pool,a,s)=histories(kind,&[1,2]).await;
        let original:Vec<(Uuid,i64,String)> = sqlx::query_as(query).fetch_all(&pool).await.unwrap();
        let w=achievement_lineage_tx_writer();
        let mut tx=pool.begin().await.unwrap();
        w.merge_sources_and_relations(&mut tx,a[0],&a[1..2]).await.unwrap();
        let merged:Vec<(Uuid,i64,String)> = sqlx::query_as(query).fetch_all(&mut *tx).await.unwrap();
        assert_eq!(merged,&original[..1]);
        tx.commit().await.unwrap();
        let mut tx=pool.begin().await.unwrap();
        w.split_sources_and_relations(&mut tx,a[0],&[
            Group{replacement_id:a[3],source_record_ids:vec![s[1]]},
            Group{replacement_id:a[4],source_record_ids:vec![s[0]]},
        ]).await.unwrap();
        let split:Vec<(Uuid,i64,String)> = sqlx::query_as(query).fetch_all(&mut *tx).await.unwrap();
        assert_eq!(split,original);
        let owners:Vec<i64>=sqlx::query_scalar("SELECT achievement_id FROM (
            SELECT achievement_id,source_record_id FROM patent_publication_versions
            UNION ALL SELECT achievement_id,source_record_id FROM project_annual_fundings) d
            ORDER BY source_record_id").fetch_all(&mut *tx).await.unwrap();
        assert_eq!(owners,[5,4]);
        let audit:Vec<String>=sqlx::query_scalar("SELECT details::text FROM audit_logs")
            .fetch_all(&mut *tx).await.unwrap();
        assert!(audit.iter().all(|r| !r.contains("Private") && !r.contains("9999999999999999.99") && !r.contains("2024-02-29")));
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn chained_merges_reassign_prior_duplicates_to_the_new_survivor() {
    let (pool, a, s) = histories("project", &[1, 2, 3]).await;
    let query = "SELECT public_id FROM project_annual_fundings ORDER BY source_record_id";
    let original: Vec<Uuid> = sqlx::query_scalar(query).fetch_all(&pool).await.unwrap();
    let w = achievement_lineage_tx_writer();
    let mut tx = pool.begin().await.unwrap();
    w.merge_sources_and_relations(&mut tx, a[0], &a[1..2])
        .await
        .unwrap();
    w.merge_sources_and_relations(&mut tx, a[2], &a[..1])
        .await
        .unwrap();
    let merged: Vec<Uuid> = sqlx::query_scalar(query).fetch_all(&mut *tx).await.unwrap();
    assert_eq!(merged, [original[2]]);
    let groups: Vec<Group> = (0..3)
        .map(|i| Group {
            replacement_id: a[3 + i],
            source_record_ids: vec![s[i]],
        })
        .collect();
    w.split_sources_and_relations(&mut tx, a[2], &groups)
        .await
        .unwrap();
    let restored: Vec<Uuid> = sqlx::query_scalar(query).fetch_all(&mut *tx).await.unwrap();
    assert_eq!(restored, original);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn split_rejects_changed_retained_facts_or_source_version() {
    for sql in [
        "UPDATE project_annual_fundings SET amount=9999999999999999.98",
        "UPDATE source_records SET content_version=3 WHERE id=2",
        "UPDATE project_annual_fundings SET source_record_id=2",
        "DELETE FROM project_annual_fundings",
    ] {
        let (pool, a, s) = histories("project", &[1, 2]).await;
        let w = achievement_lineage_tx_writer();
        let mut tx = pool.begin().await.unwrap();
        w.merge_sources_and_relations(&mut tx, a[0], &a[1..2])
            .await
            .unwrap();
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
        let error = w
            .split_sources_and_relations(
                &mut tx,
                a[0],
                &[
                    Group {
                        replacement_id: a[3],
                        source_record_ids: vec![s[0]],
                    },
                    Group {
                        replacement_id: a[4],
                        source_record_ids: vec![s[1]],
                    },
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.status_code(), 409);
        let owners: Vec<i64> = sqlx::query_scalar("SELECT achievement_id FROM source_records")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        assert_eq!(owners, [1, 1]);
    }
}
