//! 历史批处理和人工复核的回归用例。
use super::super::{
    candidates::Card,
    profiles::{MultiDecision, MultiOutcome},
};
use serde_json::{Value, json};
use uuid::Uuid;
#[derive(Debug)]
pub(in crate::ai) struct Plan {
    pub action: &'static str,
    pub winner: Option<Uuid>,
    pub used_llm: bool,
    pub deterministic_verified: bool,
    pub reason: String,
    confidence: Option<f32>,
}

impl Plan {
    fn new(action: &'static str, reason: &str) -> Self {
        Self {
            action,
            winner: None,
            used_llm: false,
            deterministic_verified: false,
            reason: reason.into(),
            confidence: None,
        }
    }
    fn failed() -> Self {
        Self::new("failed", "模型未配置、请求超时或返回无效，整组可重试")
    }
    pub(in crate::ai) fn score(answers: &[(Uuid, Value)], pair: bool, min: f32) -> Self {
        let mut winners = vec![];
        let mut confidence = 1.0_f32;
        let mut ambiguous = false;
        let mut reasons = Vec::new();
        for (id, answer) in answers {
            let Some(score) = answer["confidence"]
                .as_i64()
                .filter(|v| (0..=100).contains(v))
            else {
                return Self::failed();
            };
            if answer["used_llm"] != true {
                return Self::failed();
            }
            confidence = confidence.min(score as f32 / 100.);
            match answer["verdict"].as_str() {
                Some("likely_same") => winners.push(*id),
                Some("different") => {}
                Some("uncertain") => ambiguous = true,
                _ => return Self::failed(),
            }
            if let Some(text) = answer["reasons"][0].as_str() {
                reasons.push(text);
            }
        }
        let (action, reason) = match winners.as_slice() {
            _ if ambiguous || confidence < min => ("manual_review", "证据不足或置信度低于阈值"),
            [_] if pair => ("merge", "两份学者资料匹配"),
            [_] => ("link", "仅一位学者匹配，其余候选均已排除"),
            [] => ("dismiss", "所有候选均不匹配，保留独立记录"),
            _ => ("manual_review", "多位学者同时匹配"),
        };
        let joined = reasons
            .into_iter()
            .take(2)
            .map(|s| s.trim().trim_end_matches(['。', '；', ';']))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("；");
        let full_reason = if joined.is_empty() {
            format!("{reason}。")
        } else {
            format!("{reason}：{joined}。")
        };
        Self {
            action,
            winner: if matches!(action, "merge" | "link") {
                winners.first().copied()
            } else {
                None
            },
            confidence: Some(confidence),
            used_llm: true,
            deterministic_verified: false,
            reason: full_reason.chars().take(300).collect(),
        }
    }

    pub(in crate::ai) fn from_multi(outcome: &MultiOutcome, min: f32) -> Self {
        if !outcome.used_llm && !outcome.deterministic_verified {
            return Self::failed();
        }
        let Some(conf) = outcome.confidence else {
            return Self::failed();
        };
        let (action, winner) = match outcome.decision {
            MultiDecision::Match if conf >= min && outcome.winner.is_some() => {
                ("link", outcome.winner)
            }
            MultiDecision::None if conf >= min => ("dismiss", None),
            _ => ("manual_review", None),
        };
        Self {
            action,
            winner,
            confidence: Some(conf),
            used_llm: outcome.used_llm,
            deterministic_verified: outcome.deterministic_verified,
            reason: outcome.summary.chars().take(300).collect(),
        }
    }
}

mod tests {
    use super::*;
    #[test]
    fn submitted_and_governance_cases_have_no_deterministic_resolution() {
        let mut card:Card=serde_json::from_value(json!({
            "organization_id":Uuid::new_v4(),"organization_name":"甲大学","raw_name":"甲",
            "credits":[],"candidates":[],"pair":false,
            "review":{"id":Uuid::new_v4(),"version":1,"case_type":"field_missing",
                "submitted":true,"quarantine_reason":"missing_title","source_record_ids":[Uuid::new_v4()],"candidates":[]}
        })).unwrap();
        for (kind, submitted, expected) in [
            ("field_missing", true, "manual_review"),
            ("identity_unknown", true, "manual_review"),
            ("governance", false, "manual_review"),
            ("possible_duplicate", false, "manual_review"),
            ("identifier_conflict", false, "manual_review"),
            ("field_missing", false, "resolve_case"),
        ] {
            let case = card.review.as_mut().unwrap();
            case.case_type = kind.into();
            case.submitted = submitted;
            assert_eq!(case.deterministic().is_some(), expected == "resolve_case");
        }
    }

