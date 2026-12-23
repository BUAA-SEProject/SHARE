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
