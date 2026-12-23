use super::*;
use crate::{
    award::clean_award, envelope::parse_line, paper::clean_paper, patent::clean_patent,
    project::clean_project,
};
use serde_json::{Value, json};
use sqlx::PgPool;

#[test]
fn openalex_field_passes_classification_attributes() {
    let topic = json!({"id":"https://openalex.org/T11636","code":"T11636","display_name":"主题",
        "field":{"id":"https://openalex.org/fields/17","display_name":"计算机科学"}});
    let page = json!({"meta":{"next_cursor":null},"results":[{
        "id":"https://openalex.org/W1","title":"论文","type":"article",
        "authorships":[],"topics":[topic,topic]}]});
    let parsed = crate::openalex::parse_page(&serde_json::to_vec(&page).unwrap(), "*").unwrap();
    let paper = clean_paper(&parsed.records[0], 2026).unwrap();
    assert_eq!(paper.topics.len(), 1);
    assert_eq!(
        classification_attributes(&paper.topics[0]),
        Some(("openalex-field", "v1", "17", "计算机科学"))
    );
}

async fn setup(kind: &str) -> (PgPool, Uuid) {
    let pool = crate::source::store::db::pool().await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE organizations (LIKE public.organizations INCLUDING ALL);
         CREATE TEMP TABLE organization_source_mappings (LIKE public.organization_source_mappings INCLUDING ALL);
         CREATE TEMP TABLE achievement_organizations (LIKE public.achievement_organizations INCLUDING ALL);
         CREATE TEMP TABLE classification_mappings (LIKE public.classification_mappings INCLUDING ALL);
         CREATE TEMP TABLE topics (LIKE public.topics INCLUDING ALL);
         CREATE TEMP TABLE achievement_classifications (LIKE public.achievement_classifications INCLUDING ALL);
         CREATE TEMP TABLE review_cases (LIKE public.review_cases INCLUDING ALL);
         UPDATE data_sources SET id=7 WHERE source_code='file';
         CREATE TEMP TABLE achievements (LIKE public.achievements INCLUDING ALL);
         INSERT INTO collection_tasks(source_id,data_scope,mapping_version,created_by,started_at)
            VALUES(7,'real','edition-2',1,'2026-01-01 00:00:00Z');
         INSERT INTO organizations(canonical_name,normalized_name) VALUES ('Lab','lab'),('Other','other');
         INSERT INTO organization_source_mappings(source_id,external_org_key,organization_id,confirmed)
            VALUES(7,'I1',1,true),(7,'I2',2,false),(8,'I2',2,true);
         INSERT INTO topics(system,system_version,code,name)
            VALUES('topic','topic-v1','X','Example'),('topic','topic-v1','Y','Replacement');
         INSERT INTO classification_mappings(source_system,source_version,source_code,target_topic_id,
            target_system_version,status,approved_at,retired_at)
            VALUES('catalog','2024','x',1,'topic-v1','retired','2025-01-01','2026-02-01'),
            ('catalog','2024','x',2,'topic-v1','approved','2026-02-01',NULL),
            ('catalog','2024','y',1,'topic-v1','approved','2025-01-01',NULL),
            ('catalog','2024','draft',2,'topic-v1','draft',NULL,NULL);")
        .execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO achievements(type,title,normalized_title,publication_status)
        VALUES ($1,'Test','Test','published')",
    )
    .bind(kind)
    .execute(&pool)
    .await
    .unwrap();
    let source=sqlx::query_scalar("INSERT INTO source_records(source_id,source_record_key,payload_hash,
        raw_object_key,use_basis,data_scope,rule_version,quality_status,task_id,achievement_id,fetched_at)
        VALUES (7,'r',repeat('a',64),'private','fixture','real','sp01-v1','normalized',1,1,now()) RETURNING public_id")
        .fetch_one(&pool).await.unwrap();
    (pool, source)
}

