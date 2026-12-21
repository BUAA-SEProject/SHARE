use super::*;
use crate::envelope::{archive, parse_line};
use serde_json::{Value, json};
use std::collections::HashSet;

fn sample(source: &str, id: &str, fields: Value) -> SourceRecord {
    let input = json!({
        "kind":"award", "source":source, "source_record_id":id,
        "source_url":"https://example.org/list","title":"  Ａ　 study  ",
        "source_fields":fields
    });
    parse_line(input.to_string().as_bytes()).unwrap()
}

fn local(sequence: &str) -> SourceRecord {
    sample(
        "file",
        "external",
        json!({
            "award_system":"示范奖","award_year":"2025","category":"工程奖",
            "grade":"一等奖","local_sequence":sequence,"release_status":"official"
        }),
    )
}

#[test]
fn archive_keeps_all_external_ids_and_only_project_awards() {
    let (mut most, mut cie, mut merged, mut excluded) = (0, 0, 0, 0);
    let (mut people, mut units) = (0, 0);
    let mut ids = HashSet::new();
    for record in archive().unwrap() {
        let row = record.unwrap();
        if row.kind != AchievementType::Award {
            continue;
        }
        let result = clean_award(&row, 2026);
        if row.source == "nobel" {
            assert!(matches!(result, Err(AwardError::OutOfScope)));
            excluded += 1;
            continue;
        }
        let award = result.unwrap();
        assert!(award.can_publish());
        assert!(award.source_record_key == row.source_record_id);
        assert!(ids.insert(award.primary_identifier.unwrap()));
        assert_eq!(award.data_scope, DataScope::Real);
        assert_eq!(award.release_status, "official");
        assert_eq!(award.announcement_date, SourceDate::Unknown);
        match row.source.as_str() {
            "most_award" => {
                most += 1;
                assert_eq!(award.award_year, Some(2023));
                assert!(award.official_entry_id.as_deref() == row.fields["project_code"].as_str());
                assert!(award.local_sequence.is_none() && award.grade.is_none());
                assert_eq!(award.identifier_type, "official");
            }
            "cie_award" => {
                cie += 1;
                assert_eq!(award.award_year, Some(2025));
                assert_eq!(award.identifier_type, "local");
                assert!(award.official_entry_id.is_none());
                assert!(award.local_sequence.as_deref() == row.source_record_id.rsplit(':').next());
                if award.category == "自然科学奖" {
                    merged += 1;
                    assert!(award.persons_raw.as_deref() == row.fields["persons_raw"].as_str());
                    assert!(award.recipients.is_empty());
                    assert!(award.completing_organizations.is_empty());
                }
            }
            _ => panic!("unexpected archive award source"),
        }
        people += award.recipients.len();
        units += award.completing_organizations.len();
    }
    assert_eq!(
        (most, cie, merged, excluded, ids.len()),
        (108, 169, 24, 10, 277)
    );
    assert_eq!((people, units), (2216, 1126));
}

#[test]
fn personal_awards_are_out_of_scope_before_identity_validation() {
    for category in ["创新成就奖（个人）", "青年科学家奖"] {
        let mut row = sample("cie_award", "x", json!({"award_category":category}));
        assert!(matches!(
            clean_award(&row, 2026),
            Err(AwardError::OutOfScope)
        ));
        row.source_fields
            .insert("personal_award".into(), json!(true));
        assert!(matches!(
            clean_award(&row, 2026),
            Err(AwardError::OutOfScope)
        ));
    }
    let mut row = local("3");
    row.source_fields
        .insert("personal_award".into(), json!(true));
    assert!(matches!(
        clean_award(&row, 2026),
        Err(AwardError::OutOfScope)
    ));
}

