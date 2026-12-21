use super::*;
use crate::envelope::{archive, parse_line};
use serde_json::{Value, json};
use share_domain::AchievementType;
use std::collections::HashSet;

fn record(source: &str, fields: Value) -> SourceRecord {
    let value = json!({
        "kind":"patent", "source":source, "source_record_id":"row-1",
        "title":" Ａ  设备 ", "source_url":"https://example.org/catalog",
        "source_fields":fields
    });
    parse_line(&serde_json::to_vec(&value).unwrap()).unwrap()
}

fn domestic() -> SourceRecord {
    let mut row = record("dicp_patents", json!({}));
    row.source_url = Some("https://105.dicp.ac.cn/yjcg/zlxx.htm".into());
    row.fields = json!({
        "application_number_raw":"202010123456.x", "publication_number_raw":"112345678B",
        "application_date":"2020.03.01", "grant_date":"2024.04.03",
        "persons_raw":"甲， 乙 乙，甲"
    })
    .as_object()
    .unwrap()
    .clone();
    row
}

#[test]
fn archive_preserves_all_pending_rows_and_flags_missing_codes() {
    let mut pending = HashSet::new();
    let mut announcements = HashSet::new();
    let mut applications = HashSet::new();
    let mut invalid_dates = 0;
    let mut eligible = 0;
    let (mut no_kind, mut names, mut supplements, mut x) = (0, 0, 0, 0);
    for item in archive().unwrap() {
        let row = item.unwrap();
        if row.kind != AchievementType::Patent {
            continue;
        }
        let result = clean_patent(&row, 2026);
        if row.source == "nhri_patents" {
            assert!(matches!(result, Err(PatentError::PendingLink)));
            pending.insert(row.source_record_id);
            announcements.insert(
                row.fields["publication_number_raw"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
            continue;
        }
        let patent = result.unwrap();
        if patent.supplement_only {
            assert_eq!(row.source, "google_patents");
            assert!(!patent.can_publish());
            assert!(patent.version.published_on.is_some());
            supplements += 1;
        } else {
            assert_eq!(row.source, "dicp_patents");
            names += patent.inventors.len();
            x += usize::from(patent.application_number.ends_with(".X"));
            if patent.version.kind_code.is_none() {
                assert!(!patent.can_publish());
                assert!(
                    patent
                        .review_reasons
                        .contains(&ReviewReason::PublicationKind)
                );
                no_kind += 1;
            }
            invalid_dates +=
                usize::from(patent.review_reasons.contains(&ReviewReason::InvalidDate));
            eligible += usize::from(patent.can_publish());
            applications.insert(patent.primary_identifier);
        }
    }
    assert_eq!((pending.len(), announcements.len()), (64, 62));
    assert_eq!((invalid_dates, eligible), (1, 56));
    assert_eq!(
        (applications.len(), no_kind, names, supplements, x),
        (59, 2, 210, 2, 9)
    );
}

#[test]
fn domestic_source_keeps_names_and_uses_normalized_application_key() {
    let row = domestic();
    let p = clean_patent(&row, 2026).unwrap();
    assert_eq!(p.source_record_key, "202010123456.X");
    assert_eq!(p.normalized_title, "A 设备");
    assert_eq!(p.patent_kind, "invention");
    assert_eq!(p.inventors, ["甲", "乙 乙", "甲"]);
    assert_eq!(p.version.publication_number, "CN112345678B");
    assert_eq!(p.version.kind_code.as_deref(), Some("B"));
    assert_eq!(p.granted_on, NaiveDate::from_ymd_opt(2024, 4, 3));
    assert!(p.can_publish() && p.version.is_grant);
    assert_eq!(row.fields["application_number_raw"], "202010123456.x");
}

#[test]
fn disclosure_and_grant_are_distinct_versions_of_one_application() {
    let granted = clean_patent(&domestic(), 2026).unwrap();
    let other = record(
        "file",
        json!({
            "office":"cn","application_number":"202010123456X",
            "publication_numbers":["CN112345678A"],"published_on":"2022-01-03"
        }),
    );
    let early = clean_patent(&other, 2026).unwrap();
    assert_eq!(granted.primary_identifier, early.primary_identifier);
    assert_ne!(
        granted.version.publication_number,
        early.version.publication_number
    );
    assert_eq!(
        early.version.published_on,
        NaiveDate::from_ymd_opt(2022, 1, 3)
    );
    assert!(!early.can_publish() && !early.version.is_grant);
    assert!(early.granted_on.is_none());
}

#[test]
fn google_suffix_is_source_specific_and_us_leading_zero_survives() {
    for (app, publication, expected) in [
        ("CN201810507489.XA", "CN108794662B", "201810507489.X"),
        ("US01/234,567", "US10123456B2", "01234567"),
    ] {
        let mut row = record(
            "google_patents",
            json!({
                "application_number_raw":app,"publication_number_raw":publication,
                "filing_date":["2018-05-24"],"grant_publication_date":["2021-07-27"]
            }),
        );
        row.source_record_id = publication.into();
        let p = clean_patent(&row, 2026).unwrap();
        assert_eq!(p.application_number, expected);
        assert_eq!(p.applied_on, NaiveDate::from_ymd_opt(2018, 5, 24));
        assert!(p.supplement_only && !p.can_publish());
        assert_eq!(p.version.publication_number, publication);
        row.source_record_id = "another-announcement".into();
        assert!(clean_patent(&row, 2026).is_err());
    }
}

#[test]
fn missing_or_invalid_application_cannot_be_recovered_from_a_publication() {
    let mut row = domestic();
    for v in [Value::Null, json!(""), json!("   ")] {
        row.fields.insert("application_number_raw".into(), v);
        assert!(matches!(
            clean_patent(&row, 2026),
            Err(PatentError::PendingLink)
        ));
    }
    for v in [
        json!(123),
        json!("202010123456.A"),
        json!("202010123456.XA"),
        json!("112345678B"),
        json!("202010123456..X"),
    ] {
        row.fields.insert("application_number_raw".into(), v);
        assert!(clean_patent(&row, 2026).is_err());
    }
}

#[test]
fn invalid_dates_missing_evidence_and_wrong_codes_cannot_prove_grant() {
    for (key, value) in [
        ("grant_date", Value::Null),
        ("grant_date", json!("2024.02.30")),
        ("grant_date", json!("2027-01-01")),
        ("grant_date", json!("2019-04-21")),
        ("application_date", json!("202 0.03.01")),
        ("publication_number_raw", json!("112345678A")),
        ("publication_number_raw", json!("112345678Z")),
        ("publication_number_raw", json!("112345678")),
    ] {
        let mut row = domestic();
        row.fields.insert(key.into(), value);
        let p = clean_patent(&row, 2026).unwrap();
        assert!(!p.can_publish());
        assert!(!p.review_reasons.is_empty());
    }
    let mut row = domestic();
    row.source_url = None;
    let p = clean_patent(&row, 2026).unwrap();
    assert!(!p.can_publish() && !p.version.is_grant);
    assert!(p.review_reasons.contains(&ReviewReason::GrantEvidence));
}

#[test]
fn other_offices_do_not_cross_merge_and_non_patents_are_rejected() {
    let mut row = record(
        "local",
        json!({
            "office":"EP","application_number":" ab 12-34 ", "publication_number":"EP1100033B1"
        }),
    );
    let p = clean_patent(&row, 2026).unwrap();
    assert_eq!(p.application_number, "AB12-34");
    row.source = "other".into();
    assert_ne!(
        p.primary_identifier,
        clean_patent(&row, 2026).unwrap().primary_identifier
    );
    row.kind = AchievementType::Award;
    assert!(matches!(
        clean_patent(&row, 2026),
        Err(PatentError::UnsupportedType)
    ));
}

#[test]
fn field_conflicts_are_not_silently_resolved() {
    for (key, value) in [
        ("application_number", "202010123457.X"),
        ("publication_number_raw", "US112345678B"),
        ("office", "US"),
        ("patent_kind", "utility_model"),
    ] {
        let mut row = domestic();
        row.source_fields.insert(key.into(), json!(value));
        assert!(matches!(
            clean_patent(&row, 2026),
            Err(PatentError::Conflict)
        ));
    }
    let mut row = domestic();
    row.fields.remove("persons_raw");
    row.fields
        .insert("persons".into(), json!([{"name":"甲"},null]));
    assert!(matches!(
        clean_patent(&row, 2026),
        Err(PatentError::InvalidInventor)
    ));
}

#[test]
fn vendor_grant_requires_evidence_and_agreement_between_dates() {
    let mut row = record(
        "file",
        json!({
            "office":"CN", "application_number":"202020123456.1",
            "publication_number":"CN212345678U", "granted_on":"2024-03-22"
        }),
    );
    let p = clean_patent(&row, 2026).unwrap();
    assert!(!p.can_publish());
    assert_eq!(p.patent_kind, "utility_model");
    row.source_fields.insert(
        "grant_evidence_url".into(),
        json!("https://example.org/grant"),
    );
    assert!(clean_patent(&row, 2026).unwrap().can_publish());
    row.fields.insert("grant_date".into(), json!("2024-03-21"));
    assert!(matches!(
        clean_patent(&row, 2026),
        Err(PatentError::Conflict)
    ));
}

#[test]
fn missing_details_do_not_default_to_granted() {
    let mut row = domestic();
    row.fields.remove("publication_number_raw");
    assert!(matches!(
        clean_patent(&row, 2026),
        Err(PatentError::InvalidPublication)
    ));
    let mut row = domestic();
    row.source_fields.insert(
        "grant_evidence_url".into(),
        json!("http://example.org/grant"),
    );
    assert!(!clean_patent(&row, 2026).unwrap().can_publish());
    let mut row = domestic();
    row.source_fields.insert("is_grant".into(), json!(false));
    assert!(!clean_patent(&row, 2026).unwrap().can_publish());
}

#[test]
fn malformed_publications_and_mismatched_types_never_authorize_publication() {
    for value in ["CN1B", "CN1123456789B", "CN000000000B"] {
        let mut row = domestic();
        row.fields
            .insert("publication_number_raw".into(), json!(value));
        assert!(matches!(
            clean_patent(&row, 2026),
            Err(PatentError::InvalidPublication)
        ));
    }
    let mut row = domestic();
    row.source_fields.insert("type".into(), json!("paper"));
    assert!(matches!(
        clean_patent(&row, 2026),
        Err(PatentError::UnsupportedType)
    ));
}

#[test]
fn unverified_grant_precision_or_untrusted_source_cannot_confirm_grant() {
    let mut row = domestic();
    row.source_fields
        .insert("granted_on_precision".into(), json!("unknown"));
    assert!(!clean_patent(&row, 2026).unwrap().can_publish());
    row.source_fields.clear();
    row.source_url = Some("https://example.org/not-the-registered-list".into());
    assert!(!clean_patent(&row, 2026).unwrap().can_publish());
}

#[test]
fn disclosure_date_does_not_replace_grant_date_in_google_detail() {
    let mut row = record(
        "google_patents",
        json!({
            "application_number_raw":"US01/234,567", "publication_number_raw":"US10123456B2",
            "grant_publication_date":["2021-07-27"]
        }),
    );
    row.source_record_id = "US10123456B2".into();
    let p = clean_patent(&row, 2026).unwrap();
    assert!(p.granted_on.is_none());
    assert_eq!(p.version.published_on, NaiveDate::from_ymd_opt(2021, 7, 27));
    assert!(!p.version.is_grant);
}
