use super::*;
use serde_json::json;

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
    let parsed_null: identity_engine::Answer =
        serde_json::from_str(r#"{"choice":null,"confidence":null,"reason":null}"#).unwrap();
    assert_eq!(parsed_null.choice, 0);
    assert_eq!(parsed_null.confidence, 0.0);
    assert!(parsed_null.reason.is_empty());

    let opts = LlmOptions {
        thinking_disabled: true,
        reasoning_effort: None,
        max_tokens: 256,
    };
    let mut official_body = json!({});
    apply_thinking_options(
        &mut official_body,
        &completion_url("https://api.deepseek.com").unwrap(),
        &opts,
    );
    assert_eq!(official_body["thinking"], json!({"type": "disabled"}));
    assert!(official_body.get("enable_thinking").is_none());
    assert!(official_body.get("reasoning_effort").is_none());

    let mut proxy_body = json!({});
    apply_thinking_options(
        &mut proxy_body,
        &completion_url("https://us.bytebridgeapi.com/v1").unwrap(),
        &opts,
    );
    assert_eq!(proxy_body["thinking"], json!({"type": "disabled"}));
    assert_eq!(proxy_body["enable_thinking"], json!(false));
    assert_eq!(proxy_body["reasoning_effort"], json!("none"));

    let (smart_std, smart_hi) = governance_options_from(None, None);
    assert!(smart_std.thinking_disabled && smart_std.max_tokens == 256);
    assert!(!smart_hi.thinking_disabled && smart_hi.reasoning_effort.as_deref() == Some("low") && smart_hi.max_tokens == 1024);
    let (off_std, off_hi) = governance_options_from(Some("off"), None);
    assert!(off_std.thinking_disabled && off_hi.thinking_disabled);
    let (low_std, low_hi) = governance_options_from(Some("low"), Some(2048));
    assert!(!low_std.thinking_disabled && low_std.max_tokens == 2048 && low_hi.max_tokens == 2048);
    assert_eq!(smart_std.batch_max_tokens(6), 480);
    assert!(low_std.batch_max_tokens(6) >= 2048);

    let mut low_body = json!({});
    apply_thinking_options(
        &mut low_body,
        &completion_url("https://us.bytebridgeapi.com/v1").unwrap(),
        &smart_hi,
    );
    assert!(low_body.get("thinking").is_none());
    assert!(low_body.get("enable_thinking").is_none());
    assert_eq!(low_body["reasoning_effort"], json!("low"));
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
    assert_eq!(name_match("王安", "Wan Gan"), None);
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
    assert!(name_match("Xue Feng", "Feng Xue").is_none());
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
async fn governance_pool() -> sqlx::PgPool {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("SHARE_DISPOSABLE_TEST_DB").unwrap())
        .await
        .unwrap();
    share_storage::ensure_initial_schema(&pool).await.unwrap();
    for table in [
        "topics",
        "achievement_classifications",
        "contribution_history",
        "ai_governance_policy",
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
    sqlx::raw_sql("INSERT INTO ai_governance_policy(id) VALUES (1); ALTER TABLE disambiguation_exclusions ALTER COLUMN id DROP DEFAULT;
        ALTER TABLE disambiguation_exclusions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY;")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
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
    runner::run_fixture(
        &pool,
        &Offline {
            vectors: HashMap::new(),
            confidence: Some(0.),
        },
    )
    .await
    .unwrap();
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
        let c = apply::lock(&mut tx, items[i].0).await.unwrap();
        apply::decide_case_tx(
            &mut tx,
            &c,
            action,
            "scholar_self",
            7,
            Some(items[i].1),
            "本人裁决",
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    runner::run_fixture(
        &pool,
        &Offline {
            vectors: HashMap::new(),
            confidence: Some(0.),
        },
    )
    .await
    .unwrap();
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

use identity_engine::*;
use name_key::*;
use std::collections::HashMap;
use uuid::Uuid;

#[test]
fn canonical_boundaries_and_han_guard() {
    for n in ["王超", "Chao Wang", "Wang Chao", "Wang, Chao", "Chao WANG"] {
        assert_eq!(parse_name(n).canonical_key, "full:wang|chao");
    }
    for (n, key) in [
        ("Yang Liu", "full:liu|yang"),
        ("Liu, Yang", "full:liu|yang"),
        ("刘洋", "full:liu|yang"),
        ("Liu Yang", "full:yang|liu"),
        ("Yang, Liu", "full:yang|liu"),
        ("杨柳", "full:yang|liu"),
        ("单志广", "full:shan|zhiguang"),
        ("解晓东", "full:xie|xiaodong"),
        ("欧阳华", "full:ouyang|hua"),
        ("尉迟明", "full:yuchi|ming"),
        ("H. Huang", "initial:huang|h"),
        ("Huang, H.", "initial:huang|h"),
        ("C. Wang", "initial:wang|c"),
    ] {
        assert_eq!(parse_name(n).canonical_key, key, "{n}")
    }
    let mixed = parse_name("Xiao-Feng 晓锋 Wang 王");
    assert_eq!(mixed.canonical_key, "full:wang|xiaofeng");
    assert_eq!(mixed.han_name.as_deref(), Some("王晓锋"));
    assert_ne!(
        parse_name("Xiao-Feng 晓锋 Li 王").canonical_key,
        mixed.canonical_key
    );
    for n in ["Chen Wang", "Chun Wang", "王超"] {
        assert_eq!(parse_name(n).kind, NameKeyKind::Canonical)
    }
    assert!(!names_orcid_compatible("Chen Wang", "王超"));
    assert_ne!(
        parse_name("Yang Liu").canonical_key,
        parse_name("Liu Yang").canonical_key
    );
    assert!(names_orcid_compatible("Yang Liu", "Liu Yang"));
    assert!(!names_orcid_compatible("刘洋", "杨柳"));
    assert!(names_orcid_compatible("H. R. Huang", "Hao-Ran Huang"));
    assert!(names_orcid_compatible("W -T Ye", "Wentao Ye"));
    assert!(names_orcid_compatible("Zhi Lu", "Zhi Lü"));
    for (a, b) in [
        ("Jinhu Lu", "Jinhu Lv"),
        ("Zhi Lu", "Zhi Lyu"),
        ("吕志", "Zhi Lu"),
        ("Xiaolu Wang", "Xiaolv Wang"),
        ("Nu Wang", "Nv Wang"),
        ("Wei Nu", "Wei Nv"),
    ] {
        assert!(names_orcid_compatible(a, b), "{:?} / {:?}", parse_name(a), parse_name(b));
        assert!(names_orcid_compatible(b, a));
    }
    assert!(!names_orcid_compatible("卢志", "吕志"));
    assert!(!names_orcid_compatible("Jinhu Lu", "Zhi Lv"));
    assert_eq!(parse_name("Zhi Lu").canonical_key, parse_name("Zhi Lyu").canonical_key);
    assert_eq!(parse_name("Jinhu Lu").canonical_key, parse_name("吕金虎").canonical_key);
    assert!(names_orcid_compatible("H. Huang", "黄浩"));
    assert!(names_orcid_compatible("H. Huang", "Hao Huang"));
    assert!(!names_orcid_compatible("Alice Smith", "Bob Jones"));
    assert!(names_orcid_review_worthy("Zhenpo Wang", "Zhengpo Wang"));
    assert!(names_orcid_review_worthy("Luis C. 子山 Ho 何", "Luis C. Ho"));
    assert!(names_orcid_review_worthy("黄浩", "黄昊"));
    for (a, b) in [
        ("Hongwei Liu", "Penghui Wang"),
        ("Li Zhang", "Bowen Deng"),
        ("Yongming Li", "Xiaomeng Li"),
        ("Jing Guo", "Jia Guo"),
    ] {
        assert!(!names_orcid_review_worthy(a, b));
    }
    for (a, b) in [
        ("张伟", "章伟"),
        ("王超", "王潮"),
        ("Xiao-Feng 晓锋 Wang 王", "王晓峰"),
    ] {
        assert!(names_hard_conflict(a, b));
        assert!(!names_orcid_compatible(a, b))
    }
}
fn scholar(id: i64, name: &str) -> Scholar {
    Scholar {
        id,
        public_id: Uuid::from_u128(id as u128),
        name: name.into(),
        keys: [parse_name(name).canonical_key].into(),
        status: "candidate".into(),
        orgs: [1].into(),
        works: [id].into(),
        ..Default::default()
    }
}

#[test]
fn orcid_scope_visibility_conflicts_and_survivor() {
    let mut a = scholar(1, "黄浩");
    a.orcid = Some("0000-0002-1825-009X".into());
    let mut b = scholar(2, "H. Huang");
    b.observed
        .insert("https://orcid.org/0000-0002-1825-009x".into());
    b.orgs = [2].into();
    b.bound = true;
    let pair = |b: &Scholar| plan_global_orcid_merges(&[a.clone(), b.clone()]);
    assert_eq!(pair(&b)[0].survivor, 2);
    assert_eq!(pair(&b)[0].review, None);
    for status in ["hidden", "merged", "rejected"] {
        b.status = status.into();
        assert!(pair(&b).is_empty())
    }
    b.status = "published".into();
    b.name = "黄昊".into();
    assert_eq!(pair(&b)[0].review, Some(Review::Identity));
    b.name = "Penghui Wang".into();
    assert!(pair(&b).is_empty());
    b.name = "Hao Huang".into();
    b.works.insert(1);
    assert_eq!(pair(&b)[0].review, Some(Review::Mapping));
    b.excluded.insert(1);
    assert!(pair(&b).is_empty());
    b.excluded.clear();
    b.scope = "simulated".into();
    assert!(pair(&b).is_empty());
    b.scope.clear();
    b.observed.insert("0000-0001-1234-5678".into());
    assert!(pair(&b).is_empty());
}

#[test]
fn local_mean_sampling_and_work_text() {
    let v = HashMap::from([
        (1, vec![1., 0.]),
        (2, vec![1., 0.]),
        (3, vec![0., 1.]),
        (4, vec![0., 1.]),
        (5, vec![-1., 0.]),
    ]);
    let (overall, local) = similarities(&[1], &[2, 3, 4, 5], &v);
    assert_eq!(overall, 0.);
    assert_eq!(local, 1. / 3.);
    assert_eq!(similarities(&[1], &[2, 3], &v).1, 0.5);
    let works: HashMap<_, _> = (1..=400)
        .map(|id| {
            (
                id,
                Work {
                    id,
                    year: Some(if id == 1 { 2000 } else { 2020 }),
                    ..Default::default()
                },
            )
        })
        .collect();
    let ids = sample(&works.keys().copied().collect(), &works, 200);
    assert_eq!(ids.len(), 200);
    assert!(ids.contains(&1));
    let mut w = Work {
        title: "题名".into(),
        venue: Some("期刊".into()),
        keywords: vec!["词".into()],
        topics: vec!["主题".into()],
        details: json!({"patent_kind":"发明","category":"类别","award_system":"奖项","grade":"等级","program":"计划","funder":"基金","issuer":"机构","author":"人名","approval_number":"编号"}),
        ..Default::default()
    };
    for (kind, expected) in [
        ("paper", "题名 词 主题 期刊"),
        ("patent", "题名 发明"),
        ("project", "题名 主题 计划 基金"),
        ("award", "题名 类别 奖项 等级"),
    ] {
        w.kind = kind.into();
        assert_eq!(w.text(), expected)
    }
}

struct Offline {
    vectors: Vectors,
    confidence: Option<f32>,
}
#[async_trait::async_trait]
impl Models for Offline {
    type Error = share_core::AppError;
    async fn embed(&self, _: &HashMap<i64, String>) -> Result<Vectors, Self::Error> {
        Ok(self.vectors.clone())
    }
    async fn judge(&self, _: &str, _: Value, opts: &LlmOptions) -> Result<Answer, Self::Error> {
        assert!(opts.thinking_disabled);
        assert_eq!(opts.max_tokens, 256);
        Ok(Answer {
            choice: 1,
            confidence: self.confidence.expect("规则命中时不应调用模型"),
            ..Default::default()
        })
    }
}
fn settings() -> Settings {
    Settings {
        options: runner::GOVERNANCE_OPTIONS,
        high_stakes_options: None,
        merge_min: 0.9,
        link_min: 0.82,
    }
}
fn block() -> Block {
    let works = (1..=30)
        .map(|id| {
            (
                id,
                Work {
                    id,
                    kind: if id < 10 { "paper" } else { "patent" }.into(),
                    ..Default::default()
                },
            )
        })
        .collect();
    Block {
        org: Some(1),
        key: parse_name("王超").canonical_key,
        works,
        people: vec![scholar(1, "Chao Wang"), scholar(2, "王超")],
        credits: vec![],
    }
}
#[tokio::test]
async fn constrained_merges_and_high_output() {
    let mut b = block();
    let mut m = Offline {
        vectors: (1..=35).map(|id| (id, vec![1., 0.])).collect(),
        confidence: Some(0.99),
    };
    // 1+1 无确认合作者不自动合并。
    assert!(b.solve(&m, &settings()).await.unwrap().pairs.is_empty());
    // 1+1 有 1 位确认合作者且语义 >=0.55 时可经 LLM 确认自动合并。
    b.people[0].team.confirmed.insert(100);
    b.people[1].team.confirmed.insert(100);
    let p_1v1 = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(p_1v1.pairs.len(), 1);
    assert_eq!(p_1v1.pairs[0].review, None);
    b.people[0].team.confirmed.clear();
    b.people[1].team.confirmed.clear();
    // 20 篇高产学者 + 1 篇小分身且模型高置信（0.99）允许直接自动合并，不再过度拦截。
    b.people[0].works.extend(3..=21);
    let p_stub = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(p_stub.pairs.len(), 1);
    assert_eq!(p_stub.pairs[0].review, None);
    // 双方均为 >=10 篇独立高产学者且 0 共同合作者才触发 HighOutput 人工复核。
    b.people[1].works.extend(22..=30);
    let p = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(p.pairs[0].review, Some(Review::HighOutput));
    b.people[0].works = [1, 4].into();
    b.people[1].works = [2].into();
    b.people.push(scholar(3, "王潮"));
    for s in &mut b.people {
        s.team.confirmed = [100, 101].into()
    }
    let p = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(p.pairs.len(), 1);
    assert_eq!(p.pairs[0].survivor, 1);
    b.people.pop();
    m.confidence = None;
    assert_eq!(b.solve(&m, &settings()).await.unwrap().pairs.len(), 1);
    b.people[1].team.confirmed.clear();
    m.vectors.insert(2, vec![0., 1.]);
    assert!(b.solve(&m, &settings()).await.unwrap().pairs.is_empty());
}
fn patent() -> Block {
    let mut b = block();
    b.people[1].orgs = [2].into();
    b.credits.push(Credit {
        id: 10,
        work: 10,
        name: "王超".into(),
        orgs: [1, 2].into(),
        ..Default::default()
    });
    b
}

#[derive(Default)]
struct Probe {
    vectors: Vectors,
    choice: usize,
    confidence: Option<f32>,
    pause: Option<&'static str>,
    batches: std::sync::Mutex<Vec<usize>>,
    requests: std::sync::Mutex<Vec<Value>>,
}
#[async_trait::async_trait]
impl Models for Probe {
    type Error = share_core::AppError;
    async fn embed(&self, texts: &HashMap<i64, String>) -> Result<Vectors, Self::Error> {
        self.batches.lock().unwrap().push(texts.len());
        Ok(self.vectors.clone())
    }
    async fn judge(&self, _: &str, data: Value, opts: &LlmOptions) -> Result<Answer, Self::Error> {
        assert!(opts.thinking_disabled);
        assert_eq!(opts.max_tokens, 256);
        self.requests.lock().unwrap().push(data);
        if let Some(code) = self.pause {
            return Err(share_core::AppError::Unprocessable {
                code,
                message: "暂缓".into(),
            });
        }
        Ok(Answer {
            choice: self.choice,
            confidence: self.confidence.unwrap_or(0.95),
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn embeddings_require_a_comparison_and_sample_at_most_eighty_works() {
    let m = Probe::default();
    let mut b = block();
    b.solve(&m, &settings()).await.unwrap();
    b.people[0].works.insert(3);
    b.people[1].excluded.insert(1);
    b.solve(&m, &settings()).await.unwrap();
    b.people[1].excluded.clear();
    b.solve(&m, &settings()).await.unwrap();
    let mut b = patent();
    b.people.truncate(1);
    b.credits[0].mapped.insert(1);
    let p = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(p.links[0].target, Some(b.people[0].public_id));
    b.credits[0].mapped.clear();
    b.credits[0].excluded.insert(1);
    b.solve(&m, &settings()).await.unwrap();
    b.credits[0].excluded.clear();
    for id in 31..=130 {
        b.people[0].works.insert(id);
        b.works.insert(id, Work { id, ..Default::default() });
    }
    b.solve(&m, &settings()).await.unwrap();
    assert_eq!(*m.batches.lock().unwrap(), [3, 81]);
    assert_eq!(m.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn weak_competition_and_low_similarity_skip_judgment() {
    let mut b = patent();
    let mut m = Probe {
        vectors: [(1, vec![1., 0.]), (2, vec![1., 0.]), (10, vec![1., 0.])].into(),
        ..Default::default()
    };
    b.solve(&m, &settings()).await.unwrap();
    b.people.truncate(1);
    m.vectors.insert(10, vec![0., 1.]);
    b.solve(&m, &settings()).await.unwrap();
    assert!(m.requests.lock().unwrap().is_empty());
    m.vectors.clear();
    b.solve(&m, &settings()).await.unwrap();
    assert_eq!(m.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn stable_catalog_uses_ids_and_rejects_choices_outside_scores() {
    let mut b = patent();
    b.people.push(scholar(3, "王超"));
    b.people.reverse();
    b.people[2].aliases = ["C. Wang", "Wang Chao", "Chao Wang", "Wang, C."]
        .map(String::from)
        .to_vec();
    for w in b.works.values_mut() {
        w.title = w.id.to_string();
        w.topics = ["一", "二", "三"].map(String::from).to_vec();
    }
    b.credits.push(Credit {
        id: 11,
        work: 11,
        ..b.credits[0].clone()
    });
    let m = Probe {
        choice: 3,
        vectors: [
            (1, vec![0., 1.]), (2, vec![0.6, 0.8]), (3, vec![1., 0.]),
            (10, vec![1., 0.]), (11, vec![0., 1.]),
        ].into(),
        ..Default::default()
    };
    let plan = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(plan.links[0].target, Some(b.people[0].public_id));
    assert_eq!(plan.links[1].target, None);
    let calls = m.requests.lock().unwrap();
    assert_eq!(calls.len(), 2);
    let prefix = |v: &Value| v.to_string().split_once("\"scores\":").unwrap().0.to_owned();
    assert_eq!(prefix(&calls[0]), prefix(&calls[1]));
    let profile = &calls[0]["candidates_catalog"][0];
    assert_eq!(profile.as_object().unwrap().len(), 7);
    assert_eq!(profile["aliases"], json!(["C. Wang", "Wang Chao", "Chao Wang"]));
    assert_eq!(profile["sample_papers"], json!(["1 一 二"]));
    assert_eq!(calls[0]["subject"]["works"], json!(["10 一 二"]));
    for (call, expected) in calls.iter().zip([[3, 2], [1, 2]]) {
        let scores = call["scores"].as_array().unwrap();
        assert_eq!(scores.len(), 2);
        assert_eq!(scores[0]["idx"], expected[0]);
        assert_eq!(scores[1]["idx"], expected[1]);
    }
}

#[tokio::test]
async fn large_catalog_only_contains_five_finalists() {
    let mut b = patent();
    b.org = None;
    b.people = (1..=21).rev().map(|id| scholar(id, "王超")).collect();
    b.works.get_mut(&10).unwrap().kind = "award".into();
    b.credits[0].team.add_raw("张伟");
    b.people[0].team.add_raw("张伟");
    let m = Probe { choice: 5, ..Default::default() };
    let p = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(p.links[0].target, Some(b.people[0].public_id));
    let calls = m.requests.lock().unwrap();
    assert_eq!(calls[0]["candidates_catalog"].as_array().unwrap().len(), 5);
    assert_eq!(calls[0]["scores"].as_array().unwrap().len(), 5);
    assert_eq!(calls[0]["scores"][0]["idx"], 5);
}

#[tokio::test]
async fn orcid_spelling_review_merges_filters_or_defers() {
    let mut a = scholar(1, "Zhenpo Wang");
    let mut b = scholar(2, "Zhengpo Wang");
    for s in [&mut a, &mut b] {
        s.orcid = Some("0000-0002-1825-009X".into());
        s.team.add_raw("张伟");
        s.team.confirmed.insert(51);
    }
    a.works.extend(3..=9);
    let works = block().works;
    let pair = plan_global_orcid_merges(&[a.clone(), b.clone()]).pop().unwrap();
    assert_eq!(pair.review, Some(Review::Identity));
    for (choice, confidence, pause, expected) in [
        (1, 0.90, None, "merge"),
        (1, 0.89, None, "review"),
        (0, 0.70, None, "distinct"),
        (0, 0.69, None, "review"),
        (0, 0., Some("PEAK_HOURS_PAUSED"), "deferred"),
        (0, 0., Some("BUDGET_EXHAUSTED"), "deferred"),
    ] {
        let m = Probe {
            choice,
            confidence: Some(confidence),
            pause,
            ..Default::default()
        };
        let result = runner::review_identity(&m, pair.clone(), &a, &b, &works, 0.90)
            .await
            .unwrap();
        let tag = match &result {
            runner::IdentityOutcome::Pair(p) if p.review.is_none() => "merge",
            runner::IdentityOutcome::Pair(p) if p.review == Some(Review::Identity) => "review",
            runner::IdentityOutcome::Pair(_) => "other_review",
            runner::IdentityOutcome::Distinct => "distinct",
            runner::IdentityOutcome::Deferred => "deferred",
        };
        assert_eq!(tag, expected);
        if let runner::IdentityOutcome::Pair(p) = result
            && p.review.is_none()
        {
            assert_eq!(p.answer.choice, 1);
            assert_eq!(p.answer.confidence, confidence);
        }
        let calls = m.requests.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["confirmed_coauthors"], 1);
        assert_eq!(calls[0]["coauthor_overlap"], json!(["full:zhang|wei"]));
        assert_eq!(calls[0]["scholars"][0]["sample_papers"].as_array().unwrap().len(), 5);
    }
}

#[tokio::test]
async fn raw_teams_filtering_and_competition() {
    let mut b = patent();
    let m = Offline {
        vectors: HashMap::new(),
        confidence: None,
    };
    for n in ["张伟", "李明"] {
        b.credits[0].team.add_raw(n)
    }
    for n in ["Wei Zhang", "Ming Li"] {
        b.people[1].team.add_raw(n)
    }
    let p = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(p.links[0].target, Some(b.people[1].public_id));
    assert_eq!(p.links[0].scores[0].id, b.people[1].public_id);
    b.people[0].team = b.people[1].team.clone();
    // 强竞争先交给 LLM 审：模型无法区分（choice=0 或置信度 <0.88）归回 awaiting_evidence（保留 llm_sig 缓存，不污染人工队列）；
    // 模型高置信 (>=0.88) 选中任意有效候选（含排序第 2 名）均可直接自动落库。
    let p_tie = b
        .solve(
            &Probe {
                choice: 0,
                ..Default::default()
            },
            &settings(),
        )
        .await
        .unwrap();
    assert_eq!(p_tie.links[0].review, None);
    assert_eq!(p_tie.links[0].target, None);
    assert!(p_tie.links[0].llm_sig.is_some());
    let p_win = b
        .solve(
            &Probe {
                choice: 1,
                confidence: Some(0.92),
                ..Default::default()
            },
            &settings(),
        )
        .await
        .unwrap();
    assert_eq!(p_win.links[0].review, None);
    assert_eq!(p_win.links[0].target, Some(b.people[0].public_id));
    let p_win_second = b
        .solve(
            &Probe {
                choice: 2,
                confidence: Some(0.92),
                ..Default::default()
            },
            &settings(),
        )
        .await
        .unwrap();
    assert_eq!(p_win_second.links[0].review, None);
    assert_eq!(p_win_second.links[0].target, Some(b.people[1].public_id));
    b.credits[0].excluded.insert(1);
    b.people[1].bound = true;
    assert_eq!(
        b.solve(&m, &settings()).await.unwrap().links[0].review,
        Some(Review::Ownership)
    );
    b.people[1].name = "王潮".into();
    assert!(
        b.solve(&m, &settings()).await.unwrap().links[0]
            .scores
            .is_empty()
    );
    // 无外部映射的纯同篇占坑不再产出 0 候选 Mapping 人工单；
    // 指向不同汉字姓名（王潮 vs 王超）的同篇污染映射会被自动剥离；
    // 指向同一兼容学者（王超）且同篇已占坑的上游重复署名行自动标记 duplicate_same_paper 结清；
    // 仅当被阻断（blocked）或多来源映射冲突时仍保留 Mapping 复核。
    b.people[1].works.insert(10);
    assert_eq!(
        b.solve(&m, &settings()).await.unwrap().links[0].review,
        None
    );
    // 同篇占坑且姓名不兼容，即使 OpenAlex 把占坑学者的 ORCID 一并错贴到当前署名行，也应视为污染映射剥离并清除错贴 ORCID。
    b.people[1].orcid = Some("0000-0001-7665-1174".into());
    b.credits[0].orcid = Some("0000-0001-7665-1174".into());
    b.credits[0].mapped.insert(2);
    let polluted_same_paper = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(polluted_same_paper.links[0].review, None);
    assert!(polluted_same_paper.links[0].allow_polluted_mapping_override);
    assert!(!polluted_same_paper.links[0].duplicate_same_paper);
    b.people[1].orcid = None;
    b.credits[0].orcid = None;

    b.people[1].name = "王超".into();
    let dup_same_paper = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(dup_same_paper.links[0].review, None);
    assert!(dup_same_paper.links[0].duplicate_same_paper);

    b.credits[0].blocked = true;
    let with_vecs = Offline {
        vectors: [(1, vec![1., 0.]), (2, vec![1., 0.]), (10, vec![1., 0.])].into(),
        confidence: None,
    };
    let blocked_plan = b.solve(&with_vecs, &settings()).await.unwrap();
    assert_eq!(blocked_plan.links[0].review, Some(Review::Mapping));
    assert!(blocked_plan.links[0].scores[0].has_vector);
    assert!(serde_json::to_value(&blocked_plan.links[0].scores[0]).unwrap()["similarity"].is_f64());

    // 若未返回向量，Score 序列化应输出 null 而非误导性的 0.0。
    let empty_vec_plan = b
        .solve(&Probe::default(), &settings())
        .await
        .unwrap();
    assert!(!empty_vec_plan.links[0].scores[0].has_vector);
    assert!(
        serde_json::to_value(&empty_vec_plan.links[0].scores[0]).unwrap()["similarity"].is_null()
    );
}
#[tokio::test]
async fn weak_competition_waits_and_microclusters_require_all_pairs() {
    let mut b = patent();
    for (confidence, second, link) in [
        (0.87, 0.8_f32, false),
        (0.99, 0.96, false),
        (0.88, 0.92, true),
    ] {
        let m = Offline {
            vectors: HashMap::from([
                (1, vec![1., 0.]),
                (2, vec![second, (1. - second * second).sqrt()]),
                (10, vec![1., 0.]),
            ]),
            confidence: Some(confidence),
        };
        let p = b.solve(&m, &settings()).await.unwrap();
        assert_eq!(p.links[0].review, None);
        assert_eq!(p.links[0].target.is_some(), link);
    }
    b.people.clear();
    b.credits.clear();
    for (i, (work, names)) in [(10, "甲乙"), (11, "甲乙丙丁"), (12, "丙丁"), (12, "丙丁")]
        .into_iter()
        .enumerate()
    {
        let mut c = Credit {
            id: i as i64,
            work,
            ..Default::default()
        };
        for n in names.chars() {
            c.team.add_raw(&n.to_string())
        }
        b.credits.push(c)
    }
    let p = b
        .solve(
            &Offline {
                vectors: HashMap::new(),
                confidence: None,
            },
            &settings(),
        )
        .await
        .unwrap();
    assert_eq!(
        p.links.iter().map(|l| l.credits.len()).collect::<Vec<_>>(),
        [2, 1, 1]
    );
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn merge_exclusions_round_trip() {
    use crate::scholar_tx::undo::{UndoResult, undo_decision_tx};
    let pool = governance_pool().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql("INSERT INTO scholars(name,normalized_name) VALUES ('王超','王超'),('Chao Wang','chao wang'),('王甲','王甲'),('王乙','王乙');
 INSERT INTO achievements(type,title,normalized_title) VALUES ('paper','甲','甲'),('paper','乙','乙'),('patent','丙','丙'),('patent','丁','丁');
 INSERT INTO contributions(achievement_id,raw_name,role_code,status,scholar_id,evidence)
 SELECT id,'王超','author','confirmed',id,'[{\"orcid\":\"0000-0002-1825-009X\"}]'::jsonb FROM achievements WHERE id<3;
 INSERT INTO contributions(achievement_id,raw_name,role_code) VALUES(3,'王超','inventor'),(4,'王超','inventor');
 INSERT INTO disambiguation_exclusions(pair_kind,primary_scholar_id,secondary_scholar_id) VALUES
 ('scholar_pair',1,3),('scholar_pair',3,2),('scholar_pair',4,2);
 INSERT INTO disambiguation_exclusions(pair_kind,primary_scholar_id,contribution_id) VALUES
 ('contribution_target',1,3),('contribution_target',2,3),('contribution_target',2,4);")
 .execute(&mut *tx).await.unwrap();
    let snapshot = "SELECT jsonb_agg(to_jsonb(e) ORDER BY id) FROM disambiguation_exclusions e";
    let before: Value = sqlx::query_scalar(snapshot)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM scholars ORDER BY id")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    let d = apply::Decision {
        case_id: None,
        actor: None,
        source: "rule",
        label: "王超",
        answer: &Answer::default(),
    };
    let decision = apply::apply_merge_tx(&mut tx, &d, ids[0], ids[1])
        .await
        .unwrap();
    let ok:bool=sqlx::query_scalar("SELECT (SELECT count(*)=4 AND bool_and(primary_scholar_id<>2 AND secondary_scholar_id IS DISTINCT FROM 2) FROM disambiguation_exclusions)
 AND (SELECT count(*) FILTER(WHERE action='migrate')=2 AND count(*) FILTER(WHERE action='dedup_delete')=2 FROM governance_decision_effects WHERE target_kind='exclusion')
 AND (SELECT orcid='0000-0002-1825-009X' FROM scholars WHERE id=1)
 AND (SELECT case_id IS NULL AND policy_version='v5' AND summary_payload->>'display_label'='王超' FROM governance_decisions WHERE public_id=$1)")
 .bind(decision).fetch_one(&mut *tx).await.unwrap();
    assert!(ok);
    assert!(matches!(
        undo_decision_tx(&mut tx, decision, 7, false, "恢复署名")
            .await
            .unwrap(),
        UndoResult::Undone { .. }
    ));
    let after: Value = sqlx::query_scalar(snapshot)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(before, after);
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn merged_profile_respects_prior_exclusion_and_mapping() {
    let mut b = block();
    for s in &mut b.people {
        s.team.confirmed = [91, 92].into()
    }
    let m = Offline {
        confidence: None,
        vectors: HashMap::from([(1, vec![1.]), (2, vec![1.])]),
    };
    b.credits.push(Credit {
        id: 10,
        work: 10,
        name: "王超".into(),
        orgs: [1].into(),
        excluded: [2].into(),
        ..Default::default()
    });
    b.credits.push(Credit {
        id: 11,
        work: 11,
        name: "王超".into(),
        orgs: [1].into(),
        mapped: [2].into(),
        ..Default::default()
    });
    let p = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(p.pairs.len(), 1);
    assert!(p.links[0].scores.is_empty());
    assert_eq!(p.links[1].target, Some(b.people[0].public_id));
}
#[tokio::test]
async fn initials_need_trusted_overlap_and_alias_overflow_is_reviewed() {
    let mut b = block();
    b.key = "initial:huang|h".into();
    b.people = vec![scholar(1, "H. Huang"), scholar(2, "黄浩")];
    b.people[0].works.insert(3);
    let m = Offline {
        confidence: None,
        vectors: HashMap::from([(1, vec![1.]), (2, vec![1.])]),
    };
    assert!(b.solve(&m, &settings()).await.unwrap().pairs.is_empty());
    for s in &mut b.people {
        s.team.confirmed = [91, 92].into()
    }
    assert_eq!(
        b.solve(&m, &settings()).await.unwrap().pairs[0].review,
        None
    );
    b.people[0].aliases = (0..20).map(|i| format!("alias {i}")).collect();
    assert_eq!(
        b.solve(&m, &settings()).await.unwrap().pairs[0].review,
        Some(Review::AliasLimit)
    );
}
#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn joint_patent_direct_memberships_and_case_free_link() {
    let pool = governance_pool().await;
    sqlx::raw_sql("INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲校','甲校'),('乙校','乙校'),('丙校','丙校');
 INSERT INTO scholars(name,normalized_name) VALUES ('Chao Wang','chao wang'),('Wang Chao','wang chao');
 INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES ('paper','甲','甲','published'),('patent','乙','乙','published');
 INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,status,evidence) VALUES
 (1,1,'Chao Wang','author','confirmed','[{\"org_ids\":[2,3]}]'),(1,2,'Wang Chao','author','confirmed','[]');
 INSERT INTO contributions(achievement_id,raw_name,role_code) VALUES (1,'Ming Li','author'),(1,'Wei Zhang','author'),
 (2,'王超','inventor'),(2,'李明','inventor'),(2,'张伟','inventor');
 INSERT INTO achievement_organizations(achievement_id,organization_id,role_code,raw_organization_name) VALUES
 (1,1,'affiliation','甲校'),(2,1,'applicant','甲校'),(2,2,'applicant','乙校');
 INSERT INTO review_cases(case_type,severity,target_type,target_public_id)
 SELECT 'identity_unknown','S2','contribution',public_id FROM contributions WHERE raw_name='王超';")
 .execute(&pool).await.unwrap();
    indexer::backfill_governance_index(&pool).await.unwrap();
    let ok:bool=sqlx::query_scalar("SELECT (SELECT count(*)=2 AND bool_and(scholar_id=1 AND organization_id IN (2,3)) FROM scholar_org_memberships)
 AND (SELECT count(*)=1 AND bool_and(organization_id=1 AND priority_tier=0) FROM governance_dirty_buckets WHERE name_key='full:wang|chao')")
 .fetch_one(&pool).await.unwrap();
    assert!(ok);
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM governance_dirty_buckets")
        .execute(&mut *tx)
        .await
        .unwrap();
    indexer::changed_people(&mut tx, &[1]).await.unwrap();
    tx.commit().await.unwrap();
    runner::run_fixture(
        &pool,
        &Offline {
            vectors: HashMap::new(),
            confidence: None,
        },
    )
    .await
    .unwrap();
    let ok:bool=sqlx::query_scalar("SELECT (SELECT scholar_id=1 AND status='confirmed' FROM contributions WHERE raw_name='王超')
 AND (SELECT status='resolved' AND decision='link' FROM review_cases)
 AND (SELECT count(*)=1 AND bool_and(case_id IS NULL AND policy_version='v5') FROM governance_decisions)
 AND NOT EXISTS(SELECT FROM governance_cases)
 AND (SELECT count(*)=2 FROM outbox_events)").fetch_one(&pool).await.unwrap();
    assert!(ok);
}

#[tokio::test]
async fn cost_reduction_rules_cluster_cache_protected_and_catalog_cap() {
    // 1. 联合申请专利 + 高频合作者（>2 次）在余弦 >=0.72 时应聚为一个微簇（只调 1 次 LLM），且 >5 学者桶仅发 top-5 目录。
    let mut b = patent();
    b.org = None;
    b.people = (1..=8).map(|id| scholar(id, "王超")).collect();
    b.credits.clear();
    let mut vectors = HashMap::from([(1, vec![1., 0.])]);
    for id in 2..=8 {
        vectors.insert(id, vec![0.6, 0.8]);
    }
    for (idx, orgs) in [(10, [1, 2].as_slice()), (11, [1, 3].as_slice()), (12, [1].as_slice())] {
        let mut c = Credit {
            id: idx,
            work: idx,
            name: "王超".into(),
            orgs: orgs.iter().copied().collect(),
            ..Default::default()
        };
        c.team.add_raw("李四"); // 出现 3 次，旧 freq<=2 逻辑会打碎成 3 次调用
        b.credits.push(c);
        vectors.insert(idx, vec![0.95, 0.312]);
    }
    let m = Probe {
        choice: 0,
        vectors: vectors.clone(),
        ..Default::default()
    };
    let plan = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(plan.links.len(), 1);
    assert_eq!(plan.links[0].credits.len(), 3);
    assert_eq!(m.requests.lock().unwrap().len(), 1);
    assert_eq!(
        m.requests.lock().unwrap()[0]["candidates_catalog"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let sig = plan.links[0]
        .llm_sig
        .clone()
        .expect("未命中的灰区簇应产出 llm_sig");

    // 2. 证据未变或仅学者 version 递增时仍命中稳态 cached_llm 缓存，0 次新增 LLM 调用；
    //    仅在新增合作者/跨档/相似度跃升后失效并重新调用。
    let mut cache = HashMap::from([("cluster:10".to_owned(), sig)]);
    let m2 = Probe {
        choice: 0,
        vectors: vectors.clone(),
        ..Default::default()
    };
    let plan2 = b
        .solve_with_cache(&m2, &settings(), &cache)
        .await
        .unwrap();
    assert!(m2.requests.lock().unwrap().is_empty());
    assert!(plan2.links[0].llm_sig.is_some());

    b.people[0].version += 1;
    let plan3 = b
        .solve_with_cache(&m2, &settings(), &cache)
        .await
        .unwrap();
    assert!(
        m2.requests.lock().unwrap().is_empty(),
        "仅 version 递增而合作者/相似度档未变时应继续命中稳态缓存"
    );
    let _ = plan3;

    b.people[0].team.add_raw("李四");
    let plan4 = b
        .solve_with_cache(&m2, &settings(), &cache)
        .await
        .unwrap();
    assert_eq!(m2.requests.lock().unwrap().len(), 1);
    cache.clear();
    let _ = plan4;

    // 3. 全部有效候选均为受保护（已绑定）学者时跳过 LLM，留待门户自认领。
    let mut b_prot = patent();
    b_prot.people.truncate(1);
    b_prot.people[0].bound = true;
    let mp = Probe {
        vectors: HashMap::from([(1, vec![1., 0.]), (10, vec![0.9, 0.435])]),
        ..Default::default()
    };
    let pp = b_prot.solve(&mp, &settings()).await.unwrap();
    assert!(mp.requests.lock().unwrap().is_empty());
    assert_eq!(pp.links[0].target, None);
    assert_eq!(pp.links[0].review, None);

    // 4. 专利纯语义 0.40 跳过 LLM，但项目 0.40 保留 LLM 调用（防单 PI 项目误杀）。
    let mut b_sim = patent();
    b_sim.people.truncate(1);
    let v_040 = HashMap::from([(1, vec![1., 0.]), (10, vec![0.40, 0.9165])]);
    let ms = Probe {
        choice: 0,
        vectors: v_040.clone(),
        ..Default::default()
    };
    b_sim.solve(&ms, &settings()).await.unwrap();
    assert!(ms.requests.lock().unwrap().is_empty());
    b_sim.works.get_mut(&10).unwrap().kind = "project".into();
    b_sim.solve(&ms, &settings()).await.unwrap();
    assert_eq!(ms.requests.lock().unwrap().len(), 1);

    // 5. 多篇微簇跨篇并集凑够 2 个原始合作者但单篇均不足 2 个时，不得走 0-LLM 自动直通（仍需 LLM 把关）。
    let mut b_union = patent();
    b_union.people.truncate(1);
    b_union.people[0].team.add_raw("合作甲");
    b_union.people[0].team.add_raw("合作乙");
    b_union.credits.clear();
    let mut c1 = Credit {
        id: 10,
        work: 10,
        name: "王超".into(),
        orgs: [1].into(),
        ..Default::default()
    };
    c1.team.add_raw("共著者");
    c1.team.add_raw("合作甲");
    let mut c2 = Credit {
        id: 11,
        work: 11,
        name: "王超".into(),
        orgs: [1].into(),
        ..Default::default()
    };
    c2.team.add_raw("共著者");
    c2.team.add_raw("合作乙");
    b_union.credits = vec![c1, c2];
    let mu = Probe {
        choice: 0,
        vectors: HashMap::from([(1, vec![1., 0.]), (10, vec![0.9, 0.435]), (11, vec![0.9, 0.435])]),
        ..Default::default()
    };
    let pu = b_union.solve(&mu, &settings()).await.unwrap();
    assert_eq!(pu.links.len(), 1);
    assert_eq!(mu.requests.lock().unwrap().len(), 1);
    assert_eq!(pu.links[0].target, None);
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn cost_reduction_db_gates_no_self_dirty_and_llm_memo() {
    let pool = governance_pool().await;
    sqlx::raw_sql("
        INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学');
        INSERT INTO scholars(name,normalized_name,publication_status) VALUES
          ('独行者','独行者','published'),
          ('王超','王超','published');
        INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES
          ('paper','论文一','论文一','published'),
          ('paper','论文二','论文二','published'),
          ('paper','无机构外校论文','无机构外校论文','published'),
          ('patent','零候选专利','零候选专利','published'),
          ('patent','灰区待判专利','灰区待判专利','published');
        -- 独行者（学者1）与王超（学者2）各有一篇已确认论文
        INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status) VALUES
          (1,1,'独行者','author',1,'confirmed'),
          (2,2,'王超','author',1,'confirmed');
        -- 3条未归属署名：无机构外校论文、本校0候选专利、本校有候选（王超）灰区专利
        INSERT INTO contributions(achievement_id,raw_name,role_code,affiliation_org_id) VALUES
          (3,'路人甲','author',NULL),
          (4,'无候选人','inventor',1),
          (5,'王超','inventor',1);")
        .execute(&pool)
        .await
        .unwrap();

    // 1. 回填与 changed_people 必须拒收独行者空桶、无机构桶与 0 候选桶，只保留有候选的王超桶。
    indexer::backfill_governance_index(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    indexer::changed_people(&mut tx, &[1]).await.unwrap();
    tx.commit().await.unwrap();
    let buckets: Vec<(Option<i64>, String)> =
        sqlx::query_as("SELECT organization_id, name_key FROM governance_dirty_buckets ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(buckets, vec![(Some(1), "full:wang|chao".to_owned())]);

    // 2. 首次跑灰区专利：调用 1 次 LLM（返回 choice=0），写 awaiting_evidence 并存 llm_sig，桶被干净删除。
    let m1 = Probe {
        choice: 0,
        ..Default::default()
    };
    runner::run_fixture(&pool, &m1).await.unwrap();
    assert_eq!(m1.requests.lock().unwrap().len(), 1);
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM governance_dirty_buckets")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0);
    let has_sig: bool = sqlx::query_scalar(
        "SELECT count(*)=1 AND bool_and(candidate_payload ? 'llm_sig') FROM governance_cases WHERE state='awaiting_evidence'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(has_sig);

    // 2b. 桶清空后再次触发增量回填：已建索引的历史学者/未归属署名不得被重新灌回脏桶队列。
    let rebackfill = indexer::backfill_governance_index(&pool).await.unwrap();
    assert_eq!(rebackfill.scholars, 0);
    assert_eq!(rebackfill.contributions, 0);
    assert_eq!(rebackfill.buckets, 0);
    let after_sweep: i64 = sqlx::query_scalar("SELECT count(*) FROM governance_dirty_buckets")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after_sweep, 0, "增量巡检回填不得把已处理的历史桶重新灌回队列");

    // 3. 人工重新入队同一个未变脏桶：命中 candidate_payload->'llm_sig' 缓存，0 次新增 LLM 调用。
    let mut tx = pool.begin().await.unwrap();
    indexer::enqueue_dirty_bucket(&mut tx, Some(1), "full:wang|chao", "recheck")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let m2 = Probe {
        choice: 0,
        ..Default::default()
    };
    runner::run_fixture(&pool, &m2).await.unwrap();
    assert!(m2.requests.lock().unwrap().is_empty());

    // 4a. 仅学者 version 递增而证据档未变时仍命中稳态 llm_sig 缓存（0 次 LLM 调用）。
    sqlx::query("UPDATE scholars SET version=version+1 WHERE id=2")
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    indexer::enqueue_dirty_bucket(&mut tx, Some(1), "full:wang|chao", "version_bump")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let m2b = Probe {
        choice: 1,
        confidence: Some(0.95),
        ..Default::default()
    };
    runner::run_fixture(&pool, &m2b).await.unwrap();
    assert!(
        m2b.requests.lock().unwrap().is_empty(),
        "仅 version 递增而证据档未变时应继续命中稳态缓存"
    );

    // 4b. 学者新增已确认成果跨档（1 -> 2 篇）后缓存失效，LLM 返回命中（choice=1）完成归属，且桶不再自标脏重跑，runs 计数正确累加。
    sqlx::raw_sql(
        "INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES ('paper','论文六','论文六','published');
         INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status) VALUES (6,2,'王超','author',1,'confirmed');",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    indexer::enqueue_dirty_bucket(&mut tx, Some(1), "full:wang|chao", "updated")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let m3 = Probe {
        choice: 1,
        confidence: Some(0.95),
        ..Default::default()
    };
    runner::run_fixture(&pool, &m3).await.unwrap();
    assert_eq!(m3.requests.lock().unwrap().len(), 1);
    let (dirty_after, linked, run_linked): (i64, i64, i32) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM governance_dirty_buckets),
                (SELECT count(*) FROM contributions WHERE id=5 AND status='confirmed' AND scholar_id=2),
                (SELECT coalesce(sum(linked_contributions),0)::int FROM ai_governance_runs WHERE policy_version='v5' AND trigger_source='system')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dirty_after, 0, "自动归属提交后不应自标脏导致整桶立即重跑");
    assert_eq!(linked, 1);
    assert_eq!(run_linked, 1);
}

#[tokio::test]
async fn orcid_overlap_mapping_review_enables_fold_merge() {
    let mut a = scholar(1, "Canqing Yu");
    let mut b = scholar(2, "Canqing Yu");
    a.orcid = Some("0000-0002-0019-0014".into());
    b.observed.insert("0000-0002-0019-0014".into());
    a.works = [1, 3].into();
    b.works = [1, 4].into();
    let works = block().works;
    let pair = plan_global_orcid_merges(&[a.clone(), b.clone()])
        .pop()
        .unwrap();
    assert_eq!(pair.review, Some(Review::Mapping));
    let m = Probe {
        choice: 1,
        confidence: Some(0.95),
        ..Default::default()
    };
    let outcome = runner::review_identity(&m, pair, &a, &b, &works, 0.90)
        .await
        .unwrap();
    let runner::IdentityOutcome::Pair(resolved) = outcome else {
        panic!("预期返回可折叠合并的 Pair");
    };
    assert_eq!(resolved.review, None);
    assert!(resolved.allow_overlap);
    assert_eq!(m.requests.lock().unwrap()[0]["shared_works"], 1);
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn human_merge_handles_overlap_exclusion_and_dual_orcid_with_undo() {
    use crate::scholar_tx::undo::{UndoResult, undo_decision_tx};
    let pool = governance_pool().await;
    sqlx::raw_sql("
        INSERT INTO scholars(name,normalized_name,orcid,publication_status) VALUES
          ('Canqing Yu','canqing yu','0000-0002-0019-0014','published'),
          ('Canqing Yu','canqing yu',NULL,'published'),
          ('Zhili Zhang','zhili zhang','0000-0002-6709-9506','published'),
          ('Zhili Zhang','zhili zhang','0000-0002-5866-5828','published');
        INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES
          ('paper','重叠论文','重叠论文','published'),
          ('paper','独有论文','独有论文','published');
        -- 学者1与学者2在同一篇论文重叠且同为 author，另加一条历史 system_ai 排除记录
        INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,status) VALUES
          (1,1,'Canqing Yu','author','confirmed'),
          (1,2,'Canqing Yu','author','confirmed'),
          (2,2,'Canqing Yu','author','confirmed');
        INSERT INTO disambiguation_exclusions(pair_kind,primary_scholar_id,secondary_scholar_id,reason,source_kind)
          VALUES ('scholar_pair',1,2,'历史模型误判','system_ai');")
        .execute(&pool)
        .await
        .unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM scholars ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();

    // 1. 普通自动合并仍禁止重叠论文（allow_overlap=false）
    let mut tx = pool.begin().await.unwrap();
    let auto_d = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "Canqing Yu / Canqing Yu",
        answer: &Answer::default(),
    };
    assert!(
        apply::apply_merge_tx_with_run(
            &mut tx,
            &auto_d,
            ids[0],
            ids[1],
            None,
            apply::MergeFlags::default(),
        )
        .await
        .is_err()
    );
    tx.rollback().await.unwrap();

    // 2. 管理员人工合并放行同篇重叠与历史排除，折叠重叠署名进 contribution_history，并支持完整撤销！
    let mut tx = pool.begin().await.unwrap();
    let human_d = apply::Decision {
        case_id: None,
        actor: Some(9),
        source: "human",
        label: "Canqing Yu / Canqing Yu",
        answer: &Answer::default(),
    };
    let decision = apply::apply_merge_tx(&mut tx, &human_d, ids[0], ids[1])
        .await
        .unwrap();
    let merged_ok: bool = sqlx::query_scalar(
        "SELECT (SELECT publication_status='merged' AND merged_into_id=1 FROM scholars WHERE id=2)
         AND (SELECT count(*)=2 FROM contributions WHERE scholar_id=1 AND status='confirmed')
         AND (SELECT count(*)=1 FROM contribution_history)
         AND (SELECT count(*)=0 FROM disambiguation_exclusions)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(merged_ok);
    assert!(matches!(
        undo_decision_tx(&mut tx, decision, 9, false, "测试撤销")
            .await
            .unwrap(),
        UndoResult::Undone { .. }
    ));
    let restored_ok: bool = sqlx::query_scalar(
        "SELECT (SELECT publication_status='published' FROM scholars WHERE id=2)
         AND (SELECT count(*)=2 FROM contributions WHERE scholar_id=2 AND status='confirmed')
         AND (SELECT count(*)=1 FROM disambiguation_exclusions)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(restored_ok);
    tx.rollback().await.unwrap();

    // 3. 管理员人工合并双 ORCID 分身成功，保留幸存者 ORCID 且清空被吸收者 ORCID
    let mut tx = pool.begin().await.unwrap();
    let human_dual = apply::Decision {
        case_id: None,
        actor: Some(9),
        source: "human",
        label: "Zhili Zhang / Zhili Zhang",
        answer: &Answer::default(),
    };
    apply::apply_merge_tx(&mut tx, &human_dual, ids[2], ids[3])
        .await
        .unwrap();
    let dual_ok: bool = sqlx::query_scalar(
        "SELECT (SELECT orcid='0000-0002-6709-9506' FROM scholars WHERE id=3)
         AND (SELECT publication_status='merged' AND orcid IS NULL FROM scholars WHERE id=4)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(dual_ok);
    tx.rollback().await.unwrap();

    // 4. 自动多 ORCID 合并仅在 allow_multi_orcid=true 时放行并保留主 ORCID，且支持一键撤销
    let mut tx = pool.begin().await.unwrap();
    assert!(
        apply::apply_merge_tx_with_run(
            &mut tx,
            &auto_d,
            ids[2],
            ids[3],
            None,
            apply::MergeFlags::default(),
        )
        .await
        .is_err()
    );
    let (auto_dual_dec, _) = apply::apply_merge_tx_with_run(
        &mut tx,
        &auto_d,
        ids[2],
        ids[3],
        None,
        apply::MergeFlags {
            allow_overlap: false,
            allow_multi_orcid: true,
            allow_orcid_review: false,
        },
    )
    .await
    .unwrap();
    let auto_dual_ok: bool = sqlx::query_scalar(
        "SELECT (SELECT orcid='0000-0002-6709-9506' FROM scholars WHERE id=3)
         AND (SELECT publication_status='merged' AND orcid IS NULL FROM scholars WHERE id=4)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(auto_dual_ok);
    assert!(matches!(
        undo_decision_tx(&mut tx, auto_dual_dec, 9, false, "撤销多ORCID自动合并")
            .await
            .unwrap(),
        UndoResult::Undone { .. }
    ));
    let restored_orcid: Option<String> =
        sqlx::query_scalar("SELECT orcid FROM scholars WHERE id=4")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(restored_orcid.as_deref(), Some("0000-0002-5866-5828"));
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn multi_orcid_cluster_routes_to_llm_linearly_and_caches() {
    let mut b = block();
    b.people = vec![
        scholar(1, "Weichao Zhang"),
        scholar(2, "Weichao Zhang"),
        scholar(3, "Weichao Zhang"),
    ];
    b.key = parse_name("Weichao Zhang").canonical_key;
    b.people[0].orcid = Some("0000-0002-6682-6601".into());
    b.people[0].works = [1, 4, 5].into();
    b.people[1].orcid = Some("0000-0002-7570-5764".into());
    b.people[1].works = [2, 6].into();
    b.people[2].orcid = Some("0000-0003-4994-1779".into());
    b.people[2].works = [3].into();
    for s in &mut b.people {
        s.team.confirmed = [101, 102, 103, 104, 105].into();
    }
    let vectors: Vectors = (1..=6).map(|id| (id, vec![1., 0.])).collect();

    // 1. LLM 确认同一人：3 个不同 ORCID 仅需 2 次调用（非 C(3,2)=3），全部向主档案 1 合并并标记 allow_multi_orcid。
    let m_merge = Probe {
        choice: 1,
        confidence: Some(0.95),
        vectors: vectors.clone(),
        ..Default::default()
    };
    let p = b.solve(&m_merge, &settings()).await.unwrap();
    assert_eq!(p.pairs.len(), 2);
    assert!(p.pairs.iter().all(|pair| pair.survivor == 1 && pair.review.is_none() && pair.allow_multi_orcid));
    assert_eq!(m_merge.requests.lock().unwrap().len(), 2);

    // 2. LLM 明确判非同一人（choice=0, conf=0.80）：0 条人工审核卡片，且写入 rejected_pairs 缓存，二次运行 0 调用。
    let m_diff = Probe {
        choice: 0,
        confidence: Some(0.80),
        vectors: vectors.clone(),
        ..Default::default()
    };
    let p_diff = b.solve(&m_diff, &settings()).await.unwrap();
    assert!(p_diff.pairs.is_empty());
    assert!(!p_diff.rejected_pairs.is_empty());
    let diff_cache: HashMap<String, String> = p_diff
        .rejected_pairs
        .iter()
        .map(|(a, b, sig)| (format!("pair:{}:{}", a.min(b), a.max(b)), sig.clone()))
        .collect();
    let m_diff_cached = Probe {
        choice: 0,
        confidence: Some(0.80),
        vectors: vectors.clone(),
        ..Default::default()
    };
    let _ = b
        .solve_with_cache(&m_diff_cached, &settings(), &diff_cache)
        .await
        .unwrap();
    assert!(m_diff_cached.requests.lock().unwrap().is_empty());

    // 3. LLM 不确定（choice=0, conf=0.50）：不产生人工单，仅向主档案 1 写入 2 条线性 rejected_pairs（awaiting_evidence）并缓存 llm_sig，二次命中缓存 0 调用。
    let m_unc = Probe {
        choice: 0,
        confidence: Some(0.50),
        vectors: vectors.clone(),
        ..Default::default()
    };
    let p_unc = b.solve(&m_unc, &settings()).await.unwrap();
    assert!(p_unc.pairs.is_empty());
    assert_eq!(p_unc.rejected_pairs.len(), 2);
    let cache: HashMap<String, String> = p_unc
        .rejected_pairs
        .iter()
        .map(|(a, b, sig)| (format!("pair:{}:{}", a.min(b), a.max(b)), sig.clone()))
        .collect();
    let m_cached = Probe {
        choice: 0,
        confidence: Some(0.50),
        vectors: vectors.clone(),
        ..Default::default()
    };
    let p_cached = b.solve_with_cache(&m_cached, &settings(), &cache).await.unwrap();
    assert!(p_cached.pairs.is_empty());
    assert!(m_cached.requests.lock().unwrap().is_empty());

    // 4. 放宽后的多 ORCID 小分身/跨语种门禁：
    //    (a) 共享 2 位确认合作者 + 跨语种中相似度 (0.50 >= 0.45) 可进 LLM 自动合并，且后续署名直接单学者零竞争归属；
    //    (b) 共享 1 位确认合作者 + 相似度 0.60 (>= 0.55) 的 1 篇小分身也可自动合并；
    //    (c) 0 共同合作者（如不同学院同名学者）即便高相似度也绝不触发多 ORCID 合并。
    let mut b_small = block();
    b_small.people[0].orcid = Some("0000-0001-1111-1111".into());
    b_small.people[0].works = [1, 3, 4].into();
    b_small.people[1].orcid = Some("0009-0002-2222-2222".into());
    b_small.people[1].works = [2].into();
    b_small.people[0].team.confirmed = [101, 102].into();
    b_small.people[1].team.confirmed = [101, 102].into();
    b_small.credits.push(Credit {
        id: 20,
        work: 5,
        name: "王超".into(),
        orgs: [1].into(),
        team: Team {
            confirmed: [101, 102].into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let mut cross_lang_vecs: Vectors = [1, 3, 4, 5].into_iter().map(|id| (id, vec![1., 0.])).collect();
    cross_lang_vecs.insert(2, vec![0.5, 0.866]); // cos = 0.50 >= 0.45
    let m_cross = Probe {
        choice: 1,
        confidence: Some(0.95),
        vectors: cross_lang_vecs,
        ..Default::default()
    };
    let p_cross = b_small.solve(&m_cross, &settings()).await.unwrap();
    assert_eq!(p_cross.pairs.len(), 1);
    assert!(p_cross.pairs[0].review.is_none() && p_cross.pairs[0].allow_multi_orcid);
    assert_eq!(p_cross.links.len(), 1);
    assert_eq!(p_cross.links[0].target, Some(b_small.people[0].public_id));
    assert_eq!(p_cross.links[0].review, None);

    // 1 位确认合作者 + 0 原始合作者 + sim=0.60（同门师兄弟高噪区间）：收紧后直接跳过，0 LLM 调用；
    // 提高到 sim=0.75 或补充 3 位原始合作者且 sim=0.65 时放行 LLM 复核并自动合并。
    b_small.people[0].team.confirmed = [101].into();
    b_small.people[1].team.confirmed = [101].into();
    b_small.credits.clear();
    let mut one_co_low_vecs: Vectors = [1, 3, 4].into_iter().map(|id| (id, vec![1., 0.])).collect();
    one_co_low_vecs.insert(2, vec![0.6, 0.8]); // cos = 0.60 < 0.72
    let m_one_low = Probe {
        choice: 1,
        confidence: Some(0.95),
        vectors: one_co_low_vecs,
        ..Default::default()
    };
    let p_one_low = b_small.solve(&m_one_low, &settings()).await.unwrap();
    assert!(p_one_low.pairs.is_empty());
    assert!(m_one_low.requests.lock().unwrap().is_empty());

    let mut one_co_high_vecs: Vectors = [1, 3, 4].into_iter().map(|id| (id, vec![1., 0.])).collect();
    one_co_high_vecs.insert(2, vec![0.75, 0.6614]); // cos = 0.75 >= 0.72
    let m_one = Probe {
        choice: 1,
        confidence: Some(0.95),
        vectors: one_co_high_vecs,
        ..Default::default()
    };
    let p_one = b_small.solve(&m_one, &settings()).await.unwrap();
    assert_eq!(p_one.pairs.len(), 1);
    assert!(p_one.pairs[0].review.is_none() && p_one.pairs[0].allow_multi_orcid);

    // 0 共同合作者（不同学院同名学者）：即便向量完全相同也绝不合并、0 LLM 调用。
    b_small.people[0].team.confirmed.clear();
    b_small.people[1].team.confirmed.clear();
    let m_zero = Probe {
        choice: 1,
        confidence: Some(0.99),
        vectors,
        ..Default::default()
    };
    let p_zero = b_small.solve(&m_zero, &settings()).await.unwrap();
    assert!(p_zero.pairs.is_empty());
    assert!(m_zero.requests.lock().unwrap().is_empty());
}

#[test]
fn pure_han_name_detection_and_compatibility() {
    assert_eq!(pure_han_name("段海滨").as_deref(), Some("段海滨"));
    assert_eq!(pure_han_name(" 谭 火彬 ").as_deref(), Some("谭火彬"));
    assert_eq!(pure_han_name("张"), None);
    assert_eq!(pure_han_name("Haibin Duan"), None);
    assert_eq!(pure_han_name("Y. 云 Zheng 郑"), None);
    assert_eq!(pure_han_name("段海滨(北航)"), None);

    assert!(pure_han_compatible("Haibin Duan", "段海滨"));
    assert!(pure_han_compatible("Duan Haibin", "段海滨"));
    assert!(pure_han_compatible("H. Duan", "段海滨"));
    assert!(pure_han_compatible("Y. 云 Zheng 郑", "郑云"));
    assert!(!pure_han_compatible("Alice Smith", "段海滨"));
    assert!(!pure_han_compatible("黄浩", "黄昊"));
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn chinese_name_promotion_on_link_merge_and_undo() {
    use crate::scholar_tx::undo::{UndoResult, undo_decision_tx};
    let pool = governance_pool().await;
    sqlx::raw_sql("
        INSERT INTO organizations(canonical_name,normalized_name) VALUES ('北航','北航');
        INSERT INTO scholars(name,normalized_name,orcid,publication_status) VALUES
          ('Haibin Duan','haibin duan','0000-0001-1111-1111','published'),
          ('Huobin Tan','huobin tan','0000-0002-2222-2222','published'),
          ('谭火彬','谭火彬',NULL,'published'),
          ('Wei Zhang','wei zhang',NULL,'published');
        INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) VALUES (4,99,1);
        INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES
          ('patent','鸽群优化','鸽群优化','published'),
          ('paper','论文甲','论文甲','published'),
          ('paper','论文乙','论文乙','published'),
          ('patent','绑定学者专利','绑定学者专利','published');
        INSERT INTO contributions(achievement_id,raw_name,role_code,affiliation_org_id) VALUES
          (1,'段海滨','inventor',1),
          (4,'张伟','inventor',1);
        INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status) VALUES
          (2,2,'Huobin Tan','author',1,'confirmed'),
          (3,3,'谭火彬','author',1,'confirmed');")
        .execute(&pool)
        .await
        .unwrap();

    let s_ids: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM scholars ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    let c_rows: Vec<(Uuid, i64)> =
        sqlx::query_as("SELECT public_id, version FROM contributions WHERE status='unresolved' ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();

    // 1. 归属中文专利到英文学者 Haibin Duan -> 自动提升为 段海滨，Haibin Duan 降入 aliases；撤销后完整恢复！
    let mut tx = pool.begin().await.unwrap();
    let d_link = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "段海滨",
        answer: &Answer::default(),
    };
    let link_dec = apply::apply_link_tx(&mut tx, &d_link, s_ids[0], &[c_rows[0]], &[1])
        .await
        .unwrap();
    let (name_after, aliases_after): (String, Vec<String>) =
        sqlx::query_as("SELECT name, aliases FROM scholars WHERE id=1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(name_after, "段海滨");
    assert_eq!(aliases_after, vec!["Haibin Duan".to_owned()]);
    assert!(matches!(
        undo_decision_tx(&mut tx, link_dec, 9, false, "测试撤销中文主名提升")
            .await
            .unwrap(),
        UndoResult::Undone { .. }
    ));
    let (name_restored, aliases_restored): (String, Vec<String>) =
        sqlx::query_as("SELECT name, aliases FROM scholars WHERE id=1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(name_restored, "Haibin Duan");
    assert!(aliases_restored.is_empty());
    tx.rollback().await.unwrap();

    // 2. 合并英文幸存者 Huobin Tan + 中文被吸收者 谭火彬 -> 幸存者提升为 谭火彬，aliases 保留 Huobin Tan；撤销后双双恢复！
    let mut tx = pool.begin().await.unwrap();
    let d_merge = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "Huobin Tan / 谭火彬",
        answer: &Answer::default(),
    };
    let merge_dec = apply::apply_merge_tx(&mut tx, &d_merge, s_ids[1], s_ids[2])
        .await
        .unwrap();
    let (m_name, m_aliases): (String, Vec<String>) =
        sqlx::query_as("SELECT name, aliases FROM scholars WHERE id=2")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(m_name, "谭火彬");
    assert_eq!(m_aliases, vec!["Huobin Tan".to_owned()]);
    assert!(matches!(
        undo_decision_tx(&mut tx, merge_dec, 9, false, "撤销合并")
            .await
            .unwrap(),
        UndoResult::Undone { .. }
    ));
    let m_restored: String = sqlx::query_scalar("SELECT name FROM scholars WHERE id=2")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(m_restored, "Huobin Tan");
    tx.rollback().await.unwrap();

    // 3. 已绑定学者（学者4 Wei Zhang）由人工归属中文专利时，写入中文别名但不覆盖其自定主名。
    let mut tx = pool.begin().await.unwrap();
    let d_bound = apply::Decision {
        case_id: None,
        actor: Some(9),
        source: "human",
        label: "张伟",
        answer: &Answer::default(),
    };
    apply::apply_link_tx(&mut tx, &d_bound, s_ids[3], &[c_rows[1]], &[1])
        .await
        .unwrap();
    let (b_name, b_aliases): (String, Vec<String>) =
        sqlx::query_as("SELECT name, aliases FROM scholars WHERE id=4")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(b_name, "Wei Zhang");
    assert_eq!(b_aliases, vec!["张伟".to_owned()]);
    tx.rollback().await.unwrap();
}

#[derive(Default)]
struct BatchProbe {
    vectors: Vectors,
    omit_ids: std::collections::HashSet<usize>,
    batch_answers: HashMap<usize, Answer>,
    fallback_answer: Answer,
    batch_calls: std::sync::Mutex<Vec<usize>>,
    single_calls: std::sync::Mutex<usize>,
}

#[async_trait::async_trait]
impl Models for BatchProbe {
    type Error = share_core::AppError;
    fn supports_batch(&self) -> bool {
        true
    }
    async fn embed(&self, _: &HashMap<i64, String>) -> Result<Vectors, Self::Error> {
        Ok(self.vectors.clone())
    }
    async fn judge(&self, _: &str, _: Value, _: &LlmOptions) -> Result<Answer, Self::Error> {
        *self.single_calls.lock().unwrap() += 1;
        Ok(self.fallback_answer.clone())
    }
    async fn judge_batch(
        &self,
        _: &str,
        _: Value,
        items: Vec<BatchItem>,
        _: &LlmOptions,
    ) -> Result<HashMap<usize, Answer>, Self::Error> {
        self.batch_calls.lock().unwrap().push(items.len());
        let mut out = HashMap::new();
        for item in items {
            if self.omit_ids.contains(&item.id) {
                continue;
            }
            let ans = self
                .batch_answers
                .get(&item.id)
                .cloned()
                .unwrap_or_default();
            out.insert(item.id, ans);
        }
        Ok(out)
    }
}

#[tokio::test]
async fn batched_llm_shares_catalog_respects_work_overlap_and_falls_back() {
    let mut b = patent();
    b.people.truncate(1);
    b.credits.clear();
    // 4 篇独立专利，共享同一候选目录 -> 合并为 1 次 judge_batch 调用；其中第 3 条漏回自动降级单条补判。
    for id in [10, 11, 12, 13] {
        b.credits.push(Credit {
            id,
            work: id,
            name: "王超".into(),
            orgs: [1].into(),
            ..Default::default()
        });
    }
    let vectors: Vectors = [(1, vec![1., 0.]), (10, vec![0.9, 0.435]), (11, vec![0.9, 0.435]),
        (12, vec![0.9, 0.435]), (13, vec![0.9, 0.435])].into();
    let m = BatchProbe {
        vectors: vectors.clone(),
        omit_ids: [3].into(),
        batch_answers: HashMap::from([
            (1, Answer { choice: 1, confidence: 0.92, reason: "同方向".into(), ..Default::default() }),
            (2, Answer { choice: 0, ..Default::default() }),
            (4, Answer { choice: 1, confidence: 0.89, reason: "同领域".into(), ..Default::default() }),
        ]),
        fallback_answer: Answer { choice: 1, confidence: 0.91, reason: "补判命中".into(), ..Default::default() },
        ..Default::default()
    };
    let plan = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(*m.batch_calls.lock().unwrap(), vec![4]);
    assert_eq!(*m.single_calls.lock().unwrap(), 1);
    assert_eq!(plan.links[0].target, Some(b.people[0].public_id));
    assert_eq!(plan.links[1].target, None);
    assert!(plan.links[1].llm_sig.is_some());
    assert_eq!(plan.links[2].target, Some(b.people[0].public_id));
    assert_eq!(plan.links[3].target, Some(b.people[0].public_id));

    // 同篇重叠的两个待归属署名必须在第二条前结算波次，避免重复归属到同一学者。
    b.credits.truncate(2);
    b.credits[1].work = 10;
    let m_overlap = BatchProbe {
        vectors,
        batch_answers: HashMap::from([
            (1, Answer { choice: 1, confidence: 0.95, reason: "命中".into(), ..Default::default() }),
        ]),
        fallback_answer: Answer { choice: 1, confidence: 0.95, reason: "命中".into(), ..Default::default() },
        ..Default::default()
    };
    let p_overlap = b.solve(&m_overlap, &settings()).await.unwrap();
    assert_eq!(p_overlap.links[0].target, Some(b.people[0].public_id));
    assert_eq!(p_overlap.links[1].target, None);
    assert!(m_overlap.batch_calls.lock().unwrap().is_empty());
}

#[test]
fn cache_first_embedding_respects_required_and_scholar_cap() {
    use std::collections::HashSet;
    let cached: HashMap<i64, Vec<f32>> = (1..=30).map(|id| (id, vec![1.0])).collect();
    // 学者 A 已有 30 篇缓存（>=24），新增 50 篇回填论文应补算 0 篇。
    let scholar_a: Vec<i64> = (1..=80).collect();
    // 学者 B 已有 10 篇缓存（1..=10），新增 40 篇未缓存（101..=140），应仅补算 14 篇凑满 24 篇。
    let mut scholar_b: Vec<i64> = (1..=10).collect();
    scholar_b.extend(101..=140);
    // 待消歧成果 999、1000（未缓存）必须全部补算。
    let required: HashSet<i64> = [999, 1000].into();
    let mut all_ids: Vec<i64> = (1..=80).chain(101..=140).chain([999, 1000]).collect();
    all_ids.sort_unstable();
    let missing = embedding::select_missing_to_fetch(
        &all_ids,
        &cached,
        &required,
        &[scholar_a, scholar_b],
        24,
    );
    assert!(missing.contains(&999) && missing.contains(&1000));
    assert!((31..=80).all(|id| !missing.contains(&id)), "已有 >=24 缓存的学者不应补算新论文");
    let b_added: Vec<i64> = (101..=140).filter(|id| missing.contains(id)).collect();
    assert_eq!(b_added, (101..=114).collect::<Vec<_>>());
}

#[test]
fn embed_plan_prunes_mapped_and_irrelevant_scholars_and_detects_rule_work() {
    let mut b = patent();
    // 学者 2 在机构 2，署名在机构 1 且无合作者 -> 学者 2 不是候选，不应拉取其代表作。
    b.credits[0].orgs = [1].into();
    let plan = b.embed_plan();
    assert!(plan.required_ids.contains(&10));
    assert!(plan.texts.contains_key(&1));
    assert!(!plan.texts.contains_key(&2));
    assert!(!b.has_rule_work(), "纯语义灰区桶在高峰期应判定无规则直通机会");

    // 加上硬映射后无需向量，且高峰期具备规则直通机会。
    b.credits[0].mapped.insert(1);
    assert!(b.embed_plan().texts.is_empty());
    assert!(b.has_rule_work());
}

#[tokio::test]
async fn rejected_normal_merge_is_cached_by_llm_sig() {
    let mut b = block();
    b.people[0].works.extend([3, 4]);
    let vectors: Vectors = (1..=4).map(|id| (id, vec![1., 0.])).collect();
    let m1 = Probe {
        choice: 0,
        vectors: vectors.clone(),
        ..Default::default()
    };
    let p1 = b.solve(&m1, &settings()).await.unwrap();
    assert!(p1.pairs.is_empty());
    assert_eq!(p1.rejected_pairs.len(), 1);
    assert_eq!(m1.requests.lock().unwrap().len(), 1);

    let (a, c, sig) = &p1.rejected_pairs[0];
    let cache = HashMap::from([(format!("pair:{a}:{c}"), sig.clone())]);
    let m2 = Probe {
        choice: 0,
        vectors: vectors.clone(),
        ..Default::default()
    };
    let p2 = b.solve_with_cache(&m2, &settings(), &cache).await.unwrap();
    assert!(p2.pairs.is_empty());
    assert!(m2.requests.lock().unwrap().is_empty(), "相同证据签名应直接跳过重复 LLM 合并判否");

    // 仅学者 version 递增且档位/合作者/相似度未变时仍命中稳态缓存，0 LLM 调用；
    // 跨过作品数档位（2-3 -> 4-9）后缓存失效并重新评估。
    b.people[0].version += 1;
    let _ = b.solve_with_cache(&m2, &settings(), &cache).await.unwrap();
    assert!(m2.requests.lock().unwrap().is_empty());

    b.people[0].works.insert(5);
    b.works.insert(5, Work { id: 5, kind: "paper".into(), ..Default::default() });
    let mut v2 = vectors.clone();
    v2.insert(5, vec![1., 0.]);
    let m3 = Probe {
        choice: 0,
        vectors: v2,
        ..Default::default()
    };
    let _ = b.solve_with_cache(&m3, &settings(), &cache).await.unwrap();
    assert_eq!(m3.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn multi_orcid_scholar_and_intra_bucket_han_orcid_conflicts_do_not_abort() {
    // 1. 复现生产 full:fan|rongfei：多 ORCID 合并后学者持有 2 个历史 ORCID，仍应允许归属无 ORCID / 命中其一的署名，同时拒收第 3 个冲突 ORCID。
    let mut s1 = scholar(1, "Rongfei Fan");
    s1.orcid = Some("0000-0001-8782-0615".into());
    s1.observed.insert("0000-0001-8782-0615".into());
    s1.observed.insert("0000-0002-6441-9711".into());
    s1.team.confirmed.extend([101, 102]);
    let mut b = Block {
        org: Some(1),
        key: parse_name("Rongfei Fan").canonical_key,
        people: vec![s1],
        works: (1..=15)
            .map(|id| (id, Work { id, kind: "paper".into(), ..Default::default() }))
            .collect(),
        credits: vec![
            Credit {
                id: 10,
                work: 10,
                name: "范戎飞".into(),
                orgs: [1].into(),
                orcid: None,
                team: Team { confirmed: [101, 102].into(), ..Default::default() },
                ..Default::default()
            },
            Credit {
                id: 11,
                work: 11,
                name: "Rongfei Fan".into(),
                orgs: [1].into(),
                orcid: Some("0000-0002-6441-9711".into()),
                team: Team { confirmed: [101, 102].into(), ..Default::default() },
                ..Default::default()
            },
            Credit {
                id: 12,
                work: 12,
                name: "Rongfei Fan".into(),
                orgs: [1].into(),
                orcid: Some("0000-0003-9999-9999".into()),
                team: Team { confirmed: [101, 102].into(), ..Default::default() },
                ..Default::default()
            },
        ],
    };
    let m = Offline {
        vectors: [(1, vec![1., 0.]), (10, vec![1., 0.]), (11, vec![1., 0.]), (12, vec![1., 0.])]
            .into(),
        confidence: None,
    };
    let plan = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(plan.links[0].target, Some(b.people[0].public_id));
    assert_eq!(plan.links[1].target, Some(b.people[0].public_id));
    assert_eq!(plan.links[2].target, None, "第 3 个冲突 ORCID 必须拦阻");

    // 2. 复现生产 12 个 Tier 0 死桶（full:lan|xuke）：纯英文名学者同桶遇到硬冲突双汉字名 兰旭柯 vs 兰旭珂，
    // 仅允许第一条归属，第二条退避而不触发事务内中文提权自杀回滚。
    let mut lan = scholar(2, "Xuke Lan");
    lan.team.confirmed.extend([201, 202]);
    b.key = parse_name("Xuke Lan").canonical_key;
    b.people = vec![lan];
    b.credits = vec![
        Credit {
            id: 20,
            work: 10,
            name: "兰旭柯".into(),
            orgs: [1].into(),
            team: Team { confirmed: [201, 202].into(), ..Default::default() },
            ..Default::default()
        },
        Credit {
            id: 21,
            work: 11,
            name: "兰旭珂".into(),
            orgs: [1].into(),
            team: Team { confirmed: [201, 202].into(), ..Default::default() },
            ..Default::default()
        },
        Credit {
            id: 22,
            work: 12,
            name: "兰旭柯".into(),
            orgs: [1].into(),
            team: Team { confirmed: [201, 202].into(), ..Default::default() },
            ..Default::default()
        },
    ];
    let lan_plan = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(lan_plan.links[0].target, Some(b.people[0].public_id));
    assert_eq!(lan_plan.links[1].target, None, "同桶硬冲突汉字名 兰旭珂 不可重复归属到同一学者");
    assert_eq!(lan_plan.links[2].target, Some(b.people[0].public_id));

    // 3. 复现生产 full:zhang|rongqiao：无 ORCID 学者同桶遇到两个不同 ORCID 署名，仅第一条归属，第二条退避。
    let mut zhang = scholar(3, "Rongqiao Zhang");
    zhang.team.confirmed.extend([301, 302]);
    b.key = parse_name("Rongqiao Zhang").canonical_key;
    b.people = vec![zhang];
    b.credits = vec![
        Credit {
            id: 30,
            work: 10,
            name: "Rongqiao Zhang".into(),
            orgs: [1].into(),
            orcid: Some("0000-0002-6948-6745".into()),
            team: Team { confirmed: [301, 302].into(), ..Default::default() },
            ..Default::default()
        },
        Credit {
            id: 31,
            work: 11,
            name: "Rongqiao Zhang".into(),
            orgs: [1].into(),
            orcid: Some("0009-0006-7202-6623".into()),
            team: Team { confirmed: [301, 302].into(), ..Default::default() },
            ..Default::default()
        },
        Credit {
            id: 32,
            work: 12,
            name: "张荣侨".into(),
            orgs: [1].into(),
            orcid: None,
            team: Team { confirmed: [301, 302].into(), ..Default::default() },
            ..Default::default()
        },
    ];
    let zhang_plan = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(zhang_plan.links[0].target, Some(b.people[0].public_id));
    assert_eq!(zhang_plan.links[1].target, None, "同桶第二条冲突 ORCID 不可归属到无 ORCID 学者");
    assert_eq!(zhang_plan.links[2].target, Some(b.people[0].public_id));
}

#[tokio::test]
async fn large_bucket_greedy_catalog_union_and_merge_batching_and_peak_rule_only() {
    #[derive(Default)]
    struct MultiBatchProbe {
        vectors: Vectors,
        link_batches: std::sync::Mutex<Vec<(usize, usize)>>,
        merge_batches: std::sync::Mutex<Vec<(usize, usize)>>,
        single_calls: std::sync::Mutex<usize>,
        merge_answers: HashMap<usize, Answer>,
    }
    #[async_trait::async_trait]
    impl Models for MultiBatchProbe {
        type Error = share_core::AppError;
        fn supports_batch(&self) -> bool {
            true
        }
        async fn embed(&self, _: &HashMap<i64, String>) -> Result<Vectors, Self::Error> {
            Ok(self.vectors.clone())
        }
        async fn judge(&self, _: &str, _: Value, _: &LlmOptions) -> Result<Answer, Self::Error> {
            *self.single_calls.lock().unwrap() += 1;
            Ok(Answer::default())
        }
        async fn judge_batch(
            &self,
            _: &str,
            catalog: Value,
            items: Vec<BatchItem>,
            _: &LlmOptions,
        ) -> Result<HashMap<usize, Answer>, Self::Error> {
            self.link_batches
                .lock()
                .unwrap()
                .push((catalog.as_array().unwrap().len(), items.len()));
            Ok(items
                .into_iter()
                .map(|i| {
                    let top_idx = i.scores[0]["idx"].as_u64().unwrap() as usize;
                    (
                        i.id,
                        Answer {
                            choice: top_idx,
                            confidence: 0.92,
                            reason: "批量命中".into(),
                            ..Default::default()
                        },
                    )
                })
                .collect())
        }
        async fn judge_merge_batch(
            &self,
            _: &str,
            catalog: Value,
            pairs: Vec<MergeBatchItem>,
            _: &LlmOptions,
        ) -> Result<HashMap<usize, Answer>, Self::Error> {
            self.merge_batches
                .lock()
                .unwrap()
                .push((catalog.as_array().unwrap().len(), pairs.len()));
            Ok(pairs
                .into_iter()
                .map(|p| {
                    (
                        p.id,
                        self.merge_answers.get(&p.id).cloned().unwrap_or_default(),
                    )
                })
                .collect())
        }
    }

    // 1. >5 学者大桶（7 位学者）下 3 条待归属专利各自 top-5 候选不完全相同，贪心并集应合并为 1 次 judge_batch。
    let mut b = Block {
        org: None,
        key: parse_name("王超").canonical_key,
        people: (1..=7).map(|id| scholar(id, "王超")).collect(),
        works: (1..=20)
            .map(|id| {
                (
                    id,
                    Work {
                        id,
                        kind: if id <= 7 { "paper" } else { "award" }.into(),
                        ..Default::default()
                    },
                )
            })
            .collect(),
        credits: vec![],
    };
    let mut vectors: Vectors = HashMap::new();
    for id in 1..=7 {
        let angle = (id as f32) * 0.12;
        vectors.insert(id, vec![angle.cos(), angle.sin()]);
    }
    for (cid, work, angle) in [(10, 10, 0.12_f32), (11, 11, 0.48), (12, 12, 0.84)] {
        vectors.insert(work, vec![angle.cos(), angle.sin()]);
        b.credits.push(Credit {
            id: cid,
            work,
            name: "王超".into(),
            orgs: [1].into(),
            ..Default::default()
        });
    }
    let m = MultiBatchProbe {
        vectors: vectors.clone(),
        ..Default::default()
    };
    let plan = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(*m.link_batches.lock().unwrap(), vec![(7, 3)]);
    assert_eq!(*m.single_calls.lock().unwrap(), 0);
    assert!(plan.links.iter().all(|l| l.target.is_some()));

    // 2. 多学者合并桶（4 位多篇学者，6 条候选边）应批量打包为 1 次 judge_merge_batch 并在判否后全部写入 rejected_pairs。
    let mut mb = Block {
        org: Some(1),
        key: parse_name("王超").canonical_key,
        people: (1..=4)
            .map(|id| {
                let mut s = scholar(id, "王超");
                s.works = [id, id + 10].into();
                s
            })
            .collect(),
        works: (1..=20)
            .map(|id| (id, Work { id, kind: "paper".into(), ..Default::default() }))
            .collect(),
        credits: vec![],
    };
    let mv: Vectors = (1..=20).map(|id| (id, vec![1., 0.])).collect();
    let mm = MultiBatchProbe {
        vectors: mv.clone(),
        ..Default::default()
    };
    let mp = mb.solve(&mm, &settings()).await.unwrap();
    assert_eq!(*mm.merge_batches.lock().unwrap(), vec![(4, 6)]);
    assert_eq!(*mm.single_calls.lock().unwrap(), 0);
    assert_eq!(mp.rejected_pairs.len(), 6);

    // 3. 高峰期 rule_only 模式：混合桶（1 条规则直通 + 1 条需 LLM 灰区）仅嵌入规则项、提交规则项并置 deferred_llm=true，0 LLM 调用。
    mb.people.truncate(2);
    mb.people[0].works = [1].into();
    mb.people[1].works = [2].into();
    mb.people[0].team.confirmed.insert(900);
    mb.credits = vec![
        Credit {
            id: 50,
            work: 10,
            name: "王超".into(),
            orgs: [1].into(),
            team: Team { confirmed: [900].into(), ..Default::default() },
            ..Default::default()
        },
        Credit {
            id: 51,
            work: 11,
            name: "王超".into(),
            orgs: [1].into(),
            ..Default::default()
        },
    ];
    let rule_plan = mb.embed_plan_for(true);
    assert!(rule_plan.required_ids.contains(&10));
    assert!(!rule_plan.required_ids.contains(&11), "高峰期不应为纯 LLM 署名付费嵌入");
    let peak_probe = MultiBatchProbe {
        vectors: mv,
        ..Default::default()
    };
    let res = mb
        .solve_with_cache_mode(&peak_probe, &settings(), &HashMap::new(), true)
        .await
        .unwrap();
    assert!(res.deferred_llm);
    assert_eq!(res.links.len(), 1);
    assert_eq!(res.links[0].target, Some(mb.people[0].public_id));
    assert!(peak_probe.link_batches.lock().unwrap().is_empty());
    assert_eq!(*peak_probe.single_calls.lock().unwrap(), 0);
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn db_apply_link_succeeds_on_multi_orcid_merged_scholar_and_rejects_third_orcid() {
    let pool = governance_pool().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学');
         INSERT INTO scholars(name,normalized_name,publication_status,orcid) VALUES
           ('Rongfei Fan','rongfei fan','published','0000-0001-8782-0615'),
           ('Rongfei Fan','rongfei fan','published',NULL);
         INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES
           ('paper','p1','p1','published'),
           ('paper','p2','p2','published'),
           ('patent','pat1','pat1','published'),
           ('paper','p3','p3','published'),
           ('paper','p4','p4','published');
         INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,status,evidence) VALUES
           (1,1,'Rongfei Fan','author','confirmed','[{\"orcid\":\"0000-0001-8782-0615\"}]'::jsonb),
           (2,2,'Rongfei Fan','author','confirmed','[{\"orcid\":\"0000-0002-6441-9711\"}]'::jsonb);
         INSERT INTO contributions(achievement_id,raw_name,role_code,status,evidence) VALUES
           (3,'范戎飞','inventor','unresolved','[]'::jsonb),
           (4,'Rongfei Fan','author','unresolved','[{\"orcid\":\"0000-0002-6441-9711\"}]'::jsonb),
           (5,'Rongfei Fan','author','unresolved','[{\"orcid\":\"0000-0003-9999-9999\"}]'::jsonb);",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let s_ids: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM scholars ORDER BY id")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    let c_rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT public_id, version FROM contributions WHERE status='unresolved' ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let d_merge = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "Rongfei Fan / Rongfei Fan",
        answer: &Answer {
            choice: 1,
            confidence: 0.95,
            reason: "多 ORCID 合并".into(),
            ..Default::default()
        },
    };
    apply::apply_merge_tx_with_run(
        &mut tx,
        &d_merge,
        s_ids[0],
        s_ids[1],
        None,
        apply::MergeFlags {
            allow_overlap: false,
            allow_multi_orcid: true,
            allow_orcid_review: false,
        },
    )
    .await
    .unwrap();

    // 合并后幸存者同时持有两个观测 ORCID：无 ORCID 专利与命中已有 ORCID 的论文均须正常归属成功。
    let d_link = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "范戎飞",
        answer: &Answer {
            choice: 1,
            confidence: 0.93,
            reason: "同领域".into(),
            ..Default::default()
        },
    };
    apply::apply_link_tx(&mut tx, &d_link, s_ids[0], &[c_rows[0]], &[1])
        .await
        .expect("多 ORCID 学者应允许归属无 ORCID 专利");
    apply::apply_link_tx(&mut tx, &d_link, s_ids[0], &[c_rows[1]], &[1])
        .await
        .expect("多 ORCID 学者应允许归属命中已有 ORCID 的论文");
    let third = apply::apply_link_tx(&mut tx, &d_link, s_ids[0], &[c_rows[2]], &[1]).await;
    assert!(
        third.is_err(),
        "第 3 个与学者已有集合冲突的 ORCID 必须继续拦阻"
    );
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn identity_guardrail_populates_orcid_and_mapped_candidates_for_human_review() {
    let mut b = block();
    b.org = None;
    b.key = parse_name("Linfeng Zhang").canonical_key;
    let mut mapped_conflict = scholar(1, "Linfeng Zhang");
    mapped_conflict.orcid = Some("0000-0003-4773-2279".into());
    mapped_conflict.orgs.clear();
    let mut orcid_match = scholar(2, "Zhang, Linfeng");
    orcid_match.orcid = Some("0000-0002-8470-5846".into());
    orcid_match.orgs.clear();
    b.people = vec![mapped_conflict.clone(), orcid_match.clone()];

    b.credits = vec![Credit {
        id: 10,
        work: 3,
        name: "Linfeng Zhang".into(),
        orcid: Some("0000-0002-8470-5846".into()),
        mapped: [1].into(),
        ..Default::default()
    }];

    // 1. 源头映射指向不同 ORCID 学者（污染映射）：自动丢弃污染映射并直接归属到同 ORCID 兼容学者。
    let p = b.solve(&Probe::default(), &settings()).await.unwrap();
    assert_eq!(p.links.len(), 1);
    assert_eq!(p.links[0].review, None);
    assert_eq!(p.links[0].target, Some(orcid_match.public_id));
    assert!(p.links[0].allow_polluted_mapping_override);

    // 若库中仅有污染映射学者（无任何兼容候选），丢弃污染映射后干净落入无候选状态，不再污染人工队列。
    b.people = vec![mapped_conflict.clone()];
    let p_only_mapped = b.solve(&Probe::default(), &settings()).await.unwrap();
    assert_eq!(p_only_mapped.links[0].review, None);
    assert_eq!(p_only_mapped.links[0].target, None);

    // 2. 同 ORCID 但姓名缩写/差异（如 Min Zhang vs Minlei Zhang）：走 AI 复核。
    let mut b_same = block();
    b_same.key = parse_name("Min Zhang").canonical_key;
    let mut minlei = scholar(1, "Minlei Zhang");
    minlei.orcid = Some("0000-0001-5842-9107".into());
    minlei.works = [1].into();
    let mut alt = scholar(2, "Min Zhang");
    alt.works = [3].into();
    b_same.people = vec![minlei.clone(), alt.clone()];
    b_same.credits = vec![Credit {
        id: 20,
        work: 2,
        name: "Min Zhang".into(),
        orgs: [1].into(),
        orcid: Some("0000-0001-5842-9107".into()),
        mapped: [1].into(),
        ..Default::default()
    }];
    let vecs: Vectors = [1, 2, 3].into_iter().map(|id| (id, vec![1., 0.])).collect();

    // 2a. AI 拿不准（choice=0, conf=0.50）：保留 Identity 人工单且候选列表完整，二次运行命中缓存 0 调用。
    let m_unc = Probe {
        choice: 0,
        confidence: Some(0.50),
        vectors: vecs.clone(),
        ..Default::default()
    };
    let p_unc = b_same.solve(&m_unc, &settings()).await.unwrap();
    assert_eq!(p_unc.links[0].review, Some(Review::Identity));
    assert_eq!(p_unc.links[0].target, None);
    let score_ids: Vec<Uuid> = p_unc.links[0].scores.iter().map(|s| s.id).collect();
    assert!(score_ids.contains(&minlei.public_id));
    assert!(score_ids.contains(&alt.public_id));
    let sig_u = p_unc.links[0].llm_sig.clone().expect("应缓存不确定签名");
    let cache_u = HashMap::from([("cluster:20".to_owned(), sig_u)]);
    let m_unc2 = Probe {
        choice: 0,
        confidence: Some(0.50),
        vectors: vecs.clone(),
        ..Default::default()
    };
    let p_unc2 = b_same
        .solve_with_cache(&m_unc2, &settings(), &cache_u)
        .await
        .unwrap();
    assert_eq!(p_unc2.links[0].review, Some(Review::Identity));
    assert!(m_unc2.requests.lock().unwrap().is_empty());

    // 2b. AI 高置信确认同一人（choice=1, conf=0.95）：放行归属并标记 allow_orcid_name_review。
    let m_yes = Probe {
        choice: 1,
        confidence: Some(0.95),
        vectors: vecs.clone(),
        ..Default::default()
    };
    let p_yes = b_same.solve(&m_yes, &settings()).await.unwrap();
    assert_eq!(p_yes.links[0].review, None);
    assert_eq!(p_yes.links[0].target, Some(minlei.public_id));
    assert!(p_yes.links[0].allow_orcid_name_review);

    // 2c. AI 明确判定 ORCID 错挂不同人（choice=0, conf=0.85）：移出人工队列并缓存签名，二次运行 0 调用。
    let m_no = Probe {
        choice: 0,
        confidence: Some(0.85),
        vectors: vecs.clone(),
        ..Default::default()
    };
    let p_no = b_same.solve(&m_no, &settings()).await.unwrap();
    assert_eq!(p_no.links[0].review, None);
    assert_eq!(p_no.links[0].target, None);
    let sig_d = p_no.links[0].llm_sig.clone().expect("应缓存非同一人签名");
    let cache_d = HashMap::from([("cluster:20".to_owned(), sig_d)]);
    let m_no2 = Probe {
        choice: 0,
        confidence: Some(0.85),
        vectors: vecs,
        ..Default::default()
    };
    let p_no2 = b_same
        .solve_with_cache(&m_no2, &settings(), &cache_d)
        .await
        .unwrap();
    assert_eq!(p_no2.links[0].review, None);
    assert!(m_no2.requests.lock().unwrap().is_empty());
}

#[test]
fn cleans_html_entities_nicknames_footnotes_and_template_noise() {
    use super::name_key::{
        clean_raw_name, names_orcid_compatible, names_orcid_review_worthy, parse_name,
        scholar_credit_name_compatible,
    };

    for (dirty, clean_ref, expected_key) in [
        ("Josep Pe&ntilde;uelas", "Josep Peñuelas", "full:penuelas|josep"),
        ("Roland B&uuml;rgmann", "Roland Bürgmann", "full:burgmann|roland"),
        ("Xuhai &quot;Orson&quot; Xu", "Xuhai Xu", "full:xu|xuhai"),
        ("WANG Guan-bo2,3", "Guanbo Wang", "full:wang|guanbo"),
        ("Li Ming 1,2*", "Ming Li", "full:li|ming"),
    ] {
        assert_eq!(parse_name(dirty).canonical_key, expected_key, "{dirty}");
        assert_eq!(
            parse_name(dirty).canonical_key,
            parse_name(clean_ref).canonical_key,
            "{dirty} vs {clean_ref}"
        );
        assert!(
            scholar_credit_name_compatible(clean_ref, &[], dirty),
            "{dirty} 应与 {clean_ref} 自动兼容"
        );
    }

    assert_eq!(clean_raw_name("CHEN Yu²"), "CHEN Yu");
    assert_eq!(
        parse_name("CHEN Yu²").canonical_key,
        parse_name("CHEN Yu").canonical_key
    );
    assert!(!names_orcid_compatible("CHEN Yu²", "Yuehua Chen"));
    assert_eq!(parse_name("\"Wei Zhang\"").canonical_key, "full:zhang|wei");
    assert_eq!(clean_raw_name("Scholar 1"), "Scholar 1");

    let alim_dirty = "Alim $StringUtils.gbEncoding($!{author.mingCn}) Ruzi 阿里木&middot;肉孜";
    assert_eq!(clean_raw_name(alim_dirty), "Alim Ruzi 阿里木·肉孜");
    assert!(names_orcid_review_worthy("Alim Ruzi", alim_dirty));
    assert!(
        parse_name("Xiao-Feng 晓锋 Li 王")
            .canonical_key
            .starts_with("literal:"),
        "异姓双语署名必须保持 literal 拦截"
    );
}

#[tokio::test]
async fn polluted_observed_orcid_does_not_mask_authoritative_orcid_conflict() {
    // 复现线上 #247502：李政主 ORCID 为 A，但历史污染 observed 混入了 Linshuo Zheng 的 ORCID B。
    let mut li_zheng = scholar(1, "李政");
    li_zheng.orcid = Some("0000-0002-1518-5605".into());
    li_zheng.observed = [
        "0000-0002-1518-5605".into(),
        "0000-0003-2383-7607".into(),
    ]
    .into();
    let mut linshuo = scholar(2, "Linshuo Zheng");
    linshuo.orcid = Some("0000-0003-2383-7607".into());

    let credit = Credit {
        id: 30,
        work: 3,
        name: "Linshuo Zheng".into(),
        orgs: [1].into(),
        orcid: Some("0000-0003-2383-7607".into()),
        mapped: [1].into(),
        ..Default::default()
    };

    // 1. 无兼容候选时直接丢弃污染映射、0 LLM 调用、不进人工队列。
    let mut b_only_polluted = block();
    b_only_polluted.key = parse_name("Linshuo Zheng").canonical_key;
    b_only_polluted.people = vec![li_zheng.clone()];
    b_only_polluted.credits = vec![credit.clone()];
    let probe0 = Probe::default();
    let plan0 = b_only_polluted.solve(&probe0, &settings()).await.unwrap();
    assert_eq!(plan0.links[0].review, None);
    assert_eq!(plan0.links[0].target, None);
    assert!(
        probe0.requests.lock().unwrap().is_empty(),
        "observed 历史污染不得误触同 ORCID AI 复核"
    );

    // 2. 存在真主学者时，丢弃污染映射并直接归属给权威 ORCID 一致的真主。
    let mut b_with_owner = block();
    b_with_owner.key = parse_name("Linshuo Zheng").canonical_key;
    b_with_owner.people = vec![li_zheng, linshuo.clone()];
    b_with_owner.credits = vec![credit];
    let probe1 = Probe::default();
    let plan1 = b_with_owner.solve(&probe1, &settings()).await.unwrap();
    assert_eq!(plan1.links[0].review, None);
    assert_eq!(plan1.links[0].target, Some(linshuo.public_id));
    assert!(plan1.links[0].allow_polluted_mapping_override);
    assert!(probe1.requests.lock().unwrap().is_empty());

    // 3. 合法多 ORCID 合并后的同名兼容学者（王伟持有 A 与 observed B，来稿 Wang Wei 持 B）仍保持零 LLM 直通。
    let mut wang_wei = scholar(3, "王伟");
    wang_wei.orcid = Some("0000-0001-1111-1111".into());
    wang_wei.observed = [
        "0000-0001-1111-1111".into(),
        "0000-0002-2222-2222".into(),
    ]
    .into();
    let mut b_multi = block();
    b_multi.key = parse_name("Wang Wei").canonical_key;
    b_multi.people = vec![wang_wei.clone()];
    b_multi.credits = vec![Credit {
        id: 31,
        work: 4,
        name: "Wang Wei".into(),
        orgs: [1].into(),
        orcid: Some("0000-0002-2222-2222".into()),
        mapped: [3].into(),
        ..Default::default()
    }];
    let probe2 = Probe::default();
    let plan2 = b_multi.solve(&probe2, &settings()).await.unwrap();
    assert_eq!(plan2.links[0].target, Some(wang_wei.public_id));
    assert!(!plan2.links[0].allow_polluted_mapping_override);
    assert!(probe2.requests.lock().unwrap().is_empty());

    // 4. 同权威 ORCID 的编码/模板脏名送入 AI 复核时，应清洗 subject.name 并在不确定时保留 answer 理由。
    let mut alim = scholar(4, "Alim Ruzi");
    alim.orcid = Some("0000-0002-2962-3282".into());
    alim.works = [1].into();
    let mut b_alim = block();
    b_alim.key = parse_name("Alim Ruzi").canonical_key;
    b_alim.people = vec![alim];
    b_alim.credits = vec![Credit {
        id: 32,
        work: 2,
        name: "Alim $StringUtils.gbEncoding($!{author.mingCn}) Ruzi 阿里木&middot;肉孜".into(),
        orgs: [1].into(),
        orcid: Some("0000-0002-2962-3282".into()),
        mapped: [4].into(),
        ..Default::default()
    }];
    let probe3 = Probe {
        choice: 0,
        confidence: Some(0.55),
        vectors: [1, 2].into_iter().map(|id| (id, vec![1., 0.])).collect(),
        ..Default::default()
    };
    let plan3 = b_alim.solve(&probe3, &settings()).await.unwrap();
    assert_eq!(plan3.links[0].review, Some(Review::Identity));
    assert!((plan3.links[0].answer.confidence - 0.55).abs() < 1e-4);
    let reqs = probe3.requests.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0]["subject"]["name"], "Alim Ruzi 阿里木·肉孜");
}

#[test]
fn classify_release_separates_rate_limit_from_hard_failures() {
    use share_core::AppError;

    let rl = AppError::Unavailable {
        code: "UPSTREAM_RATE_LIMITED",
        message: "限流".into(),
        retryable: true,
    };
    let budget = AppError::Unprocessable {
        code: "BUDGET_EXHAUSTED",
        message: "预算耗尽".into(),
    };
    let peak = AppError::Unprocessable {
        code: "PEAK_HOURS_PAUSED",
        message: "高峰暂缓".into(),
    };
    let hard = crate::scholar_tx::invalid("bad json");

    assert_eq!(runner::classify_release(&rl), runner::ReleaseAction::RateLimited);
    assert_eq!(runner::classify_release(&budget), runner::ReleaseAction::Paused);
    assert_eq!(runner::classify_release(&peak), runner::ReleaseAction::Paused);
    assert_eq!(runner::classify_release(&hard), runner::ReleaseAction::Failed);
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn rate_limited_release_cools_down_without_incrementing_attempts() {
    let pool = governance_pool().await;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO governance_dirty_buckets(organization_id,name_key,reason,lease_owner,lease_until,attempts)
         VALUES(1,'full:liu|feng','scholar','worker-1',now()+interval '5 minutes',0) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let rl = share_core::AppError::Unavailable {
        code: "UPSTREAM_RATE_LIMITED",
        message: "限流".into(),
        retryable: true,
    };
    let act = runner::release_bucket_for_test(&pool, id, "worker-1", &rl)
        .await
        .unwrap();
    assert_eq!(act, runner::ReleaseAction::RateLimited);
    let (attempts, last_error, has_cooldown, lease_cleared): (i32, Option<String>, bool, bool) =
        sqlx::query_as(
            "SELECT attempts, last_error,
                    next_retry_at > now() + interval '40 seconds' AND next_retry_at < now() + interval '90 seconds',
                    lease_owner IS NULL AND lease_until IS NULL AND claimed_version IS NULL
             FROM governance_dirty_buckets WHERE id=$1",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(attempts, 0, "429 限流不可累加永久 attempts 打死桶");
    assert_eq!(last_error.as_deref(), Some("UPSTREAM_RATE_LIMITED"));
    assert!(has_cooldown, "429 限流须写入约 60 秒冷却窗口");
    assert!(lease_cleared, "释放桶须清空租约");
}

#[test]
fn strict_name_guard_blocks_english_and_prefix_snowball_but_keeps_legitimate_variants() {
    use super::name_key::{
        indexable_name_key, names_orcid_compatible, scholar_credit_name_compatible,
        scholars_name_compatible,
    };

    // 1. 绝不允许不同英文全名、中英拼音不匹配、或中文单字名做双字名前缀串并。
    for (a, b) in [
        ("Jian Zhang", "Jing Zhang"),
        ("Jian Zhang", "Jianyu Zhang"),
        ("Jian Zhang", "Jian-Yu Zhang"),
        ("Jian Zhang", "Mingjian Zhang"),
        ("Jian Zhang", "张靖"),
        ("张建", "Jianyu Zhang"),
        ("Ying Li", "Yinghong Li"),
        ("Ying Li", "Yue Li"),
        ("Yue Li", "Yuemei Li"),
        ("Bing Liu", "Bo Liu"),
        ("Bo Li", "Bo-Yuan Li"),
        ("Sifeng Liu", "Si Liu"),
        ("Yonghua Hu", "Yong Hu"),
        ("Yanan Luo", "Yan Luo"),
        ("Xiaojie Wang", "Xia Wang"),
        ("董进", "Jin Song Dong"),
        ("刘宇航", "Yuzhan Liu"),
        ("琦王", "Qiang Wang"),
        ("Lin Gu", "Yi Xu"),
        ("Chao M. Wang", "Chao K. Wang"),
        ("H. K. Huang", "Hao-Ran Huang"),
        ("Jian K. Zhang", "Jianyu Zhang"),
        ("Y. 伟 Zheng 郑", "郑云"),
    ] {
        assert!(
            !names_orcid_compatible(a, b),
            "不应放行不兼容全名: {a} <-> {b}"
        );
        assert!(
            !names_orcid_compatible(b, a),
            "不应放行不兼容全名(对称): {b} <-> {a}"
        );
    }

    // 2. 合法变体必须继续放行（独立单字母中间名、双常见姓倒序、双字母缩写、ü/lv/lyu、中英混排）。
    for (a, b) in [
        ("Chao Wang", "Chao M. Wang"),
        ("王超", "Chao M. Wang"),
        ("Chao Wang", "Wang, Chao M."),
        ("Chao M. Wang", "Wang, Chao M."),
        ("Yang Liu", "Liu Yang"),
        ("李阳", "Li Yang"),
        ("杨莉", "Li Yang"),
        ("H. R. Huang", "Hao-Ran Huang"),
        ("W -T Ye", "Wentao Ye"),
        ("X. C. Xie", "谢心澄"),
        ("Zhi Lu", "Zhi Lyu"),
        ("Y. 云 Zheng 郑", "郑云"),
        ("H. Huang", "黄浩"),
        ("John M. Smith", "John Michael Smith"),
        ("Chao M. Wang", "Chao Ming Wang"),
        ("Jian Y. Zhang", "Jian-Yu Zhang"),
        ("Jian Y. Zhang", "张建宇"),
    ] {
        assert!(names_orcid_compatible(a, b), "合法变体应兼容: {a} <-> {b}");
        assert!(
            names_orcid_compatible(b, a),
            "合法变体应兼容(对称): {b} <-> {a}"
        );
    }

    // 3. 首字母主名桥接防护：主名 J. Zhang 且已吸纳 Jian Zhang 后，绝不能再合并或归属 Jing Zhang。
    let jian_aliases = vec!["Jian Zhang".to_owned()];
    assert!(scholars_name_compatible("J. Zhang", &jian_aliases, "张建", &[]));
    assert!(!scholars_name_compatible("J. Zhang", &jian_aliases, "Jing Zhang", &[]));
    assert!(!scholars_name_compatible("J. Zhang", &jian_aliases, "Jianyu Zhang", &[]));
    assert!(scholar_credit_name_compatible("J. Zhang", &jian_aliases, "张建"));
    assert!(!scholar_credit_name_compatible("J. Zhang", &jian_aliases, "Jing Zhang"));
    // 双字母缩写主名桥接防护：H. R. Huang 吸纳 Hao-Ran Huang 后不得再合并 Hui-Rong Huang。
    let hr_aliases = vec!["Hao-Ran Huang".to_owned()];
    assert!(scholars_name_compatible("H. R. Huang", &hr_aliases, "黄浩然", &[]));
    assert!(!scholars_name_compatible("H. R. Huang", &hr_aliases, "Hui-Rong Huang", &[]));

    // 4. indexable_name_key：全名学者不写 initial:*，不写不兼容脏署名；纯缩写主名不派生冲突 full:*。
    assert_eq!(
        indexable_name_key("Jian Zhang", "Jian Zhang"),
        Some(("full:zhang|jian".into(), "canonical"))
    );
    assert_eq!(indexable_name_key("Jian Zhang", "J. Zhang"), None);
    assert_eq!(indexable_name_key("Jian Zhang", "Jing Zhang"), None);
    assert_eq!(indexable_name_key("Jian Zhang", "Jianyu Zhang"), None);
    assert_eq!(indexable_name_key("Jian Zhang", "Xiaowen Wang"), None);
    assert_eq!(
        indexable_name_key("李阳", "Li Yang"),
        Some(("full:yang|li".into(), "canonical"))
    );
    assert_eq!(
        indexable_name_key("H. Huang", "H. Huang"),
        Some(("initial:huang|h".into(), "initial"))
    );
    assert_eq!(indexable_name_key("H. Huang", "Hao Huang"), None);
}

#[tokio::test]
async fn engine_blocks_cross_name_merges_multi_orcid_links_and_initial_bridge() {
    let vecs: Vectors = (1..=10).map(|id| (id, vec![1.0, 0.0])).collect();
    let probe = || Probe {
        choice: 1,
        confidence: Some(0.99),
        vectors: vecs.clone(),
        ..Default::default()
    };

    // 1. 即使两人同时携带相同的 initial:* 或污染 full:* 键且有 5 位共同确认合作者，
    //    普通规则合并、普通 LLM 合并、多 ORCID 合并与未归属署名归属均须彻底拦截不同全名。
    for (bucket_key, name_a, name_b) in [
        ("initial:zhang|j", "Jian Zhang", "Jing Zhang"),
        ("full:zhang|jing", "Jian Zhang", "Jing Zhang"),
        ("full:zhang|jian", "Jian Zhang", "Jianyu Zhang"),
        ("full:zhang|jing", "Jian Zhang", "张靖"),
        ("initial:liu|b", "Bing Liu", "Bo Liu"),
    ] {
        let mut b = block();
        b.key = bucket_key.into();
        let mut s1 = scholar(1, name_a);
        let mut s2 = scholar(2, name_b);
        s1.works = [1, 3].into();
        s2.works = [2, 4].into();
        s1.keys.insert(bucket_key.into());
        s2.keys.insert(bucket_key.into());
        s1.team.confirmed = [101, 102, 103, 104, 105].into();
        s2.team.confirmed = [101, 102, 103, 104, 105].into();
        b.people = vec![s1.clone(), s2.clone()];
        b.credits = vec![Credit {
            id: 20,
            public_id: Uuid::from_u128(20),
            version: 1,
            name: name_b.into(),
            scope: "real".into(),
            work: 5,
            orgs: [1].into(),
            team: Team {
                confirmed: [101, 102, 103].into(),
            ..Default::default()
            },
            ..Default::default()
        }];
        b.works = (1..=6)
            .map(|id| {
                (
                    id,
                    Work {
                        id,
                        kind: "paper".into(),
                        title: format!("paper {id}"),
                        ..Default::default()
                    },
                )
            })
            .collect();

        let p = b.solve(&probe(), &settings()).await.unwrap();
        assert!(p.pairs.is_empty(), "普通合并必须拦截 {name_a} / {name_b}");
        assert!(
            p.links.iter().all(|l| l.target != Some(s1.public_id)),
            "署名 {name_b} 绝不可归属给 {name_a}"
        );

        // 多 ORCID 路径同样必须拦截。
        b.people[0].orcid = Some("0000-0001-1111-1111".into());
        b.people[1].orcid = Some("0000-0002-2222-2222".into());
        b.credits.clear();
        let p_multi = b.solve(&probe(), &settings()).await.unwrap();
        assert!(
            p_multi.pairs.is_empty(),
            "多 ORCID 合并必须拦截 {name_a} / {name_b}"
        );
    }

    // 2. 簇内传递性首字母桥接防护：J. Zhang 吸收 Jian Zhang 后，绝不可再顺手吸收同桶的 Jing Zhang。
    let mut b = block();
    b.key = "initial:zhang|j".into();
    let mut init_s = scholar(1, "J. Zhang");
    init_s.works = [1, 4, 5].into(); // 高产幸存者，合并后主名仍为 J. Zhang
    let mut jian = scholar(2, "Jian Zhang");
    jian.works = [2, 6].into();
    let mut jing = scholar(3, "Jing Zhang");
    jing.works = [3, 7].into();
    for s in [&mut init_s, &mut jian, &mut jing] {
        s.team.confirmed = [101, 102, 103].into();
    }
    b.people = vec![init_s, jian, jing];
    b.works = (1..=8)
        .map(|id| {
            (
                id,
                Work {
                    id,
                    kind: "paper".into(),
                    title: format!("paper {id}"),
                    ..Default::default()
                },
            )
        })
        .collect();
    let p = b.solve(&probe(), &settings()).await.unwrap();
    assert_eq!(
        p.pairs.len(),
        1,
        "J. Zhang 最多只能吸收一位兼容全名学者，绝不可桥接吸收两位不同全名学者"
    );
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn indexer_clean_keys_delta_wakeup_and_repair_undo_lifecycle() {
    let pool = governance_pool().await;
    sqlx::raw_sql(
        "INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲校','甲校'),('乙校','乙校'),('丙校','丙校');
         INSERT INTO scholars(name,normalized_name,aliases,publication_status) VALUES
           ('Jian Zhang','jian zhang',ARRAY['Jing Zhang','J. Zhang'],'published'),
           ('Jian Zhang','jian zhang',ARRAY[]::text[],'published'),
           ('Jian Zhang','jian zhang',ARRAY[]::text[],'published'),
           ('Jing Zhang','jing zhang',ARRAY[]::text[],'published'),
           ('H. Huang','h. huang',ARRAY[]::text[],'published'),
           ('Zhenpo Wang','zhenpo wang',ARRAY[]::text[],'published'),
           ('Zhengpo Wang','zhengpo wang',ARRAY[]::text[],'published');
         UPDATE scholars SET orcid='0000-0002-1111-1111' WHERE id IN (6);
         INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES
           ('paper','甲校论文1','甲校论文1','published'),
           ('paper','乙校论文2','乙校论文2','published'),
           ('paper','丙校论文3','丙校论文3','published'),
           ('paper','错挂论文4','错挂论文4','published'),
           ('paper','缩写论文5','缩写论文5','published'),
           ('paper','待归属专利6','待归属专利6','published'),
           ('paper','同ORCID拼写7','同ORCID拼写7','published'),
           ('paper','同ORCID拼写8','同ORCID拼写8','published'),
           ('paper','乙校独立论文9','乙校独立论文9','published'),
           ('paper','丙校独立论文10','丙校独立论文10','published'),
           ('paper','甲校独立论文11','甲校独立论文11','published');
         INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status,evidence) VALUES
           (1,1,'Jian Zhang','author',1,'confirmed','[]'),
           (2,1,'Jianyu Zhang','author',2,'confirmed','[]'),
           (3,1,'J. Zhang','author',3,'confirmed','[]'),
           (4,1,'Xiaowen Wang','author',1,'confirmed','[]'),
           (9,2,'Jian Zhang','author',2,'confirmed','[]'),
           (10,3,'Jian Zhang','author',3,'confirmed','[]'),
           (11,4,'Jing Zhang','author',1,'confirmed','[]'),
           (5,5,'H. Huang','author',1,'confirmed','[]'),
           (7,6,'Zhenpo Wang','author',1,'confirmed','[{\"orcid\":\"0000-0002-1111-1111\"}]'),
           (8,7,'Zhengpo Wang','author',1,'confirmed','[{\"orcid\":\"0000-0002-1111-1111\"}]');
         INSERT INTO contributions(achievement_id,raw_name,role_code,affiliation_org_id) VALUES
           (6,'Jian Zhang','author',1);",
    )
    .execute(&pool)
    .await
    .unwrap();

    // 1. refresh 必须剔除全名学者 1 身上的 Jing Zhang / Jianyu Zhang / Xiaowen Wang 与冗余 initial:zhang|j，
    //    同时保留纯缩写学者 5 的 initial:huang|h。
    let mut tx = pool.begin().await.unwrap();
    indexer::refresh(&mut tx, &[1, 2, 3, 4, 5, 6, 7])
        .await
        .unwrap();
    let s1_keys: Vec<String> = sqlx::query_scalar(
        "SELECT name_key FROM scholar_name_keys WHERE scholar_id=1 ORDER BY name_key",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(s1_keys, vec!["full:zhang|jian".to_owned()]);
    let s5_keys: Vec<String> = sqlx::query_scalar(
        "SELECT name_key FROM scholar_name_keys WHERE scholar_id=5 ORDER BY name_key",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(s5_keys, vec!["initial:huang|h".to_owned()]);

    // 2. 独行纯缩写学者 5（同校既无全名 Huang, H* 也无未归属缩写署名）不得再被 multi_scholars 盲目塞进 P3 队列；
    //    随后当全名学者 黄浩 后到同一机构时，增量唤醒必须反向唤醒 (1, initial:huang|h) 消除到达顺序盲区。
    let s5_buckets = indexer::refresh_people_and_collect(&mut tx, &[5])
        .await
        .unwrap();
    assert!(s5_buckets.is_empty());
    let hao_id: i64 = sqlx::query_scalar(
        "INSERT INTO scholars(name,normalized_name,publication_status) VALUES ('黄浩','黄浩','published') RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status)
         VALUES (6,$1,'黄浩','author',1,'confirmed')",
    )
    .bind(hao_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    let hao_delta = indexer::refresh_people_and_collect_delta(&mut tx, &[hao_id])
        .await
        .unwrap();
    assert!(
        hao_delta.contains(&(Some(1), "initial:huang|h".to_owned())),
        "全名学者后到时须反向唤醒已有纯缩写学者桶: {hao_delta:?}"
    );
    sqlx::query("DELETE FROM contributions WHERE scholar_id=$1")
        .bind(hao_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM scholar_org_memberships WHERE scholar_id=$1")
        .bind(hao_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM scholar_name_keys WHERE scholar_id=$1")
        .bind(hao_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM scholars WHERE id=$1")
        .bind(hao_id)
        .execute(&mut *tx)
        .await
        .unwrap();

    // 3. 学者 1 已在甲/乙/丙三校挂名：若只是重新刷新且无新增 (org, name_key)，增量唤醒返回 0 桶，绝不重炸乙/丙校！
    let no_delta = indexer::refresh_people_and_collect_delta(&mut tx, &[1])
        .await
        .unwrap();
    assert!(no_delta.is_empty());
    tx.commit().await.unwrap();

    // 4. 事务护栏校验：
    //    (a) 自动合并 Jian Zhang (1) + Jing Zhang (4) 必须被 apply_merge_tx 拒绝；
    //    (b) Layer-0 同 ORCID 拼写复核（allow_orcid_review=true）合并 Zhenpo Wang (6) + Zhengpo Wang (7) 必须放行！
    let s_ids: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM scholars ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let bad_d = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "Jian Zhang / Jing Zhang",
        answer: &Answer::default(),
    };
    assert!(
        apply::apply_merge_tx(&mut tx, &bad_d, s_ids[0], s_ids[3])
            .await
            .is_err()
    );
    let spell_d = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "Zhenpo Wang / Zhengpo Wang",
        answer: &Answer::default(),
    };
    assert!(
        apply::apply_merge_tx_with_run(
            &mut tx,
            &spell_d,
            s_ids[5],
            s_ids[6],
            None,
            apply::MergeFlags {
                allow_overlap: false,
                allow_multi_orcid: false,
                allow_orcid_review: true,
            },
        )
        .await
        .is_ok()
    );
    tx.rollback().await.unwrap();

    // 5. 模拟线上已存在的历史误并 + 后续依赖合并 + 脏键 + 空 P3 桶，验证 repair::run_repair 预演与 --apply 无损回滚清理。
    sqlx::raw_sql(
        "INSERT INTO accounts(id,username,username_lower,display_name,email,email_normalized,password_hash,is_admin,status)
         VALUES (99,'admin_test','admin_test','Admin','admin@test.local','admin@test.local','x',true,'active') ON CONFLICT DO NOTHING;
         UPDATE ai_governance_policy SET auto_enabled=false WHERE id=1;",
    )
    .execute(&pool)
    .await
    .unwrap();
    // 先用人工来源模拟历史遗留误并（再改 decided_by_kind='ai' 模拟旧代码放行），再叠一次合法 Jian Zhang / Jian Zhang 合并。
    let mut tx = pool.begin().await.unwrap();
    let human_seed = apply::Decision {
        case_id: None,
        actor: Some(99),
        source: "human",
        label: "Jian Zhang / Jing Zhang",
        answer: &Answer::default(),
    };
    let bad_pid = apply::apply_merge_tx(&mut tx, &human_seed, s_ids[0], s_ids[3])
        .await
        .unwrap();
    sqlx::query("UPDATE governance_decisions SET decided_by_kind='ai',actor_account_id=NULL WHERE public_id=$1")
        .bind(bad_pid)
        .execute(&mut *tx)
        .await
        .unwrap();
    let good_follow = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "Jian Zhang / Jian Zhang",
        answer: &Answer::default(),
    };
    apply::apply_merge_tx(&mut tx, &good_follow, s_ids[0], s_ids[1])
        .await
        .unwrap();
    // 同 ORCID 拼写复核（Zhenpo Wang / Zhengpo Wang）合法保留，repair 不得误撤！
    let valid_spell = apply::Decision {
        case_id: None,
        actor: None,
        source: "ai",
        label: "Zhenpo Wang / Zhengpo Wang",
        answer: &Answer::default(),
    };
    apply::apply_merge_tx_with_run(
        &mut tx,
        &valid_spell,
        s_ids[5],
        s_ids[6],
        None,
        apply::MergeFlags {
            allow_overlap: false,
            allow_multi_orcid: false,
            allow_orcid_review: true,
        },
    )
    .await
    .unwrap();
    // 塞入一个空 P3 桶和一个污染键
    sqlx::raw_sql(
        "INSERT INTO scholar_name_keys(scholar_id,name_key,key_kind,source_kind)
         VALUES (1,'full:zhang|jing','canonical','human'),(1,'initial:zhang|j','initial','human')
         ON CONFLICT DO NOTHING;
         INSERT INTO governance_dirty_buckets(organization_id,name_key,reason,priority_tier)
         VALUES (1,'initial:huang|h','scholar',3) ON CONFLICT DO NOTHING;",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let dry = super::repair::run_repair(&pool, false).await.unwrap();
    assert_eq!(dry.bad_seed_merges, 1);
    assert_eq!(dry.collateral_decisions, 1);
    assert_eq!(dry.total_to_undo, 2);

    let applied = super::repair::run_repair(&pool, true).await.unwrap();
    assert_eq!(applied.undone_ok, 2);
    assert_eq!(applied.undone_blocked, 0);
    let restored_ok: bool = sqlx::query_scalar(
        "SELECT (SELECT publication_status='published' FROM scholars WHERE id=4)
         AND (SELECT publication_status='published' FROM scholars WHERE id=2)
         AND (SELECT publication_status='merged' AND merged_into_id=6 FROM scholars WHERE id=7)
         AND NOT EXISTS (SELECT 1 FROM scholar_name_keys WHERE scholar_id=1 AND name_key IN ('full:zhang|jing','initial:zhang|j'))
         AND NOT EXISTS (SELECT 1 FROM governance_dirty_buckets WHERE organization_id=1 AND name_key='initial:huang|h')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(restored_ok, "repair --apply 必须倒序无损还原误并并清除脏键与空 P3 桶");
}

#[tokio::test]
async fn cost_reduction_gates_stable_sig_auto_merge_and_multi_orcid_batching() {
    // 1. 论文无合作者门槛提升至 0.50：0.45 跳过 LLM，0.55 正常送 LLM。
    let mut b_paper = block();
    b_paper.people.truncate(1);
    b_paper.credits.push(Credit {
        id: 50,
        work: 5,
        name: "王超".into(),
        orgs: [1].into(),
        ..Default::default()
    });
    let m_low = Probe {
        choice: 0,
        vectors: HashMap::from([(1, vec![1., 0.]), (5, vec![0.45, 0.893])]),
        ..Default::default()
    };
    b_paper.solve(&m_low, &settings()).await.unwrap();
    assert!(
        m_low.requests.lock().unwrap().is_empty(),
        "0 合作者论文在 sim=0.45 (<0.50) 时应直接跳过 LLM"
    );
    let m_ok = Probe {
        choice: 0,
        vectors: HashMap::from([(1, vec![1., 0.]), (5, vec![0.55, 0.835])]),
        ..Default::default()
    };
    b_paper.solve(&m_ok, &settings()).await.unwrap();
    assert_eq!(m_ok.requests.lock().unwrap().len(), 1);

    // 2. 放宽后的学者合并 0-LLM 规则：
    //    (a) 无竞争时 shared=2 且 sim=0.55 走规则直通（0 LLM）；
    //    (b) 无竞争时 shared=1、双边 >=2 篇且 sim=0.75 走规则直通（0 LLM）；
    //    (c) 存在第三位竞争学者（shared>=1 且 sim>=0.50）时转交 LLM 裁决。
    let mut b_auto2 = block();
    b_auto2.people[0].team.confirmed = [101, 102].into();
    b_auto2.people[1].team.confirmed = [101, 102].into();
    let m_a2 = Probe {
        choice: 0,
        vectors: HashMap::from([(1, vec![1., 0.]), (2, vec![0.55, 0.835])]),
        ..Default::default()
    };
    let p_a2 = b_auto2.solve(&m_a2, &settings()).await.unwrap();
    assert_eq!(p_a2.pairs.len(), 1);
    assert!(p_a2.pairs[0].answer.model.is_none());
    assert!(m_a2.requests.lock().unwrap().is_empty());

    let mut b_auto1 = block();
    b_auto1.people[0].works = [1, 3].into();
    b_auto1.people[1].works = [2, 4].into();
    b_auto1.people[0].team.confirmed = [101].into();
    b_auto1.people[1].team.confirmed = [101].into();
    let v_a1 = HashMap::from([
        (1, vec![1., 0.]),
        (3, vec![1., 0.]),
        (2, vec![0.75, 0.6614]),
        (4, vec![0.75, 0.6614]),
    ]);
    let m_a1 = Probe {
        choice: 0,
        vectors: v_a1.clone(),
        ..Default::default()
    };
    let p_a1 = b_auto1.solve(&m_a1, &settings()).await.unwrap();
    assert_eq!(p_a1.pairs.len(), 1);
    assert!(p_a1.pairs[0].answer.model.is_none());
    assert!(m_a1.requests.lock().unwrap().is_empty());

    // 加入第 3 位共享 1 位合作者且 sim=0.55 的竞争学者 -> 必须阻断自动合并，转交 LLM。
    let mut s3 = scholar(3, "王超");
    s3.works = [5].into();
    s3.team.confirmed = [101].into();
    b_auto1.people.push(s3);
    let mut v_comp = v_a1;
    v_comp.insert(5, vec![0.55, 0.835]);
    let m_comp = Probe {
        choice: 0,
        vectors: v_comp,
        ..Default::default()
    };
    let p_comp = b_auto1.solve(&m_comp, &settings()).await.unwrap();
    assert!(p_comp.pairs.is_empty());
    assert!(!m_comp.requests.lock().unwrap().is_empty());

    // 3. multi_orcid 收紧与同主档案批量打包：
    //    (a) 0 确认合作者即使有 3 位原始合作者与高相似度也跳过（0 LLM）；
    //    (b) 1 确认 + 3 原始合作者且 sim=0.65 允许进入复核；
    //    (c) 同主档案 2 个不同 ORCID 候选在 supports_batch=true 时合并为 1 次 judge_merge_batch 调用。
    let mut b_mo = block();
    b_mo.people = vec![
        scholar(1, "Weichao Zhang"),
        scholar(2, "Weichao Zhang"),
        scholar(3, "Weichao Zhang"),
    ];
    b_mo.key = parse_name("Weichao Zhang").canonical_key;
    b_mo.people[0].orcid = Some("0000-0002-6682-6601".into());
    b_mo.people[0].works = [1, 4, 5].into();
    b_mo.people[1].orcid = Some("0000-0002-7570-5764".into());
    b_mo.people[1].works = [2].into();
    b_mo.people[2].orcid = Some("0000-0003-4994-1779".into());
    b_mo.people[2].works = [3].into();
    for s in &mut b_mo.people {
        for raw_name in ["张三", "李四", "赵六"] {
            s.team.add_raw(raw_name);
        }
    }
    let vecs_mo: Vectors = (1..=5).map(|id| (id, vec![1., 0.])).collect();
    let m_no_conf = Probe {
        choice: 1,
        confidence: Some(0.95),
        vectors: vecs_mo.clone(),
        ..Default::default()
    };
    let p_no_conf = b_mo.solve(&m_no_conf, &settings()).await.unwrap();
    assert!(p_no_conf.pairs.is_empty());
    assert!(m_no_conf.requests.lock().unwrap().is_empty());

    // 加上 1 位确认合作者、sim=0.66（配合 3 位原始合作者 >= 0.65），使用支持批量的模型打包为 1 次请求完成 2 对合并。
    for s in &mut b_mo.people {
        s.team.confirmed.insert(101);
    }
    let mut vecs_batch: Vectors = [1, 4, 5].into_iter().map(|id| (id, vec![1., 0.])).collect();
    vecs_batch.insert(2, vec![0.66, 0.751]);
    vecs_batch.insert(3, vec![0.66, 0.751]);
    struct MultiOrcidBatchProbe {
        vectors: Vectors,
        merge_batch_calls: std::sync::Mutex<usize>,
        single_calls: std::sync::Mutex<usize>,
    }
    #[async_trait::async_trait]
    impl Models for MultiOrcidBatchProbe {
        type Error = share_core::AppError;
        fn supports_batch(&self) -> bool {
            true
        }
        async fn embed(&self, _: &HashMap<i64, String>) -> Result<Vectors, Self::Error> {
            Ok(self.vectors.clone())
        }
        async fn judge(&self, _: &str, _: Value, _: &LlmOptions) -> Result<Answer, Self::Error> {
            *self.single_calls.lock().unwrap() += 1;
            Ok(Answer::default())
        }
        async fn judge_merge_batch(
            &self,
            _: &str,
            _: Value,
            pairs: Vec<MergeBatchItem>,
            _: &LlmOptions,
        ) -> Result<HashMap<usize, Answer>, Self::Error> {
            *self.merge_batch_calls.lock().unwrap() += 1;
            Ok(pairs
                .into_iter()
                .map(|p| {
                    (
                        p.id,
                        Answer {
                            choice: 1,
                            confidence: 0.94,
                            reason: "多ORCID同团队分身".into(),
                            model: Some("test-flash".into()),
                            prompt_tokens: 100,
                            completion_tokens: 20,
                        },
                    )
                })
                .collect())
        }
    }
    let mb = MultiOrcidBatchProbe {
        vectors: vecs_batch,
        merge_batch_calls: std::sync::Mutex::new(0),
        single_calls: std::sync::Mutex::new(0),
    };
    let p_batched = b_mo.solve(&mb, &settings()).await.unwrap();
    assert_eq!(p_batched.pairs.len(), 2);
    assert!(p_batched.pairs.iter().all(|p| p.survivor == 1 && p.allow_multi_orcid));
    assert_eq!(*mb.merge_batch_calls.lock().unwrap(), 1);
    assert_eq!(*mb.single_calls.lock().unwrap(), 0);
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn release_owned_leases_clears_only_current_worker_without_burning_attempts() {
    let pool = governance_pool().await;
    sqlx::raw_sql(
        "INSERT INTO organizations(canonical_name,normalized_name) VALUES ('甲大学','甲大学');
         INSERT INTO governance_dirty_buckets(organization_id,name_key,reason,priority_tier)
         VALUES (1,'full:wang|one','ingest',1),(1,'full:wang|two','ingest',1);
         UPDATE governance_dirty_buckets
         SET lease_owner='w-other-worker:lease-1', lease_until=now()+interval '90 seconds', claimed_version=1
         WHERE name_key='full:wang|two';",
    )
    .execute(&pool)
    .await
    .unwrap();

    // 1. 本进程领取第一个桶，其 lease_owner 须带本进程前缀且 TTL <= 95 秒。
    let claimed = runner::claim_for_test(&pool).await.unwrap();
    assert_eq!(claimed.len(), 1);
    let prefix = runner::worker_lease_prefix_for_test();
    assert!(
        claimed[0].1.starts_with(&format!("{prefix}:")),
        "lease_owner 应携带进程级前缀以便停机精确归还"
    );
    let ttl_secs: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM (lease_until - now()))::double precision
         FROM governance_dirty_buckets WHERE id=$1",
    )
    .bind(claimed[0].0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(ttl_secs > 60.0 && ttl_secs <= 95.0, "租约 TTL 应为 90 秒左右，实际 {ttl_secs}");

    // 2. 停机按本进程前缀归还租约：仅清本进程桶（attempts 保持 0），不误伤其他 worker 租约。
    let released = runner::release_leases_with_prefix_for_test(&pool, prefix)
        .await
        .unwrap();
    assert_eq!(released, 1);

    let (mine_leased, mine_attempts, other_leased): (bool, i32, bool) = sqlx::query_as(
        "SELECT
           (SELECT lease_until IS NOT NULL FROM governance_dirty_buckets WHERE name_key='full:wang|one'),
           (SELECT attempts FROM governance_dirty_buckets WHERE name_key='full:wang|one'),
           (SELECT lease_owner='w-other-worker:lease-1' AND lease_until IS NOT NULL FROM governance_dirty_buckets WHERE name_key='full:wang|two')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!mine_leased);
    assert_eq!(mine_attempts, 0);
    assert!(other_leased, "不得误释放其他 worker 的租约");

    // 3. 释放后立刻就能被重新领取（0 秒等待）。
    let reclaimed = runner::claim_for_test(&pool).await.unwrap();
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].0, claimed[0].0);
}

#[tokio::test]
async fn bilingual_han_conflict_prevents_same_scholar_collision_in_bucket() {
    assert_eq!(
        name_key::extracted_han_name("Kaiyue 凯玥 WU 吴").as_deref(),
        Some("吴凯玥")
    );
    assert_eq!(
        name_key::extracted_han_name("Kai-Yue 凯玥 Wu 吴").as_deref(),
        Some("吴凯玥")
    );

    // 复现线上清华 full:wu|kaiyue：同一英文学者 Kaiyue Wu 同时和“吴恺悦”及中英混排“Kaiyue 凯玥 WU 吴”共享合作者，
    // 规划层必须识别混排汉字“吴凯玥”与“吴恺悦”互斥，不得把二者同时归属到同一学者。
    let mut s1 = scholar(1, "Kaiyue Wu");
    s1.orcid = Some("0009-0007-2883-7952".into());
    s1.works = [1].into();
    s1.team.confirmed = [101, 102, 201, 202].into();
    let mut s2 = scholar(2, "Kaiyue Wu");
    s2.orcid = Some("0009-0002-5699-7324".into());
    s2.works = [2].into();
    s2.team.confirmed = [201, 202].into();
    let mut b = Block {
        org: Some(1),
        key: parse_name("Kaiyue Wu").canonical_key,
        people: vec![s1, s2],
        works: (1..=4)
            .map(|id| (id, Work { id, kind: "paper".into(), ..Default::default() }))
            .collect(),
        credits: vec![
            Credit {
                id: 10,
                work: 3,
                name: "吴恺悦".into(),
                orgs: [1].into(),
                team: Team {
                    confirmed: [101, 102].into(),
            ..Default::default()
                },
                ..Default::default()
            },
            Credit {
                id: 11,
                work: 4,
                name: "Kaiyue 凯玥 WU 吴".into(),
                orgs: [1].into(),
                team: Team {
                    confirmed: [201, 202].into(),
            ..Default::default()
                },
                ..Default::default()
            },
        ],
    };
    let vectors: Vectors = (1..=4).map(|id| (id, vec![1., 0.])).collect();
    let m = Probe {
        vectors,
        ..Default::default()
    };
    let plan = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(plan.links.len(), 2);
    assert_eq!(plan.links[0].target, Some(b.people[0].public_id));
    assert_eq!(
        plan.links[1].target,
        Some(b.people[1].public_id),
        "中英混排吴凯玥应识别与吴恺悦互斥，自动避开学者1并归属到学者2"
    );

    // 若桶内仅有学者1，则第二条必须拦截留空（不再强行双归属导致落库回滚）。
    b.people.truncate(1);
    let plan_single = b.solve(&m, &settings()).await.unwrap();
    assert_eq!(plan_single.links[0].target, Some(b.people[0].public_id));
    assert_eq!(plan_single.links[1].target, None);
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn bilingual_confirmed_name_blocks_conflicting_han_promotion_and_commits_cleanly() {
    let pool = governance_pool().await;
    sqlx::raw_sql(
        "INSERT INTO organizations(canonical_name,normalized_name) VALUES ('清华大学','清华大学');
         INSERT INTO scholars(name,normalized_name,orcid,publication_status) VALUES
           ('Kaiyue Wu','kaiyue wu','0009-0007-2883-7952','published'),
           ('Kaiyue Wu','kaiyue wu','0009-0002-5699-7324','published'),
           ('合作甲','合作甲',NULL,'published'),
           ('合作乙','合作乙',NULL,'published'),
           ('合作丙','合作丙',NULL,'published'),
           ('合作丁','合作丁',NULL,'published');
         INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES
           ('paper','历史论文甲','历史论文甲','published'),
           ('paper','历史论文乙','历史论文乙','published'),
           ('patent','待归属专利吴恺悦','待归属专利吴恺悦','published'),
           ('paper','待归属论文吴凯玥','待归属论文吴凯玥','published');
         -- 学者1已有中英混排已确认署名 Kai-Yue 凯玥 Wu 吴，且与合作甲乙丙丁均有共著；学者2与合作丙丁共著
         INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status) VALUES
           (1,1,'Kai-Yue 凯玥 Wu 吴','author',1,'confirmed'),
           (1,3,'合作甲','author',1,'confirmed'),
           (1,4,'合作乙','author',1,'confirmed'),
           (1,5,'合作丙','author',1,'confirmed'),
           (1,6,'合作丁','author',1,'confirmed'),
           (2,2,'Kaiyue Wu','author',1,'confirmed'),
           (2,5,'合作丙','author',1,'confirmed'),
           (2,6,'合作丁','author',1,'confirmed'),
           (3,3,'合作甲','inventor',1,'confirmed'),
           (3,4,'合作乙','inventor',1,'confirmed'),
           (4,5,'合作丙','author',1,'confirmed'),
           (4,6,'合作丁','author',1,'confirmed');
         INSERT INTO contributions(achievement_id,raw_name,role_code,affiliation_org_id) VALUES
           (3,'吴恺悦','inventor',1),
           (4,'Kaiyue 凯玥 WU 吴','author',1);",
    )
    .execute(&pool)
    .await
    .unwrap();

    indexer::backfill_governance_index(&pool).await.unwrap();
    // 1:1 复现线上 #899649：LLM 先确认学者1与学者2为多 ORCID 同人合并（合并时将学者1主名提升为“吴凯玥”），
    // 同桶内“Kaiyue 凯玥 WU 吴”干净归属至“吴凯玥”，“吴恺悦”被规划层提前识别与“吴凯玥”汉字冲突而不尝试强塞，
    // 整个事务一次成功提交且脏桶清零。
    struct MultiOrcidAllowProbe {
        vectors: Vectors,
    }
    #[async_trait::async_trait]
    impl Models for MultiOrcidAllowProbe {
        type Error = share_core::AppError;
        async fn embed(&self, _: &HashMap<i64, String>) -> Result<Vectors, Self::Error> {
            Ok(self.vectors.clone())
        }
        async fn judge(&self, _: &str, _: Value, _: &LlmOptions) -> Result<Answer, Self::Error> {
            Ok(Answer {
                choice: 1,
                confidence: 0.95,
                reason: "多ORCID合作者高度重合".into(),
                model: Some("test-flash".into()),
                prompt_tokens: 100,
                completion_tokens: 20,
            })
        }
    }
    let m = MultiOrcidAllowProbe {
        vectors: HashMap::from([
            (1, vec![1., 0.]),
            (2, vec![1., 0.]),
            (3, vec![1., 0.]),
            (4, vec![1., 0.]),
        ]),
    };
    runner::run_fixture(&pool, &m).await.unwrap();

    let (dirty_left, s1_name, s2_status, kaiyue_han_linked, kaiyue_bilingual_scholar): (
        i64,
        String,
        String,
        bool,
        Option<i64>,
    ) = sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM governance_dirty_buckets),
           (SELECT name FROM scholars WHERE id=1),
           (SELECT publication_status FROM scholars WHERE id=2),
           (SELECT scholar_id IS NOT NULL FROM contributions WHERE raw_name='吴恺悦'),
           (SELECT scholar_id FROM contributions WHERE raw_name='Kaiyue 凯玥 WU 吴')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dirty_left, 0, "多 ORCID 合并提升中文名与同桶异字署名共存时必须一次干净提交");
    assert_eq!(s1_name, "吴凯玥", "学者1已含唯一确认中文名吴凯玥，合并后应提升为吴凯玥");
    assert_eq!(s2_status, "merged");
    assert!(!kaiyue_han_linked, "吴恺悦与已确认中文名吴凯玥互斥，不得被归属到吴凯玥名下");
    assert_eq!(
        kaiyue_bilingual_scholar,
        Some(1),
        "中英混排吴凯玥应干净归属至合并后的吴凯玥学者"
    );
}

#[tokio::test]
#[ignore = "需要已应用 0009 的独立 PostgreSQL 测试库"]
async fn polluted_mapping_override_and_same_orcid_ai_review_db_lifecycle() {
    let pool = governance_pool().await;
    sqlx::raw_sql(
        "INSERT INTO organizations(canonical_name,normalized_name) VALUES ('清华大学','清华大学');
         INSERT INTO scholars(name,normalized_name,orcid,publication_status) VALUES
           ('王琳琳','王琳琳','0000-0002-2033-9277','published'),
           ('Liang Wang','liang wang','0000-0002-5897-4401','published'),
           ('Minlei Zhang','minlei zhang','0000-0001-5842-9107','published'),
           ('Josep Peñuelas','josep penuelas','0000-0002-7215-0150','published'),
           ('Alim Ruzi','alim ruzi','0000-0002-2962-3282','published');
         WITH ds AS (
           INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,entrypoints,allowed_hosts,use_basis,mapping_version,status)
           VALUES ('openalex_polluted_test','OpenAlex','api',ARRAY['paper'],ARRAY['https://api.openalex.org/works'],ARRAY['api.openalex.org'],'public','v1','enabled')
           ON CONFLICT (source_code) DO UPDATE SET name=EXCLUDED.name
           RETURNING id
         )
         INSERT INTO scholar_source_mappings(scholar_id,source_id,external_author_key,status)
         SELECT s_id, ds.id, ext_key, 'active'
         FROM ds, (VALUES
           (1::bigint, 'https://openalex.org/A_POLLUTED_1'),
           (1::bigint, 'https://openalex.org/A_POLLUTED_2'),
           (3::bigint, 'https://openalex.org/A_MINLEI'),
           (4::bigint, 'https://openalex.org/A_JOSEP'),
           (5::bigint, 'https://openalex.org/A_ALIM')
         ) AS v(s_id, ext_key);
         INSERT INTO achievements(type,title,normalized_title,publication_status) VALUES
           ('paper','历史论文甲','历史论文甲','published'),
           ('paper','历史论文乙','历史论文乙','published'),
           ('paper','历史论文丙','历史论文丙','published'),
           ('paper','待归属污染映射有真主','待归属污染映射有真主','published'),
           ('paper','待归属污染映射无真主','待归属污染映射无真主','published'),
           ('paper','待归属同ORCID异名','待归属同ORCID异名','published'),
           ('paper','历史污染observed论文','历史污染observed论文','published'),
           ('paper','待归属HTML实体姓名','待归属HTML实体姓名','published'),
           ('paper','待归属AI不确定留痕','待归属AI不确定留痕','published');
         INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,affiliation_org_id,status,evidence) VALUES
           (1,1,'王琳琳','author',1,'confirmed','[]'::jsonb),
           (7,1,'王琳琳','author',1,'confirmed',jsonb_build_array(jsonb_build_object('orcid','0000-0002-5897-4401'))),
           (2,2,'Liang Wang','author',1,'confirmed','[]'::jsonb),
           (3,3,'Minlei Zhang','author',1,'confirmed','[]'::jsonb);
         INSERT INTO contributions(achievement_id,raw_name,role_code,affiliation_org_id,source_author_key,evidence) VALUES
           (4,'Liang Wang','author',1,'https://openalex.org/A_POLLUTED_1',jsonb_build_array(jsonb_build_object('orcid','0000-0002-5897-4401'))),
           (5,'Lu Wang','author',1,'https://openalex.org/A_POLLUTED_2',jsonb_build_array(jsonb_build_object('orcid','0000-0002-9999-8888'))),
           (6,'Min Zhang','author',1,'https://openalex.org/A_MINLEI',jsonb_build_array(jsonb_build_object('orcid','0000-0001-5842-9107'))),
           (8,'Josep Pe&ntilde;uelas','author',1,'https://openalex.org/A_JOSEP',jsonb_build_array(jsonb_build_object('orcid','0000-0002-7215-0150'))),
           (9,'Alim $StringUtils.gbEncoding($!{author.mingCn}) Ruzi 阿里木&middot;肉孜','author',1,'https://openalex.org/A_ALIM',jsonb_build_array(jsonb_build_object('orcid','0000-0002-2962-3282')));",
    )
    .execute(&pool)
    .await
    .unwrap();

    // 预埋一条历史 needs_human_review 案件给无真主署名（id=5），验证重跑后会被降级清出人工队列。
    sqlx::raw_sql(
        "WITH c AS (SELECT id, public_id, version FROM contributions WHERE achievement_id=5),
              ins AS (
                INSERT INTO governance_cases(case_kind,case_key,organization_id,name_key,display_label,state,waiting_reason,candidate_count,candidate_payload)
                SELECT 'contribution_micro_cluster','cluster:'||c.id,1,'full:wang|lu','Lu Wang','needs_human_review','identity_guardrail',1,'{}'::jsonb FROM c
                RETURNING id
              )
         INSERT INTO governance_case_members(case_id,member_kind,member_id,member_public_id)
         SELECT ins.id,'contribution',c.id,c.public_id FROM ins, c;",
    )
    .execute(&pool)
    .await
    .unwrap();

    indexer::backfill_governance_index(&pool).await.unwrap();
    struct SelectiveProbe {
        vectors: Vectors,
    }
    #[async_trait::async_trait]
    impl Models for SelectiveProbe {
        type Error = share_core::AppError;
        async fn embed(&self, _: &HashMap<i64, String>) -> Result<Vectors, Self::Error> {
            Ok(self.vectors.clone())
        }
        async fn judge(&self, _: &str, data: Value, _: &LlmOptions) -> Result<Answer, Self::Error> {
            let subj = data["subject"]["name"].as_str().unwrap_or("");
            if subj.contains("Alim") {
                return Ok(Answer {
                    choice: 0,
                    confidence: 0.52,
                    reason: "双语音译但缺合作者佐证".into(),
                    model: Some("test-flash".into()),
                    prompt_tokens: 110,
                    completion_tokens: 18,
                });
            }
            Ok(Answer {
                choice: 1,
                confidence: 0.94,
                reason: "同ORCID且领域吻合，系单字缩写".into(),
                model: Some("test-flash".into()),
                prompt_tokens: 120,
                completion_tokens: 20,
            })
        }
    }
    let m = SelectiveProbe {
        vectors: (1..=9).map(|id| (id, vec![1., 0.])).collect(),
    };
    // 测试库默认 max_concurrency=4，本用例共 5 个脏桶，连续跑两轮确保全部出队完毕。
    runner::run_fixture(&pool, &m).await.unwrap();
    runner::run_fixture(&pool, &m).await.unwrap();

    #[derive(sqlx::FromRow)]
    struct LifecycleOutcome {
        liang_scholar: Option<i64>,
        lu_state: String,
        min_scholar: Option<i64>,
        minlei_aliases: Vec<String>,
        minlei_polluted_key: i64,
        josep_scholar: Option<i64>,
        alim_review_reason: Option<String>,
        human_left: i64,
    }
    let out: LifecycleOutcome = sqlx::query_as(
        "SELECT
           (SELECT scholar_id FROM contributions WHERE achievement_id=4) AS liang_scholar,
           (SELECT state FROM governance_cases WHERE name_key='full:wang|lu') AS lu_state,
           (SELECT scholar_id FROM contributions WHERE achievement_id=6) AS min_scholar,
           (SELECT aliases FROM scholars WHERE id=3) AS minlei_aliases,
           (SELECT count(*) FROM scholar_name_keys WHERE scholar_id=3 AND name_key='full:zhang|min') AS minlei_polluted_key,
           (SELECT scholar_id FROM contributions WHERE achievement_id=8) AS josep_scholar,
           (SELECT candidate_payload->'ai_review'->>'reason' FROM governance_cases WHERE state='needs_human_review' LIMIT 1) AS alim_review_reason,
           (SELECT count(*) FROM governance_cases WHERE state='needs_human_review') AS human_left",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        out.liang_scholar,
        Some(2),
        "即便王琳琳历史 observed 混入了 Liang Wang 的 ORCID，权威主 ORCID 冲突仍应放行改挂真主学者2"
    );
    assert_eq!(
        out.lu_state, "awaiting_evidence",
        "无兼容候选的污染映射历史人工单应自动降级清出人工队列"
    );
    assert_eq!(
        out.min_scholar,
        Some(3),
        "同 ORCID 异名 Min Zhang 经高置信 AI 复核应成功归属至 Minlei Zhang"
    );
    assert!(
        !out.minlei_aliases.iter().any(|a| a == "Min Zhang"),
        "同 ORCID 缩写复核放行不得污染学者别名"
    );
    assert_eq!(
        out.minlei_polluted_key, 0,
        "同 ORCID 缩写复核放行不得污染 scholar_name_keys"
    );
    assert_eq!(
        out.josep_scholar,
        Some(4),
        "HTML 实体姓名 Josep Pe&ntilde;uelas 应零 LLM 直接归属至 Josep Peñuelas"
    );
    assert_eq!(
        out.alim_review_reason.as_deref(),
        Some("双语音译但缺合作者佐证"),
        "AI 不确定转人工案件应在 candidate_payload.ai_review 中留存复核理由"
    );
    assert_eq!(out.human_left, 1, "仅 Alim 不确定样本应保留人工审核队列");
}
