use super::{Draft, project};
use crate::{
    award::clean_award, envelope::parse_line, paper::clean_paper, patent::clean_patent,
    project::clean_project, source::Cleaned,
};
use serde_json::{Value, json};

fn draft(kind: &str, fields: Value) -> Draft {
    let row = json!({
        "kind": kind, "title": "  Ａ　 study  ", "source": "file",
        "source_record_id": "r", "source_url": "https://example.org/list",
        "source_fields": fields
    });
    let record = parse_line(&serde_json::to_vec(&row).unwrap()).unwrap();
    let cleaned = match kind {
        "paper" => Cleaned::Paper(clean_paper(&record, 2026).unwrap()),
        "project" => Cleaned::Project(clean_project(&record, 2026).unwrap()),
        "patent" => Cleaned::Patent(clean_patent(&record, 2026).unwrap()),
        "award" => Cleaned::Award(clean_award(&record, 2026).unwrap()),
        _ => unreachable!(),
    };
    let d = project(&cleaned);
    assert_eq!(d.kind, kind);
    assert_eq!(d.title, "A study");
    assert!(!d.supplement);
    if kind != "paper" {
        assert!(d.keywords.is_empty() && d.venue.is_none() && d.doi.is_none());
    }
    d
}

#[test]
fn paper_uses_clean_doi_keywords_and_full_venue_without_truncation() {
    for len in [300, 301, 500] {
        let venue = "刊".repeat(len);
        let d = draft(
            "paper",
            json!({
                "type":"article", "published_on":"2024-02-29", "doi":"DOI:10.1234/ABC",
                "venue":venue, "keywords":["Ｄata", "data"], "unrelated":"ignored"
            }),
        );
        assert_eq!(d.primary.as_deref(), Some("10.1234/abc"));
        assert_eq!(d.doi, d.primary);
        assert_eq!(d.keywords, ["data"]);
        assert_eq!(d.venue.as_ref(), (len <= 300).then_some(&venue));
        assert_eq!((d.year, d.precision, d.review), (Some(2024), "day", None));
        assert_eq!(
            d.details,
            json!({
                "type":"paper", "paper_kind":"article", "doi":"10.1234/abc", "venue":venue,
                "published_on":"2024-02-29", "abstract":null, "open_access_url":null
            })
        );
    }
}

#[test]
fn weak_paper_keeps_partial_or_unknown_date_without_inventing_a_day() {
    for (date, year, precision, review) in [
        (json!("2024-05"), Some(2024), "month", None),
        (json!("2023"), Some(2023), "year", None),
        (Value::Null, None, "unknown", None),
        (json!("2027-01-02"), None, "unknown", Some("paper_date")),
        (json!("2023-02-29"), None, "unknown", Some("paper_date")),
    ] {
        let d = draft("paper", json!({"type":"preprint", "published_on":date}));
        assert_eq!((d.year, d.precision, d.review), (year, precision, review));
        assert!(d.primary.is_none() && d.doi.is_none());
        assert!(d.details["published_on"].is_null());
    }
}

#[test]
fn patent_stats_require_a_verified_grant_not_just_a_publication() {
    let mut fields = json!({
        "office":"CN", "application_number":"202010123456.X", "publication_number":"CN112345678B",
        "applied_on":"2020-01-24", "granted_on":"2024-02-01", "published_on":"2023-05-06",
        "grant_evidence_url":"https://example.org/grant"
    });
    let d = draft("patent", fields.clone());
    assert_eq!(d.primary.as_deref(), Some("CN:202010123456.X"));
    assert_eq!((d.year, d.precision, d.review), (Some(2024), "day", None));
    assert_eq!(
        d.details,
        json!({
            "type":"patent", "office":"CN", "application_number":"202010123456.X",
            "publication_numbers":["CN112345678B"], "patent_kind":"invention",
            "applied_on":"2020-01-24", "granted_on":"2024-02-01",
            "applied_on_precision":"day", "granted_on_precision":"day",
            "grant_evidence_url":"https://example.org/grant", "legal_status":null
        })
    );
    for key in ["granted_on", "grant_evidence_url"] {
        let mut unverified = fields.clone();
        unverified[key] = Value::Null;
        let d = draft("patent", unverified);
        assert_eq!(
            (d.year, d.precision, d.review),
            (None, "unknown", Some("unverified_grant"))
        );
        assert!(d.details["granted_on"].is_null());
    }
    fields["publication_number"] = json!("CN112345678A");
    let d = draft("patent", fields);
    assert_eq!(d.review, Some("unverified_grant"));
    assert!(d.year.is_none());
}

