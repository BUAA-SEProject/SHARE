//! AC06 and AC08 through the batch API. The fixture's single connection
//! confines the fault, receipts, mock writers and every entity to pg_temp.
use super::{AppError, AppState, Batch, Execution, PreparedSource, fixtures::setup, process_batch};
use crate::{
    envelope::parse_line,
    source::tests::{paper, prepare},
};
use serde_json::{Value, json};
use share_domain::{DataScope, TaskId};
use uuid::Uuid;

const NEW_PER_BATCH: i32 = 997;

fn study(number: i32, update: bool) -> PreparedSource {
    let mut row = paper(&format!("study-{number}"), &format!("Study {number}"));
    row.data_scope = DataScope::Simulated;
    row.source_fields
        .insert("doi".into(), json!(format!("10.5555/ac06.{number}")));
    if update {
        row.source_fields
            .insert("publication_year".into(), json!(2024));
    }
    prepare(&row)
}

fn page(seq: i32) -> Batch {
    let base = (seq - 1) * NEW_PER_BATCH;
    let mut invalid = paper(&format!("bad-{seq}"), "Excluded");
    invalid.data_scope = DataScope::Simulated;
    invalid
        .source_fields
        .insert("type".into(), json!("reference-entry"));
    // Exercise the duplicate, changed version and review before the injected
    // fault. Rebuild the full input again on replay rather than sending [].
    let rows = [
        study(base, false),
        study(base, false),
        study(base, true),
        prepare(&invalid),
    ]
    .into_iter()
    .chain((1..NEW_PER_BATCH).map(|i| study(base + i, false)));
    Batch {
        batch_seq: seq,
        source_envelopes: rows
            .enumerate()
            .map(|(i, r)| (r, format!("scale/{seq}/{i}")))
            .collect(),
        cursor: Some(format!("page-{seq}")),
        last: seq == 10,
    }
}

async fn progress(state: &AppState, exec: Execution) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
           'counts',jsonb_build_array(processed_count,new_count,updated_count,duplicate_count,quarantined_count),
           'cursor',cursor_state,'reasons',quarantine_reason_counts,'auxiliary',auxiliary_entity_counts,
           'receipts',(SELECT count(*) FROM pg_temp.collection_batch_receipts WHERE task_id=t.id),
           'sources',(SELECT count(*) FROM pg_temp.source_records),
           'works',(SELECT count(*) FROM pg_temp.achievements),
           'reviews',(SELECT count(*) FROM pg_temp.review_cases),
           'events',(SELECT count(*) FROM pg_temp.outbox_events),
           'deliveries',(SELECT count(*) FROM pg_temp.outbox_consumer_deliveries),
           'successful_audits',(SELECT count(*) FROM pg_temp.audit_logs WHERE result='succeeded'))
         FROM pg_temp.collection_tasks t WHERE t.public_id=$1")
        .bind(exec.task_id.into_inner()).fetch_one(&state.pool).await.unwrap()
}

// A nontransactional sequence proves PostgreSQL reached the fault and
// permits the identical page to succeed exactly once on retry.
async fn fail_then_reassign(state: &AppState, owner: Execution) -> Execution {
    let before = progress(state, owner).await;
    assert_eq!(before["counts"], json!([5000, 4985, 5, 5, 5]));
    assert_eq!(before["cursor"], "page-5");
    sqlx::raw_sql(
        "CREATE TEMP SEQUENCE scale_failure;
         CREATE FUNCTION pg_temp.fail_first_attempt() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF nextval('pg_temp.scale_failure')=1 THEN
                 RAISE EXCEPTION 'injected temporary failure';
             END IF;
             RETURN NEW;
         END; $$;
         CREATE TRIGGER scale_failure BEFORE INSERT ON pg_temp.achievements
         FOR EACH ROW WHEN (NEW.title='Study 4987') EXECUTE FUNCTION pg_temp.fail_first_attempt();",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    assert!(matches!(
        process_batch(state, owner, page(6)).await,
        Err(AppError::Unavailable {
            code: "STORAGE_FAILURE",
            retryable: true,
            ..
        })
    ));
    assert_eq!(progress(state, owner).await, before);
    // Simulate 02 dispatching the retry, including a new execution and
    // lease. No real scheduling delay is needed in the isolated fixture.
    let (execution_version,lease_token)=sqlx::query_as(
        "UPDATE pg_temp.collection_tasks SET status='running',execution_version=execution_version+1,
            lease_token=gen_random_uuid(),lease_until=clock_timestamp()+interval '1 hour',
            version=version+1,next_attempt_at=clock_timestamp()
         WHERE public_id=$1 AND status='retrying' AND retry_count=1 AND failure_code='STORAGE_FAILURE'
           AND lease_token IS NULL AND lease_until IS NULL AND (SELECT is_called FROM pg_temp.scale_failure)
         RETURNING execution_version,lease_token")
        .bind(owner.task_id.into_inner()).fetch_one(&state.pool).await.unwrap();
    Execution {
        execution_version,
        lease_token,
        ..owner
    }
}