fn row(kind: &str, fields: Value) -> (SourceRecord, Cleaned) {
    let value = json!({"kind":kind,"source":"file","source_record_id":"r",
        "source_url":"https://example.org/evidence","title":"Test","source_fields":fields});
    let raw = parse_line(&serde_json::to_vec(&value).unwrap()).unwrap();
    let cleaned = match kind {
        "paper" => Cleaned::Paper(clean_paper(&raw, 2026).unwrap()),
        "project" => Cleaned::Project(clean_project(&raw, 2026).unwrap()),
        "award" => Cleaned::Award(clean_award(&raw, 2026).unwrap()),
        "patent" => Cleaned::Patent(clean_patent(&raw, 2026).unwrap()),
        _ => unreachable!(),
    };
    (raw, cleaned)
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn only_active_confirmed_source_mappings_link_and_replay_is_idempotent() {
    let (pool, source) = setup("paper").await;
    let (raw, cleaned) = row(
        "paper",
        json!({"type":"article","publication_date":"2024-02-01",
        "authors":[{"name":"A","institutions":[{"id":"I1","name":"Lab"},{"id":"I2","name":"Other"}]},
                   {"name":"B","institutions":[{"id":"I1","name":"Lab"},"Unlisted"]}]}),
    );
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(confirmed_org(&mut tx, 7, "I1").await.unwrap(), Some(1));
    assert_eq!(confirmed_org(&mut tx, 7, "I2").await.unwrap(), None);
    assert_eq!(confirmed_org(&mut tx, 8, "I2").await.unwrap(), Some(2));
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .organizations,
        3
    );
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .organizations,
        0
    );
    let totals: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*),count(organization_id),count(*) FILTER (WHERE confirmed),
         count(*) FILTER (WHERE evidence->0->>'source_record_id'=$1)
         FROM achievement_organizations WHERE role_code='affiliation' AND occurred_on='2024-02-01'",
    )
    .bind(source.to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(totals, (3, 1, 1, 3));
    sqlx::query("UPDATE organizations SET status='merged',merged_into_id=2 WHERE id=1")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(confirmed_org(&mut tx, 7, "I1").await.unwrap(), None);
    tx.rollback().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM achievement_organizations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn task_snapshot_controls_mapping_and_unversioned_labels_never_guess_topics() {
    let (pool, source) = setup("paper").await;
    let (raw, cleaned) = row(
        "paper",
        json!({"type":"article","topics":[
        {"source_system":"catalog","source_version":"2024","source_code":"x","display_name":"Test"},
        {"source_system":"catalog","source_version":"2024","source_code":"y"},
        {"source_system":"catalog","source_version":"2024","source_code":"draft"},
        {"source_system":"catalog","source_code":"x"},"Example"]}),
    );
    let mut tx = pool.begin().await.unwrap();
    let result = save(&mut tx, source, &cleaned, &raw).await.unwrap();
    assert_eq!(result.classifications, 1);
    assert!(
        result
            .reviews
            .iter()
            .any(|r| r.case_type == "classification_unmapped" && r.source_record_ids == [source])
    );
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .classifications,
        0
    );
    let found: Vec<(i64, i64, String, String)> = sqlx::query_as(
        "SELECT topic_id,mapping_id,mapping_version,source_label FROM achievement_classifications",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(found, [(1, 1, "edition-2".to_owned(), "Test".to_owned())]);
    sqlx::query("UPDATE collection_tasks SET started_at='2026-03-01'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .classifications,
        0
    );
    let retained: Vec<i64> = sqlx::query_scalar("SELECT topic_id FROM achievement_classifications")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(retained, [1]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn governed_relations_and_manually_confirmed_classifications_survive_reingest() {
    let (pool, source) = setup("paper").await;
    sqlx::raw_sql("INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code,confirmed)
             VALUES(1,2,'Lab','affiliation',true);
        INSERT INTO achievement_classifications(achievement_id,topic_id,confirmed_by_human,source_label) VALUES (1,2,true,'x');")
        .execute(&pool).await.unwrap();
    let (raw, cleaned) = row(
        "paper",
        json!({"type":"article","authors":[{"name":"A","institutions":[{"id":"I1","name":"Lab"}]}],
        "topics":[{"source_system":"catalog","source_version":"2024","source_code":"x"}]}),
    );
    let mut tx = pool.begin().await.unwrap();
    let result = save(&mut tx, source, &cleaned, &raw).await.unwrap();
    assert_eq!((result.organizations, result.classifications), (0, 0));
    assert!(!result.reviews.is_empty());
    let oid: Vec<i64> = sqlx::query_scalar("SELECT organization_id FROM achievement_organizations")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(oid, [2]);
    let topics: Vec<(i64, bool)> =
        sqlx::query_as("SELECT topic_id,confirmed_by_human FROM achievement_classifications")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(topics, [(2, true)]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn project_host_long_names_and_partial_dates_are_preserved_without_inference() {
    let (pool, source) = setup("project").await;
    let mut tx = pool.begin().await.unwrap();
    let (long, project) = row(
        "project",
        json!({"funder":"F","approval_number":"07","organization":"长".repeat(241)}),
    );
    let skipped = save(&mut tx, source, &project, &long).await.unwrap();
    assert_eq!(skipped.organizations, 0);
    assert!(
        skipped
            .reviews
            .iter()
            .any(|v| v.quarantine_reason.as_deref() == Some("organization_name_too_long"))
    );
    let (raw, cleaned) = row(
        "project",
        json!({"funder":"F","approval_number":"07","organization":"Host","start_year":2023}),
    );
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .organizations,
        1
    );
    let rows: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT role_code,raw_organization_name,occurred_on IS NULL FROM achievement_organizations",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(rows, [("host".to_owned(), "Host".to_owned(), true)]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn award_uses_only_explicit_completion_column_and_skips_hidden_or_superseded_rows() {
    let (pool, source) = setup("award").await;
    let (raw, cleaned) = row(
        "award",
        json!({"award_system":"S","category":"Project","award_year":2025,"official_entry_id":"7",
        "persons_raw":"A(Lab)","organizations_raw":"Unit","issuer":"Issuer","status":"official"}),
    );
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE achievements SET publication_status='hidden'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .organizations,
        0
    );
    sqlx::query("UPDATE achievements SET publication_status='published'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .organizations,
        1
    );
    let names:Vec<String>=sqlx::query_scalar("SELECT raw_organization_name FROM achievement_organizations WHERE role_code='completing_organization'")
        .fetch_all(&mut *tx).await.unwrap();
    assert_eq!(names, ["Unit"]);
    sqlx::query("INSERT INTO source_records(source_id,source_record_key,content_version,payload_hash,
        raw_object_key,use_basis,data_scope,rule_version,quality_status,task_id,achievement_id,fetched_at)
        VALUES (7,'r',2,repeat('b',64),'private','fixture','real','sp01-v1','normalized',1,1,now())")
        .execute(&mut *tx).await.unwrap();
    assert!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .reviews
            .iter()
            .any(|r| r.quarantine_reason.as_deref() == Some("source_not_current"))
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn patent_applicants_are_separate_from_rightsholders_and_untyped_assignees() {
    let (pool, source) = setup("patent").await;
    let (raw, cleaned) = row(
        "patent",
        json!({"office":"CN","application_number":"202010123456.X","publication_number":"CN112345678B",
        "granted_on":"2024-02-01","grant_evidence_url":"https://example.org/grant",
        "assignees":["Undetermined"],"applicant_organizations":["Applicant"],"rightsholder_organizations":["Owner"]}),
    );
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .organizations,
        2
    );
    let roles: Vec<(String, String)> = sqlx::query_as(
        "SELECT role_code,raw_organization_name FROM achievement_organizations ORDER BY role_code",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        roles,
        [
            ("applicant".into(), "Applicant".into()),
            ("rightsholder".into(), "Owner".into())
        ]
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn mismatched_scope_hidden_sources_and_unverified_grants_do_not_link() {
    let (pool, source) = setup("patent").await;
    let (raw, cleaned) = row(
        "patent",
        json!({"office":"CN","application_number":"202010123456.X","publication_number":"CN112345678A",
        "applicant_organizations":["Applicant"],"rightsholder_organizations":["Unverified"]}),
    );
    let mut tx = pool.begin().await.unwrap();
    for table in ["collection_tasks", "achievements"] {
        sqlx::query(&format!("UPDATE {table} SET data_scope='simulated'"))
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_eq!(
            save(&mut tx, source, &cleaned, &raw)
                .await
                .unwrap()
                .organizations,
            0
        );
        sqlx::query(&format!("UPDATE {table} SET data_scope='real'"))
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE achievements SET publication_status='pending_review'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .organizations,
        1
    );
    let roles: Vec<String> = sqlx::query_scalar("SELECT role_code FROM achievement_organizations")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(roles, ["applicant"]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn removed_governed_relations_stay_absent_while_unrelated_values_can_be_added() {
    let (pool, source) = setup("paper").await;
    let (raw, cleaned) = row(
        "paper",
        json!({"type":"article","authors":[{"name":"A","institutions":["Removed","New"]}],
        "topics":[{"source_system":"catalog","source_version":"2024","source_code":"x"},
                  {"source_system":"catalog","source_version":"2024","source_code":"other"}]}),
    );
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO review_cases(case_type,severity,target_type,target_public_id,status,decision,proposal,reviewer_account_id,resolved_at)
        SELECT 'governance','S2','achievement',a.public_id,'resolved','correct',v,1,now()
        FROM achievements a JOIN topics t ON t.id=1 CROSS JOIN LATERAL unnest(ARRAY[
          jsonb_build_object('kind','organization_relation','action','remove','role','affiliation','organization_name','Removed'),
          jsonb_build_object('kind','classification','action','remove','topic_id',t.public_id)]) AS v;
        INSERT INTO classification_mappings(source_system,source_version,source_code,target_topic_id,
            target_system_version,status,approved_at)
            VALUES('catalog','2024','other',2,'topic-v1','approved','2025-01-01');")
        .execute(&mut *tx).await.unwrap();
    let result = save(&mut tx, source, &cleaned, &raw).await.unwrap();
    assert_eq!((result.organizations, result.classifications), (1, 1));
    assert!(!result.reviews.is_empty());
    let names: Vec<String> =
        sqlx::query_scalar("SELECT raw_organization_name FROM achievement_organizations")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(names, ["New"]);
    let topics: Vec<i64> = sqlx::query_scalar("SELECT topic_id FROM achievement_classifications")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(topics, [2]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn missing_snapshot_conflicting_topic_keys_and_untrusted_org_ids_never_link() {
    let (pool, source) = setup("paper").await;
    let (mut raw, cleaned) = row(
        "paper",
        json!({"type":"article","authors":[{"name":"A","institutions":[{"id":"I1","name":"Lab"}]}],
        "topics":[{"source_system":"catalog","source_version":"2024","source_code":"x","code":"different"}]}),
    );
    raw.source = "different".to_owned();
    let mut tx = pool.begin().await.unwrap();
    let result = save(&mut tx, source, &cleaned, &raw).await.unwrap();
    assert_eq!((result.organizations, result.classifications), (1, 0));
    assert!(
        result
            .reviews
            .iter()
            .any(|r| r.case_type == "classification_unmapped")
    );
    let confirmed: bool = sqlx::query_scalar(
        "SELECT organization_id IS NOT NULL OR confirmed FROM achievement_organizations",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(!confirmed);
    sqlx::query("UPDATE collection_tasks SET started_at=NULL")
        .execute(&mut *tx)
        .await
        .unwrap();
    let (raw, cleaned) = row(
        "paper",
        json!({"type":"article","topics":[{"source_system":"catalog","source_version":"2024","source_code":"x"}]}),
    );
    let result = save(&mut tx, source, &cleaned, &raw).await.unwrap();
    assert_eq!(result.classifications, 0);
    assert!(
        result
            .reviews
            .iter()
            .any(|r| r.case_type == "classification_unmapped")
    );
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn a_removed_organization_id_is_not_restored_by_alias_or_applied_to_a_namesake() {
    let (pool, source) = setup("paper").await;
    let (raw, cleaned) = row(
        "paper",
        json!({"type":"article","authors":[{"name":"A","institutions":[
        {"id":"I1","name":"Alias"},{"id":"I2","name":"Lab"}]}]}),
    );
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(
        "UPDATE organization_source_mappings SET confirmed=true WHERE source_id=7 AND external_org_key='I2';
         INSERT INTO review_cases(case_type,severity,target_type,target_public_id,status,decision,decision_payload,reviewer_account_id,resolved_at)
         SELECT 'governance','S2','achievement',a.public_id,'resolved','correct',jsonb_build_object(
             'governance_proposal',jsonb_build_object('kind','organization_relation','action','remove',
                'role','affiliation','organization_name','Lab','organization_id',o.public_id)),1,now()
         FROM achievements a JOIN organizations o ON o.id=1;")
        .execute(&mut *tx).await.unwrap();
    let result = save(&mut tx, source, &cleaned, &raw).await.unwrap();
    assert_eq!(result.organizations, 1);
    let ids: Vec<i64> = sqlx::query_scalar("SELECT organization_id FROM achievement_organizations")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(ids, [2]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn confirmed_namesakes_stay_distinct_and_each_source_version_contributes_once() {
    let (pool, source) = setup("paper").await;
    let (raw, cleaned) = row(
        "paper",
        json!({"type":"article","authors":[{"name":"A","institutions":[
        {"id":"I1","name":"Lab"},{"id":"I2","name":"Lab"}]}]}),
    );
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE organization_source_mappings SET confirmed=true WHERE source_id=7 AND external_org_key='I2'")
        .execute(&mut *tx).await.unwrap();
    assert_eq!(
        save(&mut tx, source, &cleaned, &raw)
            .await
            .unwrap()
            .organizations,
        2
    );
    let next=sqlx::query_scalar("INSERT INTO source_records(source_id,source_record_key,content_version,payload_hash,
        raw_object_key,use_basis,data_scope,rule_version,quality_status,task_id,achievement_id,fetched_at)
        VALUES (7,'r',2,repeat('b',64),'private','fixture','real','sp01-v1','normalized',1,1,now()) RETURNING public_id")
        .fetch_one(&mut *tx).await.unwrap();
    for _ in 0..2 {
        assert_eq!(
            save(&mut tx, next, &cleaned, &raw)
                .await
                .unwrap()
                .organizations,
            0
        );
    }
    let ids:Vec<(i64,i32,bool)>=sqlx::query_as("SELECT organization_id,jsonb_array_length(evidence),
         evidence->1->>'source_version'='2' FROM achievement_organizations ORDER BY organization_id")
        .fetch_all(&mut *tx).await.unwrap();
    assert_eq!(ids, [(1, 2, true), (2, 2, true)]);
}

#[tokio::test]
#[ignore = "requires local PostgreSQL Schema v2"]
async fn distinct_systems_and_unrelated_manual_topics_can_coexist_at_a_retirement_boundary() {
    let (pool, source) = setup("project").await;
    let (raw, cleaned) = row(
        "project",
        json!({"funder":"F","approval_number":"07","topics":[
        {"source_system":"catalog","source_version":"2024","source_code":"x"}]}),
    );
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(
        "UPDATE collection_tasks SET started_at='2026-02-01';
         INSERT INTO topics(system,system_version,code,name) VALUES('moe-2022','moe-2022-v1','0812','Test');
         INSERT INTO achievement_classifications(achievement_id,topic_id,confirmed_by_human) VALUES (1,1,true);
         INSERT INTO classification_mappings(source_system,source_version,source_code,target_topic_id,
            target_system_version,status,approved_at)
            VALUES('catalog','2024','x',3,'moe-2022-v1','approved','2025-01-01');")
        .execute(&mut *tx).await.unwrap();
    let result = save(&mut tx, source, &cleaned, &raw).await.unwrap();
    assert_eq!(result.classifications, 2);
    assert!(result.reviews.is_empty());
    let found:Vec<(i64,Option<i64>,bool)>=sqlx::query_as(
        "SELECT topic_id,mapping_id,confirmed_by_human FROM achievement_classifications ORDER BY topic_id")
        .fetch_all(&mut *tx).await.unwrap();
    assert_eq!(
        found,
        [(1, None, true), (2, Some(2), false), (3, Some(5), false)]
    );
}
