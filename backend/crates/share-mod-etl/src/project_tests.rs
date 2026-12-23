use super::*;
use crate::envelope::{archive, parse_line};
use serde_json::json;
use std::collections::HashSet;

#[test]
fn conflicting_project_type_and_start_dates_do_not_silently_pass() {
    let r = sample(
        "file",
        "7",
        json!({"type":"paper","funder":"F","approval_number":"9"}),
    );
    assert!(clean_project(&r, 2026).is_err());
    let mut r = sample(
        "file",
        "7",
        json!({"start_date":"2020-03-02","start_on":"2021-03-02","funder":"F","approval_number":"9"}),
    );
    assert!(clean_project(&r, 2026).unwrap().needs_review);
    r.source_fields.remove("start_on");
    r.fields.insert("start_date".into(), json!("2018-03-02"));
    assert!(clean_project(&r, 2026).unwrap().needs_review);
}

#[test]
fn missing_and_ambiguous_funding_data_never_turns_into_a_default_year() {
    for v in [json!("FY +2024 = $4.00"), json!("FY 02024 = $1.00")] {
        let r = sample("nsf", "42", json!({"id":"42","fundsObligated":[v]}));
        assert_eq!(clean_project(&r, 2026).unwrap_err(), ProjectError::Funding);
    }
    let r = sample("nih", "42", json!({"appl_id":42,"core_project_num":"K"}));
    assert_eq!(clean_project(&r, 2026).unwrap_err(), ProjectError::Funding);
}

#[test]
fn both_archived_nsf_pages_match_their_jsonl_projects() {
    let expected: Vec<_> = archive()
        .unwrap()
        .map(Result::unwrap)
        .filter(|r| r.source == "nsf")
        .collect();
    for (offset, bytes) in [
        (
            1,
            include_bytes!(
                "../../../../docs/dev/evidence/data-source-tests/2026-10-24/round1/nsf/page1.json"
            )
            .as_slice(),
        ),
        (
            6,
            include_bytes!(
                "../../../../docs/dev/evidence/data-source-tests/2026-10-24/round1/nsf/page2.json"
            )
            .as_slice(),
        ),
    ] {
        let page = crate::nsf::parse_page(bytes, offset, 5).unwrap();
        for record in page.records {
            let original = expected
                .iter()
                .find(|r| r.source_record_id == record.source_record_id)
                .unwrap();
            let p = clean_project(&record, 2026).unwrap();
            let other = clean_project(original, 2026).unwrap();
            assert_eq!(p.primary_identifier, other.primary_identifier);
            assert_eq!(p.fundings, other.fundings);
            assert!(p.program.as_deref() == record.source_fields["fundProgramName"].as_str());
            assert!(p.investigators == other.investigators && p.host == other.host);
        }
    }
}

#[test]
fn conflicting_envelope_and_nested_funder_or_code_are_rejected() {
    for key in ["funder", "project_code"] {
        let mut row = sample("file", "a", json!({"project_code":"42","funder":"F"}));
        row.fields.insert(key.into(), json!("other"));
        assert_eq!(
            clean_project(&row, 2026).unwrap_err(),
            ProjectError::Identity
        );
    }
}

fn sample(source: &str, id: &str, fields: Value) -> SourceRecord {
    let value = json!({"kind":"project","title":"  Ａ　 study  ","source":source,
        "source_record_id":id,"source_url":"https://example.org/award","source_fields":fields});
    parse_line(value.to_string().as_bytes()).unwrap()
}

#[test]
fn archive_distinguishes_annual_applications_from_projects() {
    let mut keys = HashSet::new();
    let mut events = HashSet::new();
    let (mut rows, mut annual, mut cents, mut future, mut year_only, mut unknown) =
        (0, 0, 0, 0, 0, 0);
    for record in archive().unwrap() {
        let row = record.unwrap();
        if row.kind != AchievementType::Project {
            continue;
        }
        let p = clean_project(&row, 2026).unwrap();
        rows += 1;
        keys.insert(p.primary_identifier.clone());
        assert_eq!(p.status, "unknown");
        if row.source == "nsf" {
            assert!(p.needs_review);
            assert_eq!(
                p.start,
                SourceDate::Day(
                    NaiveDate::parse_from_str(
                        row.source_fields["startDate"].as_str().unwrap(),
                        "%m/%d/%Y"
                    )
                    .unwrap()
                )
            );
            future += 1;
        } else {
            assert!(!p.needs_review);
        }
        if row.source == "nih" {
            assert_eq!(p.approval_number, row.source_fields["core_project_num"]);
            assert_ne!(p.approval_number, row.source_record_id);
            assert_eq!(p.fundings[0].external_grant_id, row.source_record_id);
            assert!(p.fundings[0].amount.is_none());
            assert!(!p.investigators.is_empty());
            unknown += usize::from(p.start == SourceDate::Unknown);
        } else {
            assert!(!p.investigators.is_empty());
        }
        assert!(p.host.is_some());
        if row.source == "ahpu_projects" {
            assert_eq!(p.start, SourceDate::Year(2025));
            assert_eq!(p.funder, "NSFC");
            year_only += 1;
        }
        for e in p.fundings {
            annual += 1;
            assert!(events.insert((
                p.primary_identifier.clone(),
                e.fiscal_year,
                e.external_grant_id
            )));
            if let Some(amount) = e.amount {
                assert_eq!(amount.currency, "USD");
                cents += amount.cents;
            }
        }
    }
    assert_eq!(
        (rows, keys.len(), annual, cents, future, year_only, unknown),
        (40, 39, 20, 411_075_900, 10, 2, 1)
    );
}