#[test]
fn merged_or_ambiguous_person_columns_cannot_supply_organizations() {
    let raw = "  示例甲（单位甲，单位乙），示例乙（单位丙）  ";
    let row = sample(
        "cie_award",
        "2025:自然科学奖:一等奖:3",
        json!({
            "award_year":2025,"award_category":"自然科学奖","grade":"一等奖",
            "persons_raw":raw,"persons":["示例甲"],"nominator":"提名机构",
            "status":"正式授奖"
        }),
    );
    let merged = clean_award(&row, 2026).unwrap();
    assert_eq!(merged.persons_raw.as_deref(), Some(raw));
    assert!(merged.recipients.is_empty() && merged.completing_organizations.is_empty());
    let mut row = local("03");
    row.source_fields.insert("persons_raw".into(), json!(raw));
    row.source_fields.insert("issuer".into(), json!("颁奖机构"));
    row.source_fields
        .insert("nominator".into(), json!("提名机构"));
    assert!(
        clean_award(&row, 2026)
            .unwrap()
            .completing_organizations
            .is_empty()
    );
    row.source_fields.insert(
        "organizations_raw".into(),
        json!("机构甲（分部，实验室），机构乙"),
    );
    let award = clean_award(&row, 2026).unwrap();
    assert_eq!(
        award.completing_organizations,
        ["机构甲(分部,实验室)", "机构乙"]
    );
}

#[test]
fn explicit_columns_and_original_year_survive_normalization() {
    let mut row = sample(
        "file",
        "f",
        json!({
            "award_system":"示范奖","award_year":2024,"category":"项目奖","grade":null,
            "official_entry_id":"00-01","identifier_type":"official","issuer":"颁奖机构",
            "announcement_date":"2025-03","announcement_date_precision":"month",
            "release_status":"official","recipients":["示例 甲","示例乙"],
            "completing_organizations":["某机构"],"vendor_note":true
        }),
    );
    row.data_scope = DataScope::Simulated;
    let award = clean_award(&row, 2026).unwrap();
    assert_eq!(award.award_year, Some(2024));
    assert_eq!(award.data_scope, DataScope::Simulated);
    assert_eq!(award.normalized_title, "A study");
    assert_eq!(award.announcement_date, SourceDate::Month(2025, 3));
    assert_eq!(award.official_entry_id.as_deref(), Some("00-01"));
    assert_eq!(award.recipients, ["示例 甲", "示例乙"]);
    assert_eq!(award.completing_organizations, ["某机构"]);
    assert!(award.can_publish());
}

#[test]
fn namespace_and_locator_are_required_for_local_identity() {
    let mut row = local("001");
    let local_id = clean_award(&row, 2026).unwrap().primary_identifier.unwrap();
    row.source_fields.remove("grade");
    let incomplete = clean_award(&row, 2026).unwrap();
    assert!(incomplete.primary_identifier.is_none() && !incomplete.can_publish());
    row.source_fields.remove("local_sequence");
    let unknown = clean_award(&row, 2026).unwrap();
    assert_eq!(unknown.identifier_type, "unknown");
    assert!(unknown.primary_identifier.is_none() && !unknown.can_publish());
    row.source_fields
        .insert("official_entry_id".into(), json!("001"));
    let official = clean_award(&row, 2026).unwrap();
    assert_ne!(official.primary_identifier.as_ref().unwrap(), &local_id);
    assert!(official.can_publish());
}

#[test]
fn release_stage_and_untrusted_dates_fail_closed() {
    for (input, expected) in [
        ("提名", "nominated"),
        ("受理", "accepted"),
        ("公示", "publicized"),
        ("拟授奖", "unknown"),
        ("unknown", "unknown"),
    ] {
        let mut row = local("1");
        row.source_fields
            .insert("release_status".into(), json!(input));
        let award = clean_award(&row, 2026).unwrap();
        assert_eq!(award.release_status, expected);
        assert!(!award.can_publish());
    }
    for (field, value) in [
        ("award_year", json!(2027)),
        ("announcement_date", json!("2027-02")),
        ("announcement_date", json!("2025-02-29")),
        ("announcement_date_precision", json!("day")),
    ] {
        let mut row = local("1");
        row.source_fields.insert(field.into(), value);
        assert!(!clean_award(&row, 2026).unwrap().can_publish());
    }
}

