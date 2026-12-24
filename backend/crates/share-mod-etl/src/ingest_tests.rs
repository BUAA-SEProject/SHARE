use super::matching::{similar, title_key};
use super::*;
use crate::envelope::{archive, parse_line};
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) async fn setup() -> (PgPool, TaskId) {
    let pool = crate::source::store::db::pool().await;
    let id = crate::source::store::db::task(&pool, "file", "real").await;
    for table in [
        "achievements",
        "patent_publication_versions",
        "project_annual_fundings",
        "scholars",
        "scholar_source_mappings",
        "organization_relations",
        "scholar_org_memberships",
        "scholar_name_keys",
        "governance_dirty_buckets",
        "contributions",
        "achievement_organizations",
        "organizations",
        "organization_source_mappings",
        "topics",
        "classification_mappings",
        "achievement_classifications",
        "field_decisions",
        "review_cases",
        "audit_logs",
    ] {
        sqlx::query(&format!(
            "CREATE TEMP TABLE {table} (LIKE public.{table} INCLUDING ALL)"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    (pool, id)
}

pub(crate) fn article(key: &str, title: &str, fields: Value) -> PreparedSource {
    let mut attrs = json!({"type":"article"});
    attrs
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    let row = json!({"kind":"paper","title":title,"source":"file","source_record_id":key,
        "source_fields":attrs,"source_url":"https://example.org/study"});
    crate::source::tests::prepare(&parse_line(row.to_string().as_bytes()).unwrap())
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn strong_ids_replay_independently_of_titles_and_audit_is_redacted() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let row = || {
        article(
            "one",
            "Case Study",
            json!({"doi":"10.1234/A","venue":"刊".repeat(500)}),
        )
    };
    let saved = ingest(&mut tx, task, row(), "raw/a").await.unwrap();
    assert_eq!(saved.disposition, Disposition::New);
    let (id, v) = saved.achievement.unwrap();
    assert_eq!(v, 1);
    let duplicate = ingest(&mut tx, task, row(), "raw/b").await.unwrap();
    assert_eq!(duplicate.disposition, Disposition::Duplicate);
    assert!(duplicate.reviews.is_empty() && duplicate.achievement.is_none());
    let more = ingest(
        &mut tx,
        task,
        article(
            "two",
            "CASE—study",
            json!({"doi":"10.1234/a","publication_year":2020}),
        ),
        "raw/c",
    )
    .await
    .unwrap();
    assert_eq!(more.achievement, Some((id, 2)));
    let other = ingest(
        &mut tx,
        task,
        article("three", "Case Study", json!({"doi":"10.1234/B"})),
        "raw/d",
    )
    .await
    .unwrap();
    assert_ne!(other.achievement.unwrap().0, id);
    let result:(i64,i64,i64,bool)=sqlx::query_as("SELECT (SELECT count(*) FROM achievements),
        (SELECT count(*) FROM source_records WHERE achievement_id IS NOT NULL),
        (SELECT count(*) FROM contributions), venue IS NULL AND length(type_details->>'venue')=500 AND statistical_year=2020
        FROM achievements WHERE public_id=$1").bind(id.into_inner()).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(result, (2, 3, 0, true));
    let audits: Vec<Value> =
        sqlx::query_scalar("SELECT details FROM audit_logs WHERE target_public_id=$1 ORDER BY id")
            .bind(id.into_inner())
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(audits.len(), 2);
    assert_eq!(audits[0]["actor"], "source_worker");
    assert_eq!(audits[0]["source_record_id"], saved.source_id.to_string());
    assert_eq!(audits[0]["source_version"], 1);
    assert!(
        audits[0]["fields"]
            .as_array()
            .unwrap()
            .contains(&json!("title"))
    );
    assert!(
        !audits[0].to_string().contains("Case Study") && !audits[0].to_string().contains("10.1234")
    );
    tx.rollback().await.unwrap();
    let empty: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM achievements),
        (SELECT count(*) FROM source_records),(SELECT count(*) FROM audit_logs)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(empty, (0, 0, 0));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn manual_title_is_frozen_but_independent_date_can_be_filled() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let (id, _) = ingest(
        &mut tx,
        task,
        article("r", "Old", json!({"doi":"10.5555/test"})),
        "raw/1",
    )
    .await
    .unwrap()
    .achievement
    .unwrap();
    sqlx::query("UPDATE achievements SET title='Manual',normalized_title='manual',version=2")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO field_decisions(target_type,target_public_id,field_name,value_kind,decided_by_account_id,evidence,reason)
        VALUES ('achievement',$1,'title','manual',1,'[]','fixture')").bind(id.into_inner()).execute(&mut *tx).await.unwrap();
    let updated = ingest(
        &mut tx,
        task,
        article(
            "r",
            "Replacement",
            json!({"doi":"10.5555/test","publication_date":"2021-03-09"}),
        ),
        "raw/2",
    )
    .await
    .unwrap();
    assert_eq!(updated.achievement, Some((id, 3)));
    assert!(
        updated
            .reviews
            .iter()
            .any(|r| r.candidates[0]["conflicting_fields"] == json!(["title"]))
    );
    let result:(String,i16,String,String)=sqlx::query_as("SELECT title,statistical_year,date_precision,type_details->>'published_on' FROM achievements")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(
        result,
        ("Manual".into(), 2021, "day".into(), "2021-03-09".into())
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn conflicts_and_hidden_history_cannot_be_bypassed_by_a_fresh_identifier() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    ingest(
        &mut tx,
        task,
        article("s", "Original", json!({"doi":"10.1234/test"})),
        "raw/one",
    )
    .await
    .unwrap();
    for (k, title, doi) in [
        ("x", "Different", "10.1234/test"),
        ("s", "Original", "10.1234/other"),
    ] {
        let outcome = ingest(
            &mut tx,
            task,
            article(k, title, json!({"doi":doi})),
            "raw/two",
        )
        .await
        .unwrap();
        assert_eq!(outcome.disposition, Disposition::Quarantined);
        assert!(!outcome.reviews.is_empty() && outcome.achievement.is_none());
    }
    for status in ["hidden", "rejected", "merged", "split", "pending_review"] {
        sqlx::query("UPDATE achievements SET publication_status=$1,merged_into_id=CASE WHEN $1='merged' THEN 900 END,
          split_into_ids=CASE WHEN $1='split' THEN ARRAY[gen_random_uuid(),gen_random_uuid()] END")
           .bind(status).execute(&mut *tx).await.unwrap();
        let blocked = ingest(
            &mut tx,
            task,
            article(
                "s",
                "Original",
                json!({"doi":"10.1234/test","venue":status}),
            ),
            "raw/three",
        )
        .await
        .unwrap();
        assert!(blocked.achievement.is_none() && !blocked.reviews.is_empty());
        let result:(i64,i64,i64)=sqlx::query_as("SELECT count(*),max(version),(SELECT count(*) FROM source_records WHERE achievement_id IS NOT NULL) FROM achievements")
            .fetch_one(&mut *tx).await.unwrap();
        assert_eq!(result, (1, 1, 1));
    }
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn archived_four_kinds_are_linked_and_replayed_without_empty_achievements() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let mut seen = std::collections::HashSet::new();
    let mut reasons = std::collections::BTreeMap::new();
    for (i, item) in archive().unwrap().enumerate() {
        let row = item.unwrap();
        let out = ingest(
            &mut tx,
            task,
            crate::source::tests::prepare(&row),
            &format!("raw/{i}"),
        )
        .await
        .unwrap();
        if let Some((id, _)) = out.achievement {
            seen.insert(id);
        }
        if let Some(reason) = out.reason {
            *reasons.entry(reason).or_insert(0) += 1;
        }
        let dup = ingest(
            &mut tx,
            task,
            crate::source::tests::prepare(&row),
            &format!("raw/{i}"),
        )
        .await
        .unwrap();
        assert_eq!(dup.disposition, Disposition::Duplicate);
    }
    let counts:Vec<(String,i64)>=sqlx::query_as("SELECT type,count(*) FROM achievements WHERE publication_status='published' GROUP BY type ORDER BY type")
        .fetch_all(&mut *tx).await.unwrap();
    assert_eq!(
        counts
            .iter()
            .map(|(kind, _)| kind.as_str())
            .collect::<Vec<_>>(),
        ["award", "paper", "patent", "project"]
    );
    let stats:(i64,i64,i64,i64)=sqlx::query_as("SELECT count(*),count(*) FILTER(WHERE quality_status='pending_link'),count(*) FILTER(WHERE quality_status='out_of_scope'),count(achievement_id) FROM source_records").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(stats, (487, 64, 10, 411));
    assert_eq!(seen.len(), 410);
    assert_eq!(
        counts.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        [277, 34, 56, 29]
    );
    assert_eq!(
        reasons,
        std::collections::BTreeMap::from([
            ("missing_application_number", 64),
            ("orphan_supplement", 2),
            ("out_of_scope", 10),
            ("paper_date", 1),
            ("project_date", 10),
            ("unverified_grant", 3)
        ])
    );
    let invalid:i64=sqlx::query_scalar("SELECT count(*) FROM source_records WHERE quality_status IN ('pending_link','out_of_scope') AND achievement_id IS NOT NULL")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(invalid, 0);
}

#[test]
fn sp02_title_blocks_and_character_bigrams() {
    assert_eq!(title_key("　Ａ、Straße—Ｘ　"), "a strasse x");
    assert!(similar("文", "文"));
    assert!(!similar("文", "本"));
    assert!(similar("abcdefghijk", "abcdefghij"));
    assert!(!similar("abcdefghijk", "abcdefghi"));
    assert!(similar("aaaa", "aa"));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn selected_fields_only_follow_their_own_source_version() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let paper = |k: &str, data: Value| {
        let mut v = json!({"doi":"10.1234/a"});
        v.as_object_mut()
            .unwrap()
            .extend(data.as_object().unwrap().clone());
        article(k, "TEST", v)
    };
    let first = ingest(
        &mut tx,
        task,
        paper("r", json!({"publication_date":"2023-03-06"})),
        "raw/1",
    )
    .await
    .unwrap();
    let id = first.achievement.unwrap().0;
    for (k, fields, v) in [
        ("r", json!({"publication_year":2023,"keywords":["old"]}), 2),
        ("other", json!({"venue":"Old"}), 3),
        ("other", json!({"venue":"New"}), 4),
        ("r", json!({"keywords":["new"]}), 5),
    ] {
        let out = ingest(&mut tx, task, paper(k, fields), "raw/n")
            .await
            .unwrap();
        assert_eq!(out.achievement, Some((id, v)));
    }
    for payload in [
        json!({"venue":"Conflict"}),
        json!({"type":"preprint"}),
        json!({"publication_year":2020}),
    ] {
        let out = ingest(&mut tx, task, paper("third", payload), "raw/x")
            .await
            .unwrap();
        assert_eq!(out.disposition, Disposition::Quarantined);
        assert!(
            out.reviews
                .iter()
                .any(|r| r.case_type == "identifier_conflict")
        );
    }
    let blocked = ingest(
        &mut tx,
        task,
        paper("r", json!({"venue":"Conflict"})),
        "raw/x",
    )
    .await
    .unwrap();
    assert_eq!(blocked.disposition, Disposition::Quarantined);
    let result: (i64, String, String, Vec<String>) = sqlx::query_as(
        "SELECT version,venue,type_details->>'published_on',keywords FROM achievements",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        result,
        (5, "New".into(), "2023-03-06".into(), vec!["new".into()])
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn same_title_without_doi_needs_a_confirmed_author_for_high_priority() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let paper = |k: &str| {
        article(
            k,
            "Weak Title",
            json!({"publication_year":2023,"authors":[{"name":"Example","id":"a1"}]}),
        )
    };
    let first = ingest(&mut tx, task, paper("r"), "raw/first")
        .await
        .unwrap();
    let another = ingest(&mut tx, task, paper("second"), "raw/second")
        .await
        .unwrap();
    assert_ne!(first.achievement, another.achievement);
    assert!(
        !another
            .reviews
            .iter()
            .any(|r| r.case_type == "possible_duplicate" && r.severity == "S1")
    );
    let (target, _) = first.achievement.unwrap();
    let flag: bool = sqlx::query_scalar(
        "SELECT (details->>'duplicate_risk')::boolean FROM audit_logs WHERE target_public_id=$1",
    )
    .bind(target.into_inner())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(flag);
    sqlx::raw_sql("INSERT INTO scholars(name,normalized_name,publication_status) VALUES('Example','example','published');
        INSERT INTO scholar_source_mappings(source_id,external_author_key,scholar_id)
         SELECT d.id,'a1',s.id FROM data_sources d CROSS JOIN scholars s WHERE d.source_code='file';")
        .execute(&mut *tx).await.unwrap();
    sqlx::query(
        "UPDATE contributions SET status='confirmed',scholar_id=(SELECT id FROM scholars)
        WHERE achievement_id=(SELECT id FROM achievements WHERE public_id=$1)",
    )
    .bind(target.into_inner())
    .execute(&mut *tx)
    .await
    .unwrap();
    let out = ingest(&mut tx, task, paper("third"), "raw/third")
        .await
        .unwrap();
    assert!(
        out.reviews
            .iter()
            .any(|r| r.case_type == "possible_duplicate"
                && r.severity == "S1"
                && r.candidates[0]["target_id"] == json!(target.into_inner()))
    );
    let status: String =
        sqlx::query_scalar("SELECT publication_status FROM achievements WHERE public_id=$1")
            .bind(out.achievement.unwrap().0.into_inner())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(status, "pending_review");
    assert!(!out.published);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn lower_precision_cannot_separate_a_day_from_its_year() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let day = article("date", "Study", json!({"publication_date":"2022-05-03"}));
    let id = ingest(&mut tx, task, day, "raw/day")
        .await
        .unwrap()
        .achievement
        .unwrap()
        .0;
    let year = article("date", "Study", json!({"publication_year":2023}));
    let less = ingest(&mut tx, task, year, "raw/year").await.unwrap();
    assert_eq!(less.disposition, Disposition::Quarantined);
    let next = article("date", "Study", json!({"publication_date":"2023-04-01"}));
    let updated = ingest(&mut tx, task, next, "raw/revised").await.unwrap();
    assert_eq!(updated.achievement, Some((id, 2)));
    let result: (i16, String, String) = sqlx::query_as(
        "SELECT statistical_year,date_precision,type_details->>'published_on' FROM achievements",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(result, (2023, "day".into(), "2023-04-01".into()));
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn combining_partial_project_updates_cannot_reverse_the_interval() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let project = |fields: Value| {
        let row = json!({"kind":"project","title":"Study","source":"file","source_record_id":"project",
           "source_fields":fields,"source_url":"https://example.org/project"});
        crate::source::tests::prepare(&parse_line(row.to_string().as_bytes()).unwrap())
    };
    let until = project(json!({"funder":"F","approval_number":"1","end_on":"2021-01-05"}));
    let first = ingest(&mut tx, task, until, "raw/end").await.unwrap();
    assert!(first.published);
    let start = project(json!({"funder":"F","approval_number":"1","start_on":"2023-02-05"}));
    let out = ingest(&mut tx, task, start, "raw/start").await.unwrap();
    assert_eq!(out.disposition, Disposition::Quarantined);
    let intact:bool=sqlx::query_scalar("SELECT version=1 AND statistical_year IS NULL
        AND type_details->>'start_on' IS NULL AND type_details->>'end_on'='2021-01-05' FROM achievements")
        .fetch_one(&mut *tx).await.unwrap();
    assert!(intact);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn a_manual_detail_is_preserved_and_an_overlong_affiliation_is_not_guessed() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let one = article("r", "Study", json!({"venue":"Selected"}));
    let id = ingest(&mut tx, task, one, "raw/1")
        .await
        .unwrap()
        .achievement
        .unwrap()
        .0;
    sqlx::query("INSERT INTO field_decisions(target_type,target_public_id,field_name,value_kind,decided_by_account_id,evidence,reason)
        VALUES ('achievement',$1,'type_details.venue','manual',1,'[]','fixture')").bind(id.into_inner()).execute(&mut *tx).await.unwrap();
    let row = article(
        "r",
        "Study",
        json!({"venue":"Other","keywords":["new"],"authors":[{"name":"Example","institutions":["所".repeat(300)]}]}),
    );
    let private = String::from_utf8(row.private_bytes()).unwrap();
    assert!(private.contains(&"所".repeat(300)));
    let out = ingest(&mut tx, task, row, "raw/2").await.unwrap();
    assert!(
        out.reviews
            .iter()
            .any(|r| r.candidates[0]["conflicting_fields"] == json!(["type_details.venue"]))
    );
    assert!(out.reviews.iter().any(|r| {
        r.quarantine_reason
            .as_deref()
            .is_some_and(|s| s.contains("organization"))
    }));
    let check:(String,String,Vec<String>,i64,bool)=sqlx::query_as("SELECT venue,type_details->>'venue',keywords,
        (SELECT count(*) FROM achievement_organizations),
        (SELECT raw_affiliation IS NULL AND affiliation_org_id IS NULL FROM contributions) FROM achievements")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(
        check,
        (
            "Selected".into(),
            "Selected".into(),
            vec!["new".into()],
            0,
            true
        )
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn absent_project_status_preserves_known_value_and_decimal_amount_round_trips() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let project = |key: &str, status: Value, program: &str| {
        let row = json!({"kind":"project","title":"Study","source":"file","source_record_id":key,
           "source_fields":{"funder":"F","approval_number":"007","program":program,"status":status,
              "amount":"9999999999999999.99","currency":"CNY"},"source_url":"https://example.org/project"});
        crate::source::tests::prepare(&parse_line(row.to_string().as_bytes()).unwrap())
    };
    let original = ingest(&mut tx, task, project("p", json!("ongoing"), "A"), "raw/1")
        .await
        .unwrap();
    let change = ingest(&mut tx, task, project("p", Value::Null, "B"), "raw/2")
        .await
        .unwrap();
    assert_eq!(
        change.achievement,
        Some((original.achievement.unwrap().0, 2))
    );
    let check:(String,String,String)=sqlx::query_as("SELECT type_details->>'status',type_details->>'amount',type_details->>'program' FROM achievements")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(
        check,
        ("ongoing".into(), "9999999999999999.99".into(), "B".into())
    );
}

#[tokio::test]
#[ignore = "需要本地 PostgreSQL Schema v2"]
async fn refetch_after_two_merges_matches_one_live_doi() {
    let (pool, task) = setup().await;
    let mut tx = pool.begin().await.unwrap();
    let paper = |extra: bool| {
        let mut fields = json!({"doi":"10.1234/merged"});
        if extra {
            fields["publication_year"] = json!(2024);
        }
        article("original", "论文", fields)
    };
    ingest(&mut tx, task, paper(false), "raw/first")
        .await
        .unwrap();
    sqlx::raw_sql(
        "UPDATE achievements SET publication_status='merged',merged_into_id=2 WHERE id=1;
         INSERT INTO achievements(type,title,normalized_title,primary_identifier,doi,publication_status,merged_into_id)
         SELECT type,title,normalized_title,primary_identifier,doi,'merged',3 FROM achievements WHERE id=1;
         INSERT INTO achievements(type,title,normalized_title,primary_identifier,doi,type_details,publication_status)
         SELECT type,title,normalized_title,primary_identifier,doi,type_details,'published' FROM achievements WHERE id=1;"
    ).execute(&mut *tx).await.unwrap();
    let survivor: Uuid = sqlx::query_scalar("SELECT public_id FROM achievements WHERE id=3")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let result = ingest(&mut tx, task, paper(true), "raw/second")
        .await
        .unwrap();
    assert_eq!(result.achievement.unwrap().0.into_inner(), survivor);
}
