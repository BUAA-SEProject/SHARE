use super::*;
use crate::{
    ingest::tests::article,
    source::tests::{paper, prepare},
};
use serde_json::json;
use share_core::tx_handoffs::TxServices;

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn archive_receipt_counts_only_new_entities_and_quarantine_reasons() {
    let (state, exec) = fixtures::setup().await;
    sqlx::query("UPDATE pg_temp.collection_tasks SET batch_size=500")
        .execute(&state.pool)
        .await
        .unwrap();
    let rows = crate::envelope::archive()
        .unwrap()
        .map(|item| prepare(&item.unwrap()))
        .collect();
    let saved = process_batch(&state, exec, batch(1, rows, true))
        .await
        .unwrap();
    assert_eq!(
        (
            saved.processed_count,
            saved.new_count,
            saved.updated_count,
            saved.duplicate_count,
            saved.quarantined_count
        ),
        (487, 410, 1, 0, 76)
    );
    assert_eq!(
        saved.quarantine_reason_counts,
        json!({"missing_application_number":64,
        "orphan_supplement":2,"out_of_scope":10})
    );
    let aux = &saved.auxiliary_entity_counts;
    assert_eq!(aux["paper"], 35);
    assert_eq!(aux["patent"], 59);
    assert_eq!(aux["award"], 277);
    assert_eq!(aux["project"], 39);
    let snap = snapshot(&state).await;
    assert_eq!(snap["sources"], 487);
    assert_eq!(snap["works"], 410);
    assert_eq!(snap["reviews"], aux["review_cases"]);
    assert_eq!(snap["events"], aux["outbox_events"]);
    assert_eq!(
        snap["deliveries"].as_i64().unwrap(),
        2 * snap["events"].as_i64().unwrap()
    );
    assert!(saved.publication_pending);
    assert!(
        process_batch(&state, exec, batch(1, vec![], true))
            .await
            .unwrap()
            == saved
    );
    assert_eq!(snapshot(&state).await, snap);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn irreversible_error_or_exhausted_retries_preserve_the_previous_page() {
    for exhausted in [false, true] {
        let (state, exec) = fixtures::setup().await;
        let first = process_batch(&state, exec, batch(1, vec![work()], false))
            .await
            .unwrap();
        let before = snapshot(&state).await;
        let mut page = batch(2, vec![bad(), work()], true);
        if exhausted {
            sqlx::raw_sql(
                "UPDATE pg_temp.collection_tasks SET retry_count=3;
                ALTER TABLE pg_temp.collection_batch_receipts ADD CHECK (batch_seq<2)",
            )
            .execute(&state.pool)
            .await
            .unwrap();
        } else {
            page.source_envelopes[1].1 = "../invalid".into();
        }
        let Err(AppError::Unavailable {
            code: "STORAGE_FAILURE",
            retryable,
            ..
        }) = process_batch(&state, exec, page).await
        else {
            panic!("expected storage failure")
        };
        assert_eq!(retryable, exhausted);
        assert_eq!(
            task_state(&state).await,
            (
                "failed".into(),
                if exhausted { 3 } else { 0 },
                Some("STORAGE_FAILURE".into())
            )
        );
        let closed: bool = sqlx::query_scalar(
            "SELECT lease_token IS NULL AND lease_until IS NULL
            AND finished_at IS NOT NULL AND failure_message='批次未提交' FROM collection_tasks",
        )
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert!(closed);
        assert!(
            process_batch(&state, exec, batch(1, vec![], false))
                .await
                .unwrap()
                == first
        );
        assert_eq!(snapshot(&state).await, before);
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn failed_handoff_and_failed_audit_each_leave_no_partial_failure_state() {
    for constraint in [
        "ALTER TABLE pg_temp.collection_tasks ADD CHECK (status='running')",
        "ALTER TABLE pg_temp.audit_logs ADD CHECK (result<>'failed')",
    ] {
        let (state, exec) = fixtures::setup().await;
        let before = snapshot(&state).await;
        sqlx::query(constraint).execute(&state.pool).await.unwrap();
        let mut page = batch(1, vec![work(), bad()], false);
        page.source_envelopes[1].1 = "../invalid".into();
        assert!(matches!(
            process_batch(&state, exec, page).await,
            Err(AppError::Unavailable {
                code: "STORAGE_FAILURE",
                retryable: true,
                ..
            })
        ));
        assert_eq!(task_state(&state).await, ("running".into(), 0, None));
        assert_eq!(snapshot(&state).await, before);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_logs")
                .fetch_one(&state.pool)
                .await
                .unwrap(),
            0
        );
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn uncertain_commit_or_late_failure_cannot_fail_a_successor() {
    let (state, exec) = fixtures::setup().await;
    let first = process_batch(&state, exec, batch(1, vec![work()], false))
        .await
        .unwrap();
    let before = snapshot(&state).await;
    assert!(
        report_failure(
            &mut state.pool.acquire().await.unwrap(),
            &state,
            None,
            exec,
            1,
            storage_error()
        )
        .await
        .unwrap()
            == first
    );
    sqlx::query(
        "UPDATE pg_temp.collection_tasks SET execution_version=execution_version+1,
        lease_token=gen_random_uuid()",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    assert!(matches!(
        report_failure(
            &mut state.pool.acquire().await.unwrap(),
            &state,
            None,
            exec,
            2,
            storage_error()
        )
        .await,
        Err(AppError::Conflict {
            code: "STOPPED_OR_STALE_EXECUTION",
            ..
        })
    ));
    assert_eq!(task_state(&state).await, ("running".into(), 0, None));
    assert_eq!(snapshot(&state).await, before);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn lease_revoked_by_progress_writer_must_not_commit() {
    let (state, exec) = fixtures::setup().await;
    sqlx::raw_sql(
        "CREATE FUNCTION pg_temp.expire_lease() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN NEW.lease_until=clock_timestamp(); RETURN NEW; END $$;
        CREATE TRIGGER expire_progress BEFORE UPDATE ON pg_temp.collection_tasks
        FOR EACH ROW WHEN (NEW.processed_count>0) EXECUTE FUNCTION pg_temp.expire_lease();",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    let before = snapshot(&state).await;
    assert!(matches!(
        process_batch(&state, exec, batch(1, vec![work()], false)).await,
        Err(AppError::Conflict {
            code: "STOPPED_OR_STALE_EXECUTION",
            ..
        })
    ));
    assert_eq!(snapshot(&state).await, before);
    assert_eq!(task_state(&state).await, ("running".into(), 0, None));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn task_audits_use_actual_task_versions_for_success_and_failure() {
    for failed in [true, false] {
        let (state, exec) = fixtures::setup().await;
        sqlx::query("UPDATE pg_temp.collection_tasks SET version=41")
            .execute(&state.pool)
            .await
            .unwrap();
        let mut page = batch(1, vec![work()], true);
        if failed {
            page.source_envelopes[0].1 = "../invalid".into();
        }
        assert_eq!(process_batch(&state, exec, page).await.is_err(), failed);
        let valid: bool = sqlx::query_scalar(
            "SELECT count(*)=1 FROM pg_temp.audit_logs a
            JOIN pg_temp.collection_tasks t ON t.public_id=a.target_public_id
            WHERE a.target_kind='collection_task' AND a.operation_id='process_batch'
              AND a.before_version=41 AND a.after_version=t.version AND t.version>41
              AND a.reason=$1 AND a.result=$2",
        )
        .bind(if failed {
            "STORAGE_FAILURE"
        } else {
            "batch_committed"
        })
        .bind(if failed { "failed" } else { "succeeded" })
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert!(valid);
    }
}

fn batch(seq: i32, rows: Vec<PreparedSource>, last: bool) -> Batch {
    Batch {
        batch_seq: seq,
        source_envelopes: rows
            .into_iter()
            .enumerate()
            .map(|(i, r)| (r, format!("raw/{seq}/{i}")))
            .collect(),
        cursor: Some(format!("private-watermark-{seq}")),
        last,
    }
}

fn work() -> PreparedSource {
    article(
        "first",
        "Private title",
        json!({"doi":"10.1234/work","authors":["Example"],"topics":[{"id":"not-mapped"}]}),
    )
}

fn bad() -> PreparedSource {
    let mut row = paper("bad", "Bad");
    row.source_fields
        .insert("type".into(), json!("reference-entry"));
    prepare(&row)
}

async fn snapshot(state: &AppState) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
        'sources',(SELECT count(*) FROM source_records),
        'works',(SELECT count(*) FROM achievements),
        'reviews',(SELECT count(*) FROM review_cases),
        'contributions',(SELECT count(*) FROM contributions),
        'events',(SELECT count(*) FROM outbox_events),
        'deliveries',(SELECT count(*) FROM outbox_consumer_deliveries),
        'audits',(SELECT count(*) FROM audit_logs WHERE result='succeeded'),
        'receipts',(SELECT count(*) FROM collection_batch_receipts),
        'processed',processed_count,'cursor',cursor_state)
        FROM collection_tasks",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn four_dispositions_reviews_versions_and_terminal_replay() {
    let (state, exec) = fixtures::setup().await;
    let second = article(
        "second",
        "Private title",
        json!({"doi":"10.1234/work","publication_year":2020}),
    );
    let result = process_batch(
        &state,
        exec,
        batch(1, vec![work(), work(), second, bad()], false),
    )
    .await
    .unwrap();
    assert_eq!(result.task_id, exec.task_id);
    assert_eq!(
        (
            result.processed_count,
            result.new_count,
            result.updated_count,
            result.duplicate_count,
            result.quarantined_count
        ),
        (4, 1, 1, 1, 1)
    );
    assert_eq!(result.quarantine_reason_counts, json!({"invalid_paper":1}));
    assert_eq!(result.auxiliary_entity_counts["paper"], 1);
    assert_eq!(result.auxiliary_entity_counts["source_records"], 3);
    assert_eq!(result.auxiliary_entity_counts["contributions"], 1);
    assert_eq!(result.auxiliary_entity_counts["review_cases"], 2);
    assert_eq!(result.auxiliary_entity_counts["outbox_events"], 2);
    assert!(result.publication_pending);
    assert_eq!(result.committed_cursor, "private-watermark-1");
    let expected = json!({"sources":3,"works":1,"reviews":2,"contributions":1,"events":2,"deliveries":4,
        "audits":3,"receipts":1,"processed":4,"cursor":"private-watermark-1"});
    assert_eq!(snapshot(&state).await, expected);
    let changed: Vec<Value> =
        sqlx::query_scalar("SELECT payload FROM outbox_events ORDER BY object_version")
            .fetch_all(&state.pool)
            .await
            .unwrap();
    assert_eq!(changed[0]["statistical_year"], Value::Null);
    assert_eq!(changed[1]["statistical_year"], 2020);
    let cases: Vec<String> = sqlx::query_scalar(
        "SELECT case_type FROM review_cases
        WHERE cardinality(source_record_ids)=1 AND proposal IS NULL ORDER BY case_type",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap();
    assert_eq!(cases, ["classification_unmapped", "field_missing"]);
    let (details,public_id):(Value,Uuid)=sqlx::query_as("SELECT details,target_public_id FROM audit_logs
         WHERE operation_id='process_batch' AND target_kind='collection_task' AND actor_kind='system'")
         .fetch_one(&state.pool).await.unwrap();
    assert_eq!(public_id, exec.task_id.into_inner());
    assert_eq!(details["actor"], "source_worker");
    assert_eq!(details["batch_seq"], 1);
    for omitted in [
        "Private title",
        "10.1234",
        "Example",
        "raw/",
        "private-watermark",
        "lease_token",
    ] {
        assert!(!details.to_string().contains(omitted))
    }
    let mut retry = batch(1, vec![bad()], true);
    retry.source_envelopes[0].1 = "../invalid".into();
    retry.cursor = None;
    assert!(process_batch(&state, exec, retry).await.unwrap() == result);
    assert_eq!(snapshot(&state).await, expected);
    let end = process_batch(&state, exec, batch(2, vec![work(), bad()], true))
        .await
        .unwrap();
    assert_eq!((end.processed_count, end.duplicate_count), (2, 2));
    assert!(!end.publication_pending);
    let totals: (String, i64, i64, Value, Value, Value) = sqlx::query_as(
        "SELECT status,processed_count,duplicate_count,
       cursor_state,quarantine_reason_counts,auxiliary_entity_counts FROM collection_tasks",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!((&*totals.0, totals.1, totals.2), ("succeeded", 6, 3));
    assert_eq!(totals.3, json!("private-watermark-2"));
    assert_eq!(totals.4, json!({"invalid_paper":1}));
    assert_eq!(totals.5["outbox_events"], 2);
    let terminal = snapshot(&state).await;
    assert!(
        process_batch(&state, exec, batch(1, vec![], false))
            .await
            .unwrap()
            == result
    );
    assert!(
        process_batch(&state, exec, batch(2, vec![], false))
            .await
            .unwrap()
            == end
    );
    assert_eq!(snapshot(&state).await, terminal);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn pending_review_is_new_without_publication_or_quarantine_and_cursor_is_optional() {
    let (state, exec) = fixtures::setup().await;
    let row = article("hold", "Pending", json!({"publication_year":9999}));
    let mut page = batch(1, vec![row], true);
    page.cursor = None;
    let result = process_batch(&state, exec, page).await.unwrap();
    assert_eq!(result.new_count, 1);
    assert_eq!(result.quarantined_count, 0);
    assert_eq!(result.quarantine_reason_counts, json!({}));
    assert_eq!(result.committed_cursor, "");
    assert!(!result.publication_pending);
    assert_eq!(snapshot(&state).await["reviews"], 1);
    let dto = serde_json::to_value(&result).unwrap();
    assert_eq!(dto.as_object().unwrap().len(), 11);
    assert_eq!(dto["task_id"], exec.task_id.into_inner().to_string());
    assert!(
        dto["saved_at"]
            .as_str()
            .unwrap()
            .parse::<DateTime<Utc>>()
            .is_ok()
    );
    assert!(
        process_batch(&state, exec, batch(1, vec![work()], false))
            .await
            .unwrap()
            == result
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn empty_last_page_can_finish_but_oversize_input_cannot_advance() {
    let (state, exec) = fixtures::setup().await;
    sqlx::query("UPDATE pg_temp.collection_tasks SET batch_size=1")
        .execute(&state.pool)
        .await
        .unwrap();
    let before = snapshot(&state).await;
    assert!(
        process_batch(&state, exec, batch(1, vec![work(), bad()], false))
            .await
            .is_err()
    );
    assert_eq!(snapshot(&state).await, before);
    let end = process_batch(&state, exec, batch(1, vec![], true))
        .await
        .unwrap();
    assert_eq!(end.processed_count, 0);
    assert!(!end.publication_pending);
    assert_eq!(snapshot(&state).await["receipts"], 1);
}

async fn task_state(state: &AppState) -> (String, i16, Option<String>) {
    sqlx::query_as("SELECT status,retry_count,failure_code FROM collection_tasks")
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn faults_rollback_all_writes_before_reporting_failure_in_a_new_transaction() {
    for (table, condition) in [
        (
            "outbox_consumer_deliveries",
            "NEW.consumer_name='stats_projector'",
        ),
        ("review_cases", "NEW.case_type='classification_unmapped'"),
        (
            "audit_logs",
            "NEW.target_kind='collection_task' AND NEW.result='succeeded'",
        ),
        ("collection_batch_receipts", "TRUE"),
        (
            "collection_tasks",
            "NEW.processed_count>0 AND NEW.status='running'",
        ),
        ("collection_tasks", "NEW.status='succeeded'"),
    ] {
        let (state, exec) = fixtures::setup().await;
        let before = snapshot(&state).await;
        let op = if table == "collection_tasks" {
            "UPDATE"
        } else {
            "INSERT"
        };
        sqlx::raw_sql(&format!(
            "CREATE TEMP SEQUENCE attempted_failure;
          CREATE FUNCTION pg_temp.simulate_failure() RETURNS trigger LANGUAGE plpgsql AS $$
          BEGIN PERFORM nextval('pg_temp.attempted_failure'); RAISE EXCEPTION 'fixture'; END $$;
          CREATE TRIGGER inject_fault BEFORE {op} ON pg_temp.{table}
          FOR EACH ROW WHEN ({condition}) EXECUTE FUNCTION pg_temp.simulate_failure();"
        ))
        .execute(&state.pool)
        .await
        .unwrap();
        let Err(error) = process_batch(&state, exec, batch(1, vec![work()], true)).await else {
            panic!("fault committed at {table}")
        };
        assert_eq!(error.status_code().as_u16(), 503, "{table}");
        assert!(
            sqlx::query_scalar::<_, bool>("SELECT is_called FROM pg_temp.attempted_failure")
                .fetch_one(&state.pool)
                .await
                .unwrap(),
            "{table}"
        );
        assert_eq!(snapshot(&state).await, before, "{table}");
        assert_eq!(
            task_state(&state).await,
            ("retrying".into(), 1, Some("STORAGE_FAILURE".into()))
        );
        let failure:Value=sqlx::query_scalar("SELECT details FROM audit_logs WHERE result='failed' AND target_kind='collection_task'")
            .fetch_one(&state.pool).await.unwrap();
        assert_eq!(failure["batch_seq"], 1);
        assert!(!failure.to_string().contains("fixture"));
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn unimplemented_owners_are_not_bypassed() {
    for task_stub in [true, false] {
        let (mut state, exec) = fixtures::setup().await;
        let stub = TxServices::unimplemented();
        if task_stub {
            state.tx_services.collection_task = stub.collection_task;
        } else {
            state.tx_services.review_case = stub.review_case;
        }
        let before = snapshot(&state).await;
        assert!(matches!(
            process_batch(&state, exec, batch(1, vec![work()], true)).await,
            Err(AppError::Unavailable {
                code: "TX_HANDOFF_NOT_IMPLEMENTED",
                ..
            })
        ));
        assert_eq!(snapshot(&state).await, before);
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn two_callers_get_identical_receipts_and_one_set_of_effects() {
    let (state, exec) = fixtures::setup().await;
    let (a, b) = tokio::join!(
        process_batch(&state, exec, batch(1, vec![work()], false)),
        process_batch(&state, exec, batch(1, vec![work()], false))
    );
    assert!(a.unwrap() == b.unwrap());
    let saved = snapshot(&state).await;
    assert_eq!(saved["receipts"], 1);
    assert_eq!(saved["processed"], 1);
    assert_eq!(saved["events"], 1);
}

#[tokio::test]
#[ignore = "需要本地 PostgreSQL Schema v2"]
async fn untitled_project_only_increments_quarantine_counts() {
    let (state, exec) = fixtures::setup().await;
    let mut row = paper("G123", "");
    row.kind = share_domain::AchievementType::Project;
    row.source = "openalex_awards".into();
    row.source_fields.insert("display_name".into(), Value::Null);
    let result = process_batch(&state, exec, batch(1, vec![prepare(&row)], true))
        .await
        .unwrap();
    assert_eq!(result.quarantined_count, 1);
    assert_eq!(
        result.quarantine_reason_counts,
        json!({"missing_project_title":1})
    );
    assert_eq!(result.auxiliary_entity_counts["review_cases"], 0);
    let saved:bool = sqlx::query_scalar("SELECT quality_status='quarantined' AND quarantine_reason='missing_project_title' FROM source_records")
        .fetch_one(&state.pool).await.unwrap();
    assert!(saved);
}

#[tokio::test]
#[ignore = "需要本地 PostgreSQL 17"]
async fn repeated_keys_orcid_exclusion_and_ordered_versions_survive_replay() {
    let (state, exec) = fixtures::setup().await;
    sqlx::raw_sql(
        r#"CREATE TEMP TABLE disambiguation_exclusions (LIKE public.disambiguation_exclusions INCLUDING ALL);
           UPDATE collection_tasks SET scope_params='{"dataset_name":"normalized-records.jsonl"}';
           INSERT INTO scholars(name,normalized_name,orcid,publication_status)
             VALUES ('李明','李明','0000-0002-1825-0097','published');
           INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学');
           INSERT INTO organization_source_mappings(source_id,external_org_key,organization_id)
             SELECT source_id,'ror-a',1 FROM collection_tasks;
           INSERT INTO disambiguation_exclusions(id,pair_kind,primary_scholar_id,organization_id,raw_name)
             VALUES (1,'contribution_link',1,1,'李明');"#,
    ).execute(&state.pool).await.unwrap();
    let page = || {
        let a = json!({"name":"张华","id":"a","orcid":"0000-0002-1825-009X"});
        let b = json!({"name":"张华","id":"b","orcid":"0000-0002-1825-009X"});
        let c = json!({"name":"李明","id":"c","orcid":"0000-0002-1825-0097",
            "institutions":[{"name":"甲大学","id":"unmapped","ror":"ror-a"}]});
        batch(
            1,
            vec![
                article(
                    "one",
                    "研究甲",
                    json!({"doi":"10.1234/one","authors":[a,a,c,b]}),
                ),
                article("two", "研究乙", json!({"doi":"10.1234/two","authors":[b]})),
            ],
            true,
        )
    };
    let first = process_batch(&state, exec, page()).await.unwrap();
    let counts = &first.auxiliary_entity_counts;
    assert_eq!(counts["contributions"], 4);
    assert_eq!(counts["scholars"], 2);
    assert_eq!(counts["outbox_events"], 6);
    assert!(first == process_batch(&state, exec, page()).await.unwrap());
    let versions:Vec<(String,i64)> = sqlx::query_as(
        "SELECT s.name,e.object_version FROM outbox_events e JOIN scholars s ON s.public_id=e.object_public_id
         WHERE e.object_kind='scholar' ORDER BY e.id")
        .fetch_all(&state.pool).await.unwrap();
    assert_eq!(
        versions,
        [
            ("张华".into(), 2),
            ("李明".into(), 2),
            ("张华".into(), 3),
            ("张华".into(), 4)
        ]
    );
    let valid: bool = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM outbox_consumer_deliveries)=12 AND
         EXISTS(SELECT FROM contributions c JOIN scholars s ON c.scholar_id=s.id
                WHERE c.source_author_key='c' AND s.orcid IS NULL AND c.affiliation_org_id=1)",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert!(valid);
}