#[test]
fn inconsistent_aliases_shapes_and_registry_ids_are_not_silently_trusted() {
    for (field, value) in [
        ("award_category", json!("其他")),
        ("status", json!("提名")),
        ("award_year", json!(2024)),
        ("persons_raw", json!([])),
    ] {
        let mut row = local("1");
        row.fields.insert(field.into(), value);
        assert!(clean_award(&row, 2026).is_err());
    }
    let mut row = sample(
        "cie_award",
        "2025:科技进步奖:一等奖:5",
        json!({
            "award_year":2025,"grade":"一等奖","award_category":"科技进步奖",
            "local_sequence":"1","status":"正式授奖"
        }),
    );
    assert!(clean_award(&row, 2026).is_err());
    row.source_fields.remove("local_sequence");
    row.source_fields
        .insert("official_entry_id".into(), json!("5"));
    assert!(clean_award(&row, 2026).is_err());
    let row = sample(
        "most_award",
        "2023:国家科技进步奖:J-1",
        json!({
            "award_year":2023,"award_category":"国家科学技术进步奖","project_code":"J-2"
        }),
    );
    assert!(clean_award(&row, 2026).is_err());
}

#[test]
fn version_review_detects_reordering_and_slot_reuse_but_respects_namespaces() {
    let old = clean_award(&local("1"), 2026).unwrap();
    let mut update = local("1");
    update.source_url = Some("https://example.org/revised".into());
    update.title = "a, Study".into();
    assert!(
        !clean_award(&update, 2026)
            .unwrap()
            .requires_version_review(&old)
    );
    update.title = "另一项".into();
    assert!(
        clean_award(&update, 2026)
            .unwrap()
            .requires_version_review(&old)
    );
    let moved = local("2");
    assert!(
        clean_award(&moved, 2026)
            .unwrap()
            .requires_version_review(&old)
    );
    for (key, value) in [
        ("grade", json!("二等奖")),
        ("category", json!("其他奖")),
        ("award_year", json!(2024)),
        ("award_system", json!("其他体系")),
    ] {
        let mut unrelated = local("1");
        unrelated.title = "另一项".into();
        unrelated.source_fields.insert(key.into(), value);
        let next = clean_award(&unrelated, 2026).unwrap();
        assert_ne!(next.primary_identifier, old.primary_identifier);
        assert!(!next.requires_version_review(&old));
    }
}

#[test]
fn long_identifiers_remain_distinct_stable_and_storage_safe() {
    let mut row = local("1");
    row.source_fields
        .insert("award_system".into(), json!("体".repeat(300)));
    let first = clean_award(&row, 2026).unwrap().primary_identifier.unwrap();
    assert!(first.chars().count() <= 320);
    assert_eq!(
        clean_award(&row, 2026).unwrap().primary_identifier.unwrap(),
        first
    );
    row.source_fields
        .insert("local_sequence".into(), json!("2"));
    assert_ne!(
        clean_award(&row, 2026).unwrap().primary_identifier.unwrap(),
        first
    );
}

#[test]
fn absent_or_invalid_year_never_uses_an_announcement_year() {
    for year in [Value::Null, json!("20xx"), json!(999)] {
        let mut row = local("1");
        row.source_fields.insert("award_year".into(), year);
        row.source_fields
            .insert("announcement_date".into(), json!("2024-06-01"));
        let award = clean_award(&row, 2026).unwrap();
        assert!(award.award_year.is_none() && award.primary_identifier.is_none());
        assert!(award.needs_review && !award.can_publish());
    }
}

#[test]
fn a_whole_list_url_is_not_a_row_key_even_with_a_fragment() {
    let mut row = local("1");
    row.source_record_id = "https://example.org/list#page=4".into();
    assert!(matches!(clean_award(&row, 2026), Err(AwardError::Identity)));
}