    #[test]
    fn low_confidence_or_invalid_scores_cannot_be_applied() {
        for (score, expected) in [
            (89, "manual_review"),
            (90, "merge"),
            (101, "failed"),
            (-1, "failed"),
        ] {
            let answer = json!({"verdict":"likely_same","used_llm":true,"confidence":score});
            assert_eq!(
                Plan::score(&[(Uuid::new_v4(), answer)], true, 0.90).action,
                expected
            );
        }
    }

    #[test]
    fn requires_complete_group_and_unique_winner() {
        let answer = |verdict: &str, used: bool| {
            (
                Uuid::new_v4(),
                json!({"verdict":verdict,"used_llm":used,"confidence":95}),
            )
        };
        for (verdict, used, expected) in [
            ("different", false, "failed"),
            ("likely_same", true, "manual_review"),
            ("uncertain", true, "manual_review"),
            ("different", true, "link"),
        ] {
            let plan = Plan::score(
                &[answer("likely_same", true), answer(verdict, used)],
                false,
                0.90,
            );
            assert_eq!(plan.action, expected);
        }
        assert_eq!(
            Plan::score(
                &[answer("different", true), answer("likely_same", false)],
                false,
                0.90
            )
            .action,
            "failed"
        );
    }

    #[test]
    fn multi_selection_maps_to_link_dismiss_manual_or_failed() {
        use super::super::super::profiles::{
            MultiDecision, MultiSelection, validate_multi_selection,
        };
        let ids = [Uuid::from_u128(10), Uuid::from_u128(20)];
        let good = validate_multi_selection(
            MultiSelection {
                decision: MultiDecision::Match,
                matched_index: Some(2),
                finalist_indices: vec![],
                confidence: 95,
                summary: "唯一匹配 [2] Zhiqiang Chen，均聚焦静态 CT 重建。；".into(),
            },
            &ids,
        )
        .unwrap();
        let plan = Plan::from_multi(&good, 0.90);
        assert_eq!(plan.action, "link");
        assert_eq!(plan.winner, Some(ids[1]));
        assert_eq!(
            plan.reason,
            "唯一匹配 [2] Zhiqiang Chen，均聚焦静态 CT 重建。"
        );

        let none_high = validate_multi_selection(
            MultiSelection {
                decision: MultiDecision::None,
                matched_index: None,
                finalist_indices: vec![],
                confidence: 94,
                summary: "待归属成果为 OLED 材料，全部同名候选均在电力与城市计算领域".into(),
            },
            &ids,
        )
        .unwrap();
        assert_eq!(Plan::from_multi(&none_high, 0.90).action, "dismiss");
        assert_eq!(Plan::from_multi(&none_high, 0.95).action, "manual_review");

        assert!(
            validate_multi_selection(
                MultiSelection {
                    decision: MultiDecision::Match,
                    matched_index: Some(3),
                    finalist_indices: vec![],
                    confidence: 95,
                    summary: "越界".into(),
                },
                &ids,
            )
            .is_none()
        );
        assert!(
            validate_multi_selection(
                MultiSelection {
                    decision: MultiDecision::Uncertain,
                    matched_index: None,
                    finalist_indices: vec![1, 2],
                    confidence: 105,
                    summary: "越界分数".into(),
                },
                &ids,
            )
            .is_none()
        );

        use super::super::super::profiles::is_full_person_name;
        assert!(is_full_person_name("Feng Wu"));
        assert!(is_full_person_name("谭火彬"));
        assert!(!is_full_person_name("Y. Chen"));
        assert!(!is_full_person_name("J. L. Cai"));
        assert!(!is_full_person_name("Chen"));

        let det = MultiOutcome {
            used_llm: false,
            deterministic_verified: true,
            decision: MultiDecision::Match,
            winner: Some(ids[0]),
            confidence: Some(0.96),
            summary: "规则直通（0 Token）：唯一共享 3 位合作者。".into(),
        };
        let det_plan = Plan::from_multi(&det, 0.90);
        assert_eq!(det_plan.action, "link");
        assert!(det_plan.deterministic_verified);
        assert_eq!(det_plan.confidence, Some(0.96));
        assert!(!det_plan.used_llm);
    }
}