#[test]
fn a_supplement_does_not_authorize_a_grant_even_with_a_claimed_date() {
    let row = json!({
        "kind":"patent", "title":"Study", "source":"google_patents",
        "source_record_id":"CN112345678B", "source_url":"https://example.org/list",
        "source_fields":{
            "application_number_raw":"CN202010123456.XA", "publication_number_raw":"CN112345678B",
            "grant_publication_date":["2024-02-01"], "granted_on":"2024-02-01",
            "grant_evidence_url":"https://example.org/grant"
        }
    });
    let record = parse_line(&serde_json::to_vec(&row).unwrap()).unwrap();
    let d = project(&Cleaned::Patent(clean_patent(&record, 2026).unwrap()));
    assert!(d.supplement);
    assert_eq!(
        (d.year, d.precision, d.review),
        (None, "unknown", Some("patent_supplement"))
    );
    assert!(d.details["granted_on"].is_null());
    assert_eq!(d.details["granted_on_precision"], "unknown");
    assert_eq!(d.details["publication_numbers"], json!(["CN112345678B"]));
}

#[test]
fn project_preserves_decimal_amount_and_uses_start_year_only() {
    let d = draft(
        "project",
        json!({
            "funder":"F", "approval_number":"007", "start_on":"2022-01", "end_on":"2028-12-31",
            "amount":"9999999999999999.99", "currency":"CNY", "program":"Research", "status":"ongoing"
        }),
    );
    assert_eq!(d.primary.as_deref(), Some("1:F:007"));
    assert_eq!((d.year, d.precision, d.review), (Some(2022), "month", None));
    assert!(d.details["amount"].is_number());
    assert_eq!(d.details["amount"].to_string(), "9999999999999999.99");
    assert_eq!(
        d.details,
        json!({
            "type":"project", "funder":"F", "approval_number":"007", "program":"Research",
            "start_on":null, "start_on_precision":"month", "end_on":"2028-12-31",
            "end_on_precision":"day", "status":"ongoing", "amount":d.details["amount"], "currency":"CNY"
        })
    );
    let d = draft(
        "project",
        json!({
            "funder":"F", "approval_number":"007", "end_on":"2025",
            "funding_events":[{"year":2023, "amount":"3.75", "currency":"USD"}]
        }),
    );
    assert_eq!((d.year, d.precision, d.review), (None, "unknown", None));
    assert_eq!(d.details["end_on_precision"], "year");
    assert!(d.details["end_on"].is_null());
    assert!(d.details["amount"].is_null() && d.details["currency"].is_null());
    assert!(d.details.get("funding_events").is_none());
}

#[test]
fn future_invalid_or_reversed_project_start_requires_review() {
    for start in ["2027", "2023-02-29", "2025-01-01"] {
        let d = draft(
            "project",
            json!({
                "funder":"F", "approval_number":"007", "start_on":start, "end_on":"2024-12-31"
            }),
        );
        assert_eq!(d.review, Some("project_date"));
    }
}

#[test]
fn award_year_is_independent_of_the_announcement_and_release_status() {
    let mut fields = json!({
        "award_system":"示范奖", "award_year":2024, "category":"项目奖", "official_entry_id":"001",
        "release_status":"official", "announcement_date":"2025-02-01"
    });
    let d = draft("award", fields.clone());
    assert!(d.primary.as_deref().unwrap().starts_with("official:"));
    assert_eq!((d.year, d.precision, d.review), (Some(2024), "year", None));
    assert_eq!(
        d.details,
        json!({
            "type":"award", "award_system":"示范奖", "award_year":2024, "category":"项目奖",
            "grade":null, "official_entry_id":"001", "announcement_url":"https://example.org/list",
            "issuer":null, "announcement_date":"2025-02-01", "announcement_date_precision":"day",
            "release_status":"official", "identifier_type":"official", "local_sequence":null
        })
    );
    fields["announcement_date"] = json!("2025-02");
    fields["release_status"] = json!("publicized");
    let d = draft("award", fields.clone());
    assert_eq!(d.review, Some("unconfirmed_award"));
    assert!(d.details["announcement_date"].is_null());
    assert_eq!(d.details["announcement_date_precision"], "month");
    fields["release_status"] = json!("official");
    fields["award_year"] = Value::Null;
    let d = draft("award", fields);
    assert_eq!(
        (d.year, d.precision, d.review),
        (None, "unknown", Some("unconfirmed_award"))
    );
    assert!(d.primary.is_none() && d.details["award_year"].is_null());
}