#[test]
fn identity_never_uses_title_or_nih_annual_application() {
    let make = |s: &str, id: &str| {
        clean_project(
            &sample("file", "same", json!({"funder":s,"approval_number":id})),
            2026,
        )
        .unwrap()
    };
    let a = make("A:B", "009");
    assert_eq!(a.normalized_title, "A study");
    assert_ne!(a.primary_identifier, make("A", "B:009").primary_identifier);
    assert_ne!(a.primary_identifier, make("A:B", "9").primary_identifier);
    assert_ne!(a.primary_identifier, make("C", "009").primary_identifier);
    assert!(
        make(&"甲".repeat(300), &"0".repeat(128))
            .primary_identifier
            .chars()
            .count()
            <= 320
    );
    let bad = sample(
        "nih",
        "42",
        json!({"appl_id":42,"project_num":"OTHER","fiscal_year":2024}),
    );
    assert_eq!(
        clean_project(&bad, 2026).unwrap_err(),
        ProjectError::Identity
    );
    for (source, id, fields) in [
        ("nsf", "42", json!({"id":"43"})),
        ("nsf", "42", json!({"id":"42","agency":"other"})),
        (
            "nih",
            "42",
            json!({"appl_id":43,"core_project_num":"K","fiscal_year":2024}),
        ),
        ("file", "42", json!({"funder":"F","approval_number":42})),
        ("file", "42", json!({"funder":"F","approval_number":"  "})),
        ("nju_projects", "123", json!({"funder":"NIH"})),
    ] {
        assert!(clean_project(&sample(source, id, fields), 2026).is_err());
    }
}

#[test]
fn nsf_does_not_invent_annual_events_from_an_award_total() {
    let mut r = sample(
        "nsf",
        "0001234",
        json!({"id":"0001234","fundsObligatedAmt":"1200.03",
        "estimatedTotalAmt":"3000","startDate":"02/29/2024","expDate":"11/01/2028",
        "piFirstName":"A","piLastName":"B","awardeeName":"Example"}),
    );
    let p = clean_project(&r, 2026).unwrap();
    assert!(p.fundings.is_empty());
    assert_eq!(p.amount.unwrap().cents, 120003);
    assert_eq!(p.investigators, ["A B"]);
    assert_eq!(p.host.as_deref(), Some("Example"));
    assert!(!p.needs_review);
    r.source_fields.insert(
        "fundsObligated".into(),
        json!([
            "FY 2024 = $1,000.02",
            "FY 2025 = $200.01",
            "FY 2025 = $200.01"
        ]),
    );
    let f = clean_project(&r, 2026).unwrap().fundings;
    assert_eq!(f.len(), 2);
    assert_eq!(f[1].amount.as_ref().unwrap().cents, 20001);
    for value in [
        json!(["FY 2024 = $1", "FY 2024 = $2"]),
        json!(["FY 2024 = $1,23"]),
        json!(["FY 2024 = $12.345"]),
        json!(["FY 2024 = $-1.00"]),
        json!([{}]),
        json!("FY 2024 = $1"),
        json!(["FY 1899 = $0.00"]),
    ] {
        r.source_fields.insert("fundsObligated".into(), value);
        assert_eq!(clean_project(&r, 2026).unwrap_err(), ProjectError::Funding);
    }
}

#[test]
fn dates_do_not_imply_status_or_gain_precision() {
    let mut row = sample(
        "local",
        "S",
        json!({"project_code":"007","funder":"F","start_on":"2024-03","end_on":"2024-04"}),
    );
    let p = clean_project(&row, 2026).unwrap();
    assert_eq!(p.start, SourceDate::Month(2024, 3));
    assert!(!p.needs_review);
    assert_eq!(p.status, "unknown");
    for value in [
        json!("2024-05-01"),
        json!("2023-02-29"),
        json!("bad"),
        json!("2028"),
        json!("2024-13"),
    ] {
        row.source_fields.insert("start_on".into(), value);
        assert!(clean_project(&row, 2026).unwrap().needs_review);
    }
    row.source_fields.insert("start_on".into(), json!(null));
    assert_eq!(
        clean_project(&row, 2026).unwrap().start,
        SourceDate::Unknown
    );
}

#[test]
fn normalized_files_validate_currency_and_keep_scope_separate() {
    let mut row = sample(
        "file",
        "a",
        json!({"approval_number":"ABC","funder":"F","status":"planned",
        "funding_events":[{"year":2020,"external_grant_id":"g","amount":"9999999999999999.99","currency":"CNY"}]}),
    );
    row.data_scope = share_domain::DataScope::Simulated;
    let p = clean_project(&row, 2026).unwrap();
    assert_eq!(p.data_scope, share_domain::DataScope::Simulated);
    assert_eq!(p.status, "planned");
    assert_eq!(
        p.fundings[0].amount.as_ref().unwrap().cents,
        999_999_999_999_999_999
    );
    for event in [
        json!({"year":2021,"currency":"USD"}),
        json!({"year":2021,"amount":2}),
        json!({"year":2021,"currency":"USD","amount":"10000000000000000.00"}),
        json!({"year":2021,"currency":"US","amount":"1"}),
        json!({"year":2021,"amount":-1,"currency":"USD"}),
        json!({"year":2021,"extra":true}),
    ] {
        row.source_fields
            .insert("funding_events".into(), json!([event]));
        assert!(clean_project(&row, 2026).is_err());
    }
}