async fn add_remaining_studies(state: &AppState, previous: Execution) {
    // The 10,000-input test necessarily has fewer than 10,000 distinct
    // works. Do not change its receipts or count the non-new observations.
    let (id,execution_version,lease_token):(Uuid,i64,Uuid)=sqlx::query_as(
        "INSERT INTO pg_temp.collection_tasks(source_id,data_scope,mapping_version,created_by,status,lease_token,lease_until,started_at)
         SELECT source_id,data_scope,mapping_version,created_by,'running',gen_random_uuid(),now()+interval '1 hour',now()
         FROM pg_temp.collection_tasks WHERE public_id=$1 AND status='succeeded' AND retry_count=0
            AND failure_code IS NULL AND lease_token IS NULL AND finished_at IS NOT NULL
         RETURNING public_id,execution_version,lease_token")
        .bind(previous.task_id.into_inner()).fetch_one(&state.pool).await.unwrap();
    let exec = Execution {
        task_id: TaskId(id),
        execution_version,
        lease_token,
    };
    let page = Batch {
        batch_seq: 1,
        source_envelopes: (10 * NEW_PER_BATCH..10_000)
            .map(|i| (study(i, false), format!("extra/{i}")))
            .collect(),
        cursor: Some("end".into()),
        last: true,
    };
    let saved = process_batch(state, exec, page).await.unwrap();
    assert_eq!((saved.processed_count, saved.new_count), (30, 30));
    let counts:(i64,i64,i64,i64)=sqlx::query_as(
        "SELECT count(*),count(DISTINCT doi),count(*) FILTER(WHERE version=2 AND statistical_year=2024),
            count(*) FILTER(WHERE data_scope='simulated' AND publication_status='published')
         FROM pg_temp.achievements")
        .fetch_one(&state.pool).await.unwrap();
    assert_eq!(counts, (10_000, 10_000, 10, 10_000));
}

#[tokio::test]
#[ignore = "AC06 requires PostgreSQL Schema v2 and 10000 observations"]
async fn ten_full_batches_roll_back_retry_replay_and_reach_ten_thousand_distinct_works() {
    let (state, mut owner) = setup().await;
    sqlx::query("UPDATE pg_temp.collection_tasks SET batch_size=1000,data_scope='simulated' WHERE public_id=$1")
        .bind(owner.task_id.into_inner()).execute(&state.pool).await.unwrap();
    let mut receipts = Vec::new();
    for seq in 1..=10 {
        if seq == 6 {
            owner = fail_then_reassign(&state, owner).await;
        }
        let saved = process_batch(&state, owner, page(seq)).await.unwrap();
        assert_eq!(
            (
                saved.processed_count,
                saved.new_count,
                saved.updated_count,
                saved.duplicate_count,
                saved.quarantined_count
            ),
            (1000, 997, 1, 1, 1),
            "batch {seq}"
        );
        assert_eq!(saved.committed_cursor, format!("page-{seq}"));
        assert_eq!(saved.quarantine_reason_counts, json!({"invalid_paper":1}));
        assert!(saved.publication_pending);
        receipts.push(saved);
    }
    let committed = progress(&state, owner).await;
    assert_eq!(
        committed,
        json!({
            "counts":[10000,9970,10,10,10],"cursor":"page-10","reasons":{"invalid_paper":10},
            "auxiliary":{"paper":9970,"source_records":9990,"review_cases":10,"outbox_events":9980,
                "scholars":0,"organizations":0,"classifications":0,"contributions":0},
            "receipts":10,"sources":9990,"works":9970,"reviews":10,
            "events":9980,"deliveries":19960,"successful_audits":9990
        })
    );
    for (seq, expected) in (1..=10).zip(receipts) {
        let replay = process_batch(&state, owner, page(seq)).await.unwrap();
        assert!(replay == expected, "receipt {seq} changed during replay");
    }
    assert_eq!(progress(&state, owner).await, committed);
    add_remaining_studies(&state, owner).await;
}

#[tokio::test]
#[ignore = "AC08 requires PostgreSQL Schema v2"]
async fn authorless_paper_missing_patent_and_merged_award_keep_separate_evidence() {
    let (state, owner) = setup().await;
    let pending = json!({
       "source":"nhri_patents","source_record_id":"notice","source_url":"https://example.org/notice",
       "kind":"patent","title":"Pending disclosure","source_fields":{"publication_number_raw":"112345678B"}
    });
    let merged = json!({
       "source":"cie_award","source_record_id":"2025:自然科学奖:一等奖:3","source_url":"https://example.org/awards",
       "kind":"award","title":"Combined column","source_fields":{
           "award_year":2025,"award_category":"自然科学奖","grade":"一等奖","status":"正式授奖",
           "persons_raw":"示例甲（示例单位）","persons":["示例甲"],"organizations_raw":"示例单位"
       }
    });
    let rows = [
        prepare(&paper("no-authors", "Authorless")),
        prepare(&parse_line(pending.to_string().as_bytes()).unwrap()),
        prepare(&parse_line(merged.to_string().as_bytes()).unwrap()),
    ];
    let input = Batch {
        batch_seq: 1,
        last: true,
        cursor: None,
        source_envelopes: rows
            .into_iter()
            .enumerate()
            .map(|(i, r)| (r, format!("edge/{i}")))
            .collect(),
    };
    let saved = process_batch(&state, owner, input).await.unwrap();
    assert_eq!(
        (
            saved.processed_count,
            saved.new_count,
            saved.quarantined_count
        ),
        (3, 2, 1)
    );
    assert_eq!(
        saved.quarantine_reason_counts,
        json!({"missing_application_number":1})
    );
    let valid:bool=sqlx::query_scalar(
        "SELECT (SELECT count(*)=3 FROM pg_temp.source_records)
            AND (SELECT count(*)=2 FROM pg_temp.achievements)
            AND EXISTS(SELECT 1 FROM pg_temp.source_records r JOIN pg_temp.achievements a ON a.id=r.achievement_id
                WHERE r.raw_object_key='edge/0' AND r.quality_status='normalized'
                   AND a.type='paper' AND a.publication_status='published')
            AND EXISTS(SELECT 1 FROM pg_temp.source_records r JOIN pg_temp.review_cases c
                ON r.public_id=ANY(c.source_record_ids) WHERE r.raw_object_key='edge/1'
                AND r.achievement_id IS NULL AND r.quality_status='pending_link'
                AND c.case_type='identity_unknown' AND c.quarantine_reason='missing_application_number')
            AND EXISTS(SELECT 1 FROM pg_temp.source_records r JOIN pg_temp.achievements a ON a.id=r.achievement_id
                WHERE r.raw_object_key='edge/2' AND r.quality_status='normalized'
                  AND a.type='award' AND a.publication_status='published'
                  AND NOT a.type_details ? 'persons_raw')
            AND NOT EXISTS(SELECT 1 FROM pg_temp.patent_publication_versions)
            AND NOT EXISTS(SELECT 1 FROM pg_temp.scholars)
            AND NOT EXISTS(SELECT 1 FROM pg_temp.contributions)
            AND NOT EXISTS(SELECT 1 FROM pg_temp.achievement_organizations)")
        .fetch_one(&state.pool).await.unwrap();
    assert!(
        valid,
        "AC08 requires linked paper/award, an isolated patent and no inferred people or affiliations"
    );
}

#[tokio::test]
#[ignore = "Realistic 5x200 multi-author OpenAlex throughput benchmark requiring local PG17"]
async fn realistic_multi_author_batch_benchmark() {
    let (state, owner) = setup().await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE disambiguation_exclusions (LIKE public.disambiguation_exclusions INCLUDING ALL);
         UPDATE pg_temp.data_sources SET source_code='openalex', acquisition_method='api', allowed_hosts=ARRAY['api.openalex.org'], entrypoints=ARRAY['https://api.openalex.org/works'] WHERE id=(SELECT source_id FROM pg_temp.collection_tasks WHERE public_id=(SELECT public_id FROM pg_temp.collection_tasks LIMIT 1));
         UPDATE pg_temp.collection_tasks SET batch_size=200, data_scope='real', started_at=now()-interval '1 minute';",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    let source_id: i64 = sqlx::query_scalar("SELECT source_id FROM pg_temp.collection_tasks LIMIT 1")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    // Seed 5 confirmed universities + 12 approved OpenAlex topics
    for i in 1..=5_i64 {
        let org_id: i64 = sqlx::query_scalar(
            "INSERT INTO pg_temp.organizations(canonical_name, normalized_name)
             VALUES($1, $2) RETURNING id",
        )
        .bind(format!("University {i}"))
        .bind(format!("university {i}"))
        .fetch_one(&state.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pg_temp.organization_source_mappings(source_id, external_org_key, organization_id, confirmed)
             VALUES($1, $2, $3, true)",
        )
        .bind(source_id)
        .bind(format!("I10000{i}"))
        .bind(org_id)
        .execute(&state.pool)
        .await
        .unwrap();
    }
    for t in 1..=12_i64 {
        let topic_id: i64 = sqlx::query_scalar(
            "INSERT INTO pg_temp.topics(system, system_version, code, name)
             VALUES('openalex_topics', 'v1', $1, $2) RETURNING id",
        )
        .bind(format!("T{t:04}"))
        .bind(format!("Topic {t}"))
        .fetch_one(&state.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pg_temp.classification_mappings(source_system, source_version, source_code, target_topic_id, target_system_version, status, approved_at)
             VALUES('openalex', 'v1', $1, $2, 'v1', 'approved', now() - interval '1 day')",
        )
        .bind(format!("https://openalex.org/T{t:04}"))
        .bind(topic_id)
        .execute(&state.pool)
        .await
        .unwrap();
    }

    let make_batch = |seq: i32| -> Batch {
        let mut envelopes = Vec::with_capacity(200);
        for idx in 0..200_i32 {
            let pid = (seq - 1) * 200 + idx;
            let mut authors = Vec::with_capacity(7);
            for a in 0..7_i32 {
                // ~30% returning authors across batches, ~70% new authors; 80% carry ORCID
                let author_num = if a < 2 {
                    (pid + a * 37) % 180
                } else {
                    1000 + pid * 5 + (a - 2)
                };
                let org_a = ((pid + a) % 5) + 1;
                let org_b = ((pid + a + 2) % 5) + 1;
                let orcid = if (author_num % 5) != 0 {
                    Some(format!("https://orcid.org/0000-0002-{:04}-{:04}", author_num / 10000, author_num % 10000))
                } else {
                    None
                };
                authors.push(json!({
                    "id": format!("https://openalex.org/A{author_num:07}"),
                    "name": format!("Author{author_num} Zhang"),
                    "orcid": orcid,
                    "institutions": [
                        {"id": format!("I10000{org_a}"), "name": format!("University {org_a}")},
                        {"id": format!("I10000{org_b}"), "name": format!("University {org_b}")}
                    ]
                }));
            }
            let topics: Vec<Value> = (0..3_i32)
                .map(|k| {
                    let tid = ((pid + k) % 12) + 1;
                    json!({
                        "source_system": "openalex",
                        "source_version": "v1",
                        "source_code": format!("https://openalex.org/T{tid:04}"),
                        "display_name": format!("Topic {tid}")
                    })
                })
                .collect();
            let row = json!({
                "source": "openalex",
                "source_record_id": format!("W9000{pid:06}"),
                "source_url": format!("https://openalex.org/W9000{pid:06}"),
                "kind": "paper",
                "title": format!("Scalable Scientific Computing Study {pid}"),
                "source_fields": {
                    "type": "article",
                    "doi": format!("10.9999/bench.{pid:06}"),
                    "publication_year": 2024,
                    "venue": "Journal of Benchmark Engineering",
                    "authors": authors,
                    "topics": topics
                }
            });
            envelopes.push((
                prepare(&parse_line(row.to_string().as_bytes()).unwrap()),
                format!("bench/p{pid:06}.json"),
            ));
        }
        Batch {
            batch_seq: seq,
            source_envelopes: envelopes,
            cursor: Some(format!("cursor-{seq}")),
            last: seq == 5,
        }
    };

    let t_total = std::time::Instant::now();
    let mut per_batch_ms = Vec::new();
    for seq in 1..=5 {
        let t0 = std::time::Instant::now();
        let saved = process_batch(&state, owner, make_batch(seq)).await.unwrap();
        let ms = t0.elapsed().as_millis();
        per_batch_ms.push(ms);
        assert_eq!(saved.processed_count, 200);
        assert_eq!(saved.new_count, 200);
        println!(
            "[BENCH] batch={seq} elapsed_ms={ms} aux={}",
            saved.auxiliary_entity_counts
        );
    }
    let total_ms = t_total.elapsed().as_millis();
    let avg_ms = per_batch_ms.iter().sum::<u128>() / per_batch_ms.len() as u128;
    let papers_per_hr = (1000.0 / (total_ms as f64 / 1000.0)) * 3600.0;
    println!(
        "[BENCH SUMMARY] 5x200=1000 papers total_ms={total_ms} avg_batch_ms={avg_ms} throughput={papers_per_hr:.0} papers/hr"
    );
}