#[test]
fn official_and_local_identifiers_are_opaque_and_may_not_be_relabelled() {
    let mut row = local("1");
    row.source_fields
        .insert("identifier_type".into(), json!("official"));
    assert!(matches!(clean_award(&row, 2026), Err(AwardError::Identity)));
    let mut official = sample(
        "file",
        "f",
        json!({
            "award_system":"示范奖","award_year":2024,"category":"项目奖",
            "official_entry_id":"Ａ  01","release_status":"official"
        }),
    );
    let full = clean_award(&official, 2026).unwrap();
    assert_eq!(full.official_entry_id.as_deref(), Some("Ａ  01"));
    official
        .source_fields
        .insert("official_entry_id".into(), json!("A 01"));
    assert_ne!(
        clean_award(&official, 2026).unwrap().primary_identifier,
        full.primary_identifier
    );
}

#[test]
fn file_fields_may_duplicate_a_status_with_its_registered_translation() {
    let mut row = local("1");
    row.fields.insert("status".into(), json!("正式授奖"));
    assert!(clean_award(&row, 2026).unwrap().can_publish());
    row.fields.insert("status".into(), json!("公示"));
    assert!(matches!(clean_award(&row, 2026), Err(AwardError::Identity)));
}

#[test]
fn typed_entries_and_award_scope_are_checked_before_publication() {
    let mut row = local("1");
    row.source_fields
        .insert("recipients".into(), json!([{"name":"示例","bogus":42}]));
    assert!(clean_award(&row, 2026).is_err());
    row.source_fields
        .insert("recipients".into(), json!([{"name":"示例"}]));
    assert_eq!(clean_award(&row, 2026).unwrap().recipients, ["示例"]);
    row.kind = AchievementType::Project;
    assert!(clean_award(&row, 2026).is_err());
    row.kind = AchievementType::Award;
    row.data_scope = DataScope::Mixed;
    assert!(clean_award(&row, 2026).is_err());
}

#[test]
fn official_number_and_title_changes_are_reviewed_in_the_previous_list() {
    let mut row = sample(
        "most_award",
        "2023:国家科技进步奖:J-1",
        json!({
            "award_year":2023,"award_category":"国家科学技术进步奖","project_code":"J-1",
            "status":"正式授奖"
        }),
    );
    let old = clean_award(&row, 2026).unwrap();
    row.source_record_id = "2023:国家科技进步奖:J-2".into();
    row.source_fields
        .insert("project_code".into(), json!("J-2"));
    assert!(
        clean_award(&row, 2026)
            .unwrap()
            .requires_version_review(&old)
    );
    row.data_scope = DataScope::Simulated;
    assert!(
        !clean_award(&row, 2026)
            .unwrap()
            .requires_version_review(&old)
    );
}

#[test]
fn valid_partial_and_exact_dates_do_not_invent_precision() {
    for (input, precision, expected) in [
        ("2024", "year", SourceDate::Year(2024)),
        ("2024-02-29", "month", SourceDate::Month(2024, 2)),
        (
            "2024-02-29",
            "day",
            SourceDate::Day(chrono::NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()),
        ),
        ("2024-02", "day", SourceDate::NeedsReview),
    ] {
        let mut row = local("1");
        row.source_fields
            .insert("announcement_date".into(), json!(input));
        row.source_fields
            .insert("announcement_date_precision".into(), json!(precision));
        assert_eq!(clean_award(&row, 2026).unwrap().announcement_date, expected);
    }
}

#[test]
fn internal_source_ids_are_preserved_up_to_500_characters() {
    let mut row = local("1");
    row.source_record_id = format!(" {} ", "号".repeat(498));
    assert_eq!(
        clean_award(&row, 2026).unwrap().source_record_key,
        row.source_record_id
    );
    row.source_record_id.push('a');
    assert!(matches!(clean_award(&row, 2026), Err(AwardError::Identity)));
}
