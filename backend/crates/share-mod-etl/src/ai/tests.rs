use super::*;
use serde_json::json;

#[test]
fn matches_full_initial_and_compound_surnames() {
    for name in ["Dayi Zhang", "Zhang Dayi", "Da Yi Zhang", "Zhang Da-Yi"] {
        assert_eq!(
            match_cross_lingual_name("张大义", name),
            Some(("exact_full", 0.9))
        );
    }
    for name in ["D. Zhang", "D.Y. Zhang", "Zhang D", "Zhang D Y"] {
        assert_eq!(
            match_cross_lingual_name("张大义", name),
            Some(("initial_match", 0.68))
        );
    }
    for (han, latin) in [
        ("单明", "Ming Shan"),
        ("曾林", "Zeng Lin"),
        ("欧阳华", "Hua Ouyang"),
        ("解明", "Xie Ming"),
    ] {
        assert_eq!(
            match_cross_lingual_name(han, latin),
            Some(("exact_full", 0.9))
        );
    }
    for name in ["D. Wang", "D. X. Zhang", "Zhang", "Daniel Zhang", "张大义"] {
        assert_eq!(match_cross_lingual_name("张大义", name), None);
    }
}

#[test]
fn builds_completion_url_and_decodes_fenced_json() {
    for base in [
        "https://api.deepseek.com",
        "https://api.deepseek.com/v1/",
        "https://api.deepseek.com/v1/chat/completions/",
    ] {
        assert_eq!(
            completion_url(base).unwrap().as_str(),
            "https://api.deepseek.com/v1/chat/completions"
        );
    }
    assert!(completion_url("http://localhost:11434").is_some());
    assert!(completion_url("http://127.0.0.1:11434/v1").is_some());
    assert!(completion_url("http://localhost.example.org").is_none());
    assert!(completion_url("ftp://example.org").is_none());
    assert_eq!(
        parse_content(" ```json\n{\"records\":[]}\n``` "),
        Some(json!({"records":[]}))
    );
    assert_eq!(
        parse_content("结论如下：{\"decision\":\"none\",\"confidence\":92} 完毕"),
        Some(json!({"decision":"none","confidence":92}))
    );
    assert!(parse_content("无结果").is_none());
}

#[test]
fn award_lines_round_trip_through_import_cleaner() {
    let input: awards::ExtractAwardsRequest = serde_json::from_value(json!({
        "raw_text":"序号 题名 完成人 完成单位\n1. 信号处理 | 发明奖 | 二等奖 | 张三、赵四 | 甲大学\n2 成像技术 李四 乙研究院\n3. 个人 | 青年科学家奖 | 一等奖 | 王五 | 乙大学",
        "award_system":"北京市科学技术奖","award_year":2025,"announcement_url":"https://example.org/awards"
    })).unwrap();
    let result = input.preview(None, 2025);
    assert_eq!(result["ready_count"], 0);
    assert_eq!(result["total"], 2);
    assert_eq!(result["records"][0]["status"], "needs_review");
    assert_eq!(result["records"][0]["can_publish"], false);
    assert_eq!(result["records"][0]["recipients"], json!(["张三", "赵四"]));
    assert_eq!(result["jsonl"], "");
    for (i, item) in result["records"].as_array().unwrap().iter().enumerate() {
        let line = item["jsonl_line"].as_str().unwrap();
        let row = crate::envelope::parse_line(line.as_bytes()).unwrap();
        let award = crate::award::clean_award(&row, 2025).unwrap();
        assert_eq!(award.release_status, "unknown");
        assert!(!award.can_publish());
        assert_eq!(award.local_sequence.unwrap(), (i + 1).to_string());
    }
}

#[test]
fn rejects_misaligned_surname_and_matches_normalized_names() {
    assert_eq!(match_cross_lingual_name("王安", "Wan Gan"), None);
    assert_eq!(
        name_match("D. Zhang", "d zhang"),
        Some(("exact_name", 0.85))
    );
    assert_eq!(name_match("张大义", "张 大义"), Some(("exact_name", 0.85)));
}

#[test]
fn only_ready_awards_are_exported() {
    let input: awards::ExtractAwardsRequest = serde_json::from_value(json!({
        "raw_text":"公报","announcement_url":"https://example.org/awards"
    }))
    .unwrap();
    let answer = serde_json::from_value(json!({"records":[
        {"title":"甲项目","official_entry_id":"A01","local_sequence":"7","issuer":"甲机构","release_status":"official","award_year":2025},
        {"title":"乙项目","release_status":"publicized","local_sequence":"8"},
        {"title":"丙项目","release_status":"official"},
        {"title":""}
    ]}))
    .unwrap();
    let result = input.preview(Some(answer), 2025);
    let rows = &result["records"];
    assert_eq!(result["total"], 4);
    assert_eq!(result["jsonl"], rows[0]["jsonl_line"]);
    let record = crate::envelope::parse_line(result["jsonl"].as_str().unwrap().as_bytes()).unwrap();
    assert_eq!(record.source_record_id, "2025:科学技术奖:A01");
    assert!(!record.source_fields.contains_key("local_sequence"));
    assert_eq!(rows[1]["status"], "needs_review");
    assert_eq!(rows[2]["status"], "needs_review");
    assert_eq!(rows[3]["status"], "invalid");
    for i in 1..=3 {
        assert!(!rows[i]["issues"].as_array().unwrap().is_empty());
        assert_eq!(rows[i]["can_publish"], false);
    }
}

