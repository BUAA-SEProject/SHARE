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
#[ignore = "需要已应用 0007 的本地 PostgreSQL"]
async fn org_fallback_clusters_exclusions_and_atomic_link() {
    use super::{batch_write, candidates::*, dismiss::DismissCandidateRequest};
    use uuid::Uuid;
    let (state, _) = crate::batch::fixtures::setup().await;
    let pool = &state.pool;
    sqlx::raw_sql("
        CREATE TEMP TABLE claim_applications (LIKE public.claim_applications INCLUDING ALL);
        CREATE TEMP TABLE ownership_disputes (LIKE public.ownership_disputes INCLUDING ALL);
        CREATE TEMP TABLE contribution_history (LIKE public.contribution_history INCLUDING ALL);
        CREATE TEMP TABLE governance_decisions (LIKE public.governance_decisions INCLUDING ALL);
        CREATE TEMP TABLE governance_decision_effects (LIKE public.governance_decision_effects INCLUDING ALL);
        CREATE TEMP TABLE ai_governance_runs (LIKE public.ai_governance_runs INCLUDING ALL);
        INSERT INTO ai_governance_runs(mode,status) VALUES ('apply','completed');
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
    sqlx::query("UPDATE scholars SET publication_status='candidate' WHERE id=1")
        .execute(&mut *tx)
        .await
        .unwrap();
    let outcome = batch_write::execute(&mut tx, 1, group, &plan, true)
        .await
        .unwrap();
    assert_eq!(outcome["linked"], 177);
    let changed:bool=sqlx::query_scalar("SELECT
        (SELECT count(*) FROM contributions WHERE status='confirmed' AND affiliation_org_id IS NULL AND scholar_id=1 AND decision_source='ai')=177
        AND (SELECT count(*) FROM governance_decision_effects WHERE target_kind='contribution')=177
        AND (SELECT aliases=ARRAY['郭雷'] AND version=2 AND publication_status='published' FROM scholars WHERE id=1)
        AND (SELECT count(*) FROM review_cases WHERE decision='link' AND reviewer_account_id IS NULL AND resolved_by_kind='system_ai' AND ai_run_id=1)=177
        AND (SELECT count(*) FROM outbox_events)=178
        AND (SELECT count(*) FROM outbox_consumer_deliveries)=356
        AND (SELECT count(*) FROM outbox_events WHERE object_kind='achievement' AND payload->>'change_kind'='contribution_link' AND payload->>'achievement_type'='patent')=177")
        .fetch_one(&mut *tx).await.unwrap();
    assert!(changed);
    let decision = sqlx::query_scalar(
        "SELECT public_id FROM governance_decisions WHERE decision_kind='link_contributions'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    use crate::scholar_tx::undo::{UndoResult, undo_decision_tx};
    sqlx::query("UPDATE achievements SET publication_status='hidden' WHERE id=1")
        .execute(&mut *tx)
        .await
        .unwrap();
    let result = undo_decision_tx(&mut tx, decision, 1, true, "误关联")
        .await
        .unwrap();
    assert!(matches!(
        result,
        UndoResult::Undone {
            restored_contributions: 177,
            ..
        }
    ));
    let restored:bool=sqlx::query_scalar("SELECT
        (SELECT count(*) FROM contributions WHERE status='unresolved' AND scholar_id IS NULL AND decision_source='source')=177
        AND (SELECT cardinality(aliases)=0 AND publication_status='candidate' FROM scholars WHERE id=1)
        AND (SELECT count(*) FROM disambiguation_exclusions WHERE pair_kind='contribution_target')=177
        AND (SELECT count(*) FROM review_cases WHERE status='resolved')=177
        AND (SELECT count(*) FROM outbox_events WHERE priority=1 AND jsonb_array_length(payload->'before_scholar_ids')=1
            AND payload->'after_scholar_ids'='[]' AND jsonb_array_length(payload->'affected_achievement_ids')=177)=178")
        .fetch_one(&mut *tx).await.unwrap();
    assert!(restored);
    assert!(matches!(
        undo_decision_tx(&mut tx, decision, 1, false, "重复")
            .await
            .unwrap(),
        UndoResult::Blocked { .. }
    ));
    tx.rollback().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO scholars(name,normalized_name,publication_status)
        VALUES('Guo Lei','guo lei','published') RETURNING public_id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status)
        SELECT 2,id,name,'inventor',1,'confirmed' FROM scholars WHERE public_id=$1")
        .bind(other).execute(&mut *tx).await.unwrap();
    let mut pair = group.clone();
    pair.pair = true;
    pair.credits.clear();
    let mut second = pair.candidates[0].clone();
    second.id = other;
    pair.candidates.push(second);
    let plan_merge = worker::Plan::score(
        &[(
            id,
            json!({"used_llm":true,"verdict":"likely_same","confidence":98}),
        )],
        true,
        0.9,
    );
    batch_write::execute(&mut tx, 1, &pair, &plan_merge, false)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM governance_decisions")
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        0
    );
    batch_write::execute(&mut tx, 1, &pair, &plan_merge, true)
        .await
        .unwrap();
    let logged:bool=sqlx::query_scalar("SELECT (SELECT count(*)=1 FROM governance_decisions WHERE ai_run_id=1 AND decision_kind='merge_scholar')
        AND (SELECT count(*)=2 FROM governance_decision_effects WHERE target_kind='scholar')
        AND (SELECT count(*)=1 FROM governance_decision_effects WHERE target_kind='contribution' AND action='move')
        AND (SELECT jsonb_array_length(payload->'before_scholar_ids')=2 AND jsonb_array_length(payload->'after_scholar_ids')=1
            AND jsonb_array_length(payload->'affected_achievement_ids')=1 FROM outbox_events WHERE event_type='SCHOLAR_MERGED')")
        .fetch_one(&mut *tx).await.unwrap();
    assert!(logged);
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
    let history = runs::page(pool, None, Default::default()).await.unwrap();
    assert_eq!(history["total"], 1);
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

#[test]
fn common_coauthor_does_not_bridge_labs() {
    let names = [
        ["张伟", "李明"],
        ["张伟", "李明"],
        ["张伟", "王青"],
        ["张伟", "王青"],
        ["张伟", "赵文"],
    ];
    let teams = names
        .iter()
        .map(|a| a.iter().map(|s| s.to_string()).collect())
        .collect::<Vec<_>>();
    let frequency = [
        ("张伟".to_string(), 16),
        ("李明".into(), 2),
        ("王青".into(), 2),
    ]
    .into();
    assert_eq!(
        cases::clusters(&teams, &frequency),
        vec![vec![0, 1], vec![2, 3], vec![4]]
    );
}
#[test]
fn matching_reassigns_without_double_counting() {
    assert_eq!(
        engine::matching(&[vec![0, 1], vec![0], vec![0]], 2).len(),
        2
    );
    assert_eq!(engine::matching(&[vec![0], vec![0]], 1).len(), 1);
}
#[test]
fn vector_batches_and_geometry() {
    assert_eq!(
        embedding::chunks(&[0; 41])
            .map(<[_]>::len)
            .collect::<Vec<_>>(),
        [20, 20, 1]
    );
    assert_eq!(embedding::cosine(&[1., 0.], &[0., 2.]), Some(0.));
    assert_eq!(embedding::cosine(&[1., 0.], &[-1., 0.]), Some(-1.));
    assert_eq!(embedding::cosine(&[0.], &[1.]), None);
}
#[test]
fn truncated_none_only_defers() {
    assert_eq!(engine::none_reason(75, 8), "truncated");
    assert_eq!(engine::none_reason(8, 8), "none");
}
#[test]
fn ai_links_cannot_reinforce_the_graph() {
    assert!(!engine::strong("ai"));
    assert!(
        ["human", "source", "scholar_self"]
            .into_iter()
            .all(engine::strong)
    );
}

async fn governance_pool() -> sqlx::PgPool {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SHARE_DISPOSABLE_TEST_DB").unwrap())
        .await
        .unwrap();
    for table in [
        "organizations",
        "organization_relations",
        "scholars",
        "scholar_source_mappings",
        "achievements",
        "achievement_organizations",
        "contributions",
        "source_records",
        "scholar_name_keys",
        "scholar_org_memberships",
        "governance_dirty_buckets",
        "governance_cases",
        "governance_case_members",
        "ai_governance_runs",
        "governance_decisions",
        "governance_decision_effects",
        "review_cases",
        "ownership_bindings",
        "claim_applications",
        "ownership_disputes",
        "disambiguation_exclusions",
        "outbox_events",
        "outbox_consumer_deliveries",
    ] {
        sqlx::query(&format!(
            "CREATE TEMP TABLE {table} (LIKE public.{table} INCLUDING ALL)"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::raw_sql("ALTER TABLE disambiguation_exclusions ALTER COLUMN id DROP DEFAULT;
        ALTER TABLE disambiguation_exclusions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY;")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

#[tokio::test]
#[ignore = "需要独立的已迁移 PostgreSQL 测试库"]
async fn automatic_separation_records_and_undo_removes_exclusion() {
    use crate::scholar_tx::undo::{UndoResult, undo_decision_tx};
    use uuid::Uuid;

    let pool = governance_pool().await;
    sqlx::raw_sql(
        "INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学');
         INSERT INTO scholars(name,normalized_name,publication_status)
           VALUES ('周远','周远','published'),('周远','周远','published');
         INSERT INTO achievements(type,title,normalized_title,publication_status)
           VALUES ('paper','甲','甲','published'),('paper','乙','乙','published');
         INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status)
           VALUES (1,1,'周远','author',1,'confirmed'),(2,2,'周远','author',1,'confirmed');",
    )
    .execute(&pool)
    .await
    .unwrap();
    indexer::backfill_governance_index(&pool).await.unwrap();
    cases::drain(&pool, 64).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let c = sqlx::query_as("SELECT * FROM governance_cases WHERE case_kind='scholar_pair' LIMIT 1 FOR UPDATE")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let v = engine::Verdict {
        separate: true,
        reason: "双方无合作者重合且研究主题不同。".into(),
        ..Default::default()
    };
    let action = worker::automatic_action(true, &v, 0.95).unwrap();
    let result = decisions::decide(&mut tx, &c, action, "rule", None, &v).await.unwrap();
    assert_eq!(result["state"], "resolved");
    let id: Uuid = serde_json::from_value(result["decision_id"].clone()).unwrap();
    let recorded: bool = sqlx::query_scalar(
        "SELECT count(*)=1 FROM governance_cases g JOIN governance_decisions d ON d.id=g.last_decision_id
         JOIN governance_decision_effects e ON e.decision_id=d.id AND e.target_kind='exclusion'
         JOIN disambiguation_exclusions x ON x.id=e.target_id
         JOIN ai_governance_runs r ON r.id=d.ai_run_id
         WHERE d.public_id=$1 AND d.decision_kind='keep_separate' AND g.state='resolved'
           AND x.pair_kind='scholar_pair' AND x.source_kind='system_ai' AND r.merged_scholars=0",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(recorded);
    assert!(matches!(
        undo_decision_tx(&mut tx, id, 1, false, "撤销排除").await.unwrap(),
        UndoResult::Undone { .. }
    ));
    let removed: bool = sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM disambiguation_exclusions)")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(removed);
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "需要已应用 0007 的独立 PostgreSQL 测试库"]
async fn online_backfill_and_self_claim_round_trip() {
    use crate::ai_http::SUGGESTIONS;
    use uuid::Uuid;
    let pool = governance_pool().await;
    sqlx::raw_sql("
        INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学'),('甲研究所','甲研究所');
        INSERT INTO organization_relations(parent_org_id,child_org_id) VALUES(1,2);
        INSERT INTO scholars(name,normalized_name,publication_status) VALUES('周远','周远','published');
        INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) VALUES(1,7,1);
        INSERT INTO achievements(type,title,normalized_title,publication_status)
          SELECT t,t,t,'published' FROM unnest(ARRAY['paper','paper','patent','project','award']) t;
        INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status)
          VALUES(1,1,'周远','author',1,'confirmed');
        INSERT INTO contributions(achievement_id,raw_name,role_code,affiliation_org_id)
          SELECT id,'周远','author',2 FROM achievements WHERE id>1;")
        .execute(&pool).await.unwrap();
    let summary = indexer::backfill_governance_index(&pool).await.unwrap();
    assert_eq!(summary.contributions, 4);
    assert_eq!(
        indexer::backfill_governance_index(&pool)
            .await
            .unwrap()
            .buckets,
        0
    );
    cases::drain(&pool, 64).await.unwrap();
    let suggested = |actor: i64| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_,(Uuid,Uuid)>(&format!("{SUGGESTIONS} SELECT g.public_id,e.scholar FROM eligible e JOIN governance_cases g ON g.id=e.case_id ORDER BY g.id"))
            .bind(actor).bind(None::<Uuid>).fetch_all(&pool).await.unwrap()
        }
    };
    assert!(suggested(8).await.is_empty());
    let items = suggested(7).await;
    assert_eq!(items.len(), 4);
    for (i, action) in ["reject", "link"].iter().enumerate() {
        let mut tx = pool.begin().await.unwrap();
        let c = decisions::lock(&mut tx, items[i].0).await.unwrap();
        let verdict = engine::Verdict {
            target: Some(items[i].1),
            reason: "本人裁决".into(),
            ..Default::default()
        };
        decisions::decide(&mut tx, &c, action, "scholar_self", Some(7), &verdict)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    cases::drain(&pool, 64).await.unwrap();
    assert_eq!(suggested(7).await, items[2..]);
    let result:bool=sqlx::query_scalar("SELECT
        (SELECT count(*) FROM contributions WHERE decision_source='scholar_self' AND status='confirmed')=1
        AND (SELECT count(*) FROM contributions WHERE status='unresolved')=3
        AND (SELECT count(*) FROM disambiguation_exclusions WHERE pair_kind='contribution_target')=1
        AND (SELECT count(*) FROM governance_decisions WHERE decided_by_kind='scholar_self')=2
        AND (SELECT count(*) FROM governance_decision_effects WHERE target_kind='contribution')=1
        AND (SELECT count(*) FROM outbox_consumer_deliveries)=4").fetch_one(&pool).await.unwrap();
    assert!(result);
}

#[test]
fn index_keys_preserve_latin_and_chinese_forms() {
    let keys = indexer::keys("Yang Liu");
    assert!(keys.contains(&("yangliu".into(), "exact")));
    assert!(keys.contains(&("liuyang".into(), "sorted_latin")));
    assert!(indexer::keys("刘洋").contains(&("yangliu".into(), "pinyin")));
}