#[test]
fn handles_delimiters_and_number_columns() {
    let input:awards::ExtractAwardsRequest=serde_json::from_value(json!({
        "raw_text":"1 | 甲项目 | 类别 | 一等 | 张三 | 甲大学\n2\t乙项目\t李四\t乙大学\n3；丙项目；王五；丙大学",
        "announcement_url":"https://example.org/awards"
    })).unwrap();
    let result = input.preview(None, 2025);
    assert_eq!(result["total"], 3);
    assert_eq!(result["ready_count"], 0);
    assert!(result["records"][0]["award_year"].is_null());
    assert_eq!(result["records"][0]["status"], "needs_review");
    assert_eq!(
        result["records"][0]["issues"],
        json!(["尚未确认正式授奖。", "缺少有效的授奖年份。"])
    );
}

#[test]
fn rejects_unknown_request_fields() {
    assert!(
        serde_json::from_value::<awards::ExtractAwardsRequest>(json!({
            "raw_text":"正文","announcement_url":"https://example.org/awards","extra":true
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<profiles::DisambiguateRequest>(json!({
            "primary_scholar_id":uuid::Uuid::nil(),"extra":true
        }))
        .is_err()
    );
}

#[test]
fn marks_unconfigured_and_failed_models_separately() {
    for (model, used) in [(None, false), (Some("model"), false), (Some("model"), true)] {
        let result = with_metadata(json!({}), model.map(String::from), used);
        assert_eq!(result["ai_configured"], model.is_some());
        assert_eq!(result["used_llm"], used);
        assert_eq!(result["model"], json!(model));
        assert_eq!(result["notice"].is_null(), used);
        if !used {
            assert!(result["notice"].as_str().unwrap().contains("本地规则"));
        }
    }
}

#[tokio::test]
#[ignore = "需要已应用 0006 的本地 PostgreSQL"]
async fn org_fallback_clusters_exclusions_and_atomic_link() {
    use super::{batch_write, candidates::*, dismiss::DismissCandidateRequest};
    use uuid::Uuid;
    let (state, _) = crate::batch::fixtures::setup().await;
    let pool = &state.pool;
    sqlx::raw_sql("
        CREATE TEMP TABLE claim_applications (LIKE public.claim_applications INCLUDING ALL);
        CREATE TEMP TABLE ownership_disputes (LIKE public.ownership_disputes INCLUDING ALL);
        CREATE TEMP TABLE ai_governance_runs (LIKE public.ai_governance_runs INCLUDING ALL);
        CREATE TEMP TABLE ai_governance_items (LIKE public.ai_governance_items INCLUDING ALL);
        CREATE TEMP TABLE disambiguation_exclusions (LIKE public.disambiguation_exclusions INCLUDING ALL);
        ALTER TABLE disambiguation_exclusions ALTER COLUMN id DROP DEFAULT;
        ALTER TABLE disambiguation_exclusions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY;
        INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学'),('乙大学','乙大学');
        INSERT INTO scholars(name,normalized_name,publication_status) VALUES ('Lei Guo','lei guo','published');
        INSERT INTO achievements(type,title,normalized_title,publication_status)
        SELECT CASE WHEN n=1 THEN 'paper' ELSE 'patent' END,'成果'||n,'成果'||n,'published' FROM generate_series(1,178) n;
        INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status)
        VALUES(1,1,'Lei Guo','author',1,'confirmed');
        INSERT INTO contributions(achievement_id,raw_name,role_code)
        SELECT id,'郭雷','inventor' FROM achievements WHERE id>1;
        INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code)
        SELECT id,1,'甲大学',role FROM achievements CROSS JOIN unnest(ARRAY['applicant','rightsholder']) role WHERE id>1;
        INSERT INTO review_cases(case_type,severity,target_type,target_public_id)
        SELECT 'identity_unknown','S2','contribution',public_id FROM contributions WHERE status='unresolved';")
        .execute(pool).await.unwrap();
    let query = || serde_json::from_value(json!({"kind":"contribution_link"})).unwrap();
    let result = list(pool, query()).await.unwrap();
    assert_eq!(result["total"], 1);
    let item = &result["items"][0];
    assert_eq!(item["contribution_count"], 177);
    assert_eq!(item["sample_works"].as_array().unwrap().len(), 50);
    let id: Uuid = serde_json::from_value(item["candidates"][0]["id"].clone()).unwrap();
    let mut tx = pool.begin().await.unwrap();
    let catalog = Catalog::load(&mut tx, None).await.unwrap();
    let groups = catalog.groups(&mut tx, None).await.unwrap();
    let group = &groups[0];
    let plan = worker::Plan::score(
        &[(
            id,
            json!({"used_llm":true,"verdict":"likely_same","confidence":99}),
        )],
        false,
        0.9,
    );
    let outcome = batch_write::execute(&mut tx, 1, group, &plan, true)
        .await
        .unwrap();
    assert_eq!(outcome["linked"], 177);
    let changed:bool=sqlx::query_scalar("SELECT
        (SELECT count(*) FROM contributions WHERE status='confirmed' AND affiliation_org_id=1 AND scholar_id=1)=178
        AND (SELECT aliases=ARRAY['郭雷'] AND version=2 FROM scholars WHERE id=1)
        AND (SELECT count(*) FROM review_cases WHERE decision='link' AND reviewer_account_id IS NULL AND resolved_by_kind='system_ai' AND ai_run_id=1)=177
        AND (SELECT count(*) FROM outbox_events)=178
        AND (SELECT count(*) FROM outbox_consumer_deliveries)=356
        AND (SELECT count(*) FROM outbox_events WHERE object_kind='achievement' AND payload->>'change_kind'='contribution_link' AND payload->>'achievement_type'='patent')=177")
        .fetch_one(&mut *tx).await.unwrap();
    assert!(changed);
    tx.rollback().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let exclusion: DismissCandidateRequest =
        serde_json::from_value(json!({"pair_kind":"contribution_link",
        "organization_id":group.organization_id,"primary_scholar_id":id,"raw_name":" 郭雷 "}))
        .unwrap();
    assert!(exclusion.record(&mut tx, 1, "test").await.unwrap());
    assert!(!exclusion.record(&mut tx, 1, "test").await.unwrap());
    tx.commit().await.unwrap();
    assert_eq!(list(pool, query()).await.unwrap()["items"], json!([]));
    let mut tx = pool.begin().await.unwrap();
    assert!(
        batch_write::execute(&mut tx, 1, group, &plan, true)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    let input = || runs::Create {
        tasks: Some(vec!["contribution_link".into()]),
        ..Default::default()
    };
    let run = runs::create(pool, input(), None).await.unwrap();
    assert!(runs::create(pool, input(), None).await.is_err());
    worker::run_ai_governance_worker_tick(&state).await.unwrap();
    let run_id = serde_json::from_value(run["id"].clone()).unwrap();
    let page = runs::page(pool, Some(run_id), Default::default())
        .await
        .unwrap();
    assert_eq!(page["items"][0]["status"], "skipped");
    let next = runs::create(pool, input(), None).await.unwrap();
    let next_id = serde_json::from_value(next["id"].clone()).unwrap();
    sqlx::query("INSERT INTO ai_governance_items(run_id,item_kind,item_key,status,lease_owner,error_message)
        SELECT r.id,'review_case',x,x,'旧租约','历史错误' FROM ai_governance_runs r
        CROSS JOIN unnest(ARRAY['failed','manual_review','pending','processing']) x WHERE r.public_id=$1")
        .bind(next_id).execute(pool).await.unwrap();
    let cancelled = runs::change(pool, next_id, false).await.unwrap();
    assert_eq!(cancelled["status"], "cancelled");
    let retried = runs::change(pool, next_id, true).await.unwrap();
    assert_eq!(retried["status"], "queued");
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT i.status FROM ai_governance_items i JOIN ai_governance_runs r ON i.run_id=r.id
        WHERE r.public_id=$1 ORDER BY i.id",
    )
    .bind(next_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(
        statuses,
        ["pending", "manual_review", "cancelled", "cancelled"]
    );

    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM scholars")
            .fetch_one(pool)
            .await
            .unwrap(),
        1
    );
}

#[test]
fn grouped_requests_and_reversed_names() {
    let ids = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()];
    assert!(
        serde_json::from_value::<profiles::DisambiguateRequest>(json!({
            "candidate_scholar_ids":ids,"contribution_ids":[uuid::Uuid::new_v4()]
        }))
        .is_ok()
    );
    assert!(
        serde_json::from_value::<dismiss::DismissCandidateRequest>(json!({
            "kind":"contribution_link","candidate_scholar_ids":ids,
            "organization_id":uuid::Uuid::new_v4(),"raw_name":"郭雷"
        }))
        .is_ok()
    );
    assert!(name_match("Xue Feng", "Feng Xue").is_some());
}
