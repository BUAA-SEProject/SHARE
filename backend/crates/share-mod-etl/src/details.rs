//! SP01 / DI22. A draft with a review reason cannot be published. It may
//! still lack required public evidence such as a grant URL or an award year.
use crate::{normalize::SourceDate, source::Cleaned};
use chrono::{Datelike, NaiveDate};
use serde_json::{Number, Value, json};

#[derive(Debug, Clone)]
pub(crate) struct Draft {
    pub(crate) kind: &'static str,
    pub(crate) title: String,
    pub(crate) primary: Option<String>,
    pub(crate) doi: Option<String>,
    pub(crate) venue: Option<String>,
    pub(crate) year: Option<i32>,
    pub(crate) precision: &'static str,
    pub(crate) keywords: Vec<String>,
    pub(crate) details: Value,
    pub(crate) review: Option<&'static str>,
    pub(crate) supplement: bool,
}

// The public date fields only accept full ISO dates. A partial source date
// contributes its actual precision and year, never a synthetic first day.
fn date_parts(date: SourceDate) -> (Option<i32>, &'static str, Option<NaiveDate>) {
    match date {
        SourceDate::Day(day) => (Some(day.year()), "day", Some(day)),
        SourceDate::Month(year, _) => (Some(year), "month", None),
        SourceDate::Year(year) => (Some(year), "year", None),
        SourceDate::Unknown | SourceDate::NeedsReview => (None, "unknown", None),
    }
}

fn amount(cents: i64) -> Number {
    // Preserve every digit of NUMERIC(18,2) through JSON and JSONB.
    format!("{}.{:02}", cents / 100, cents % 100)
        .parse()
        .expect("validated nonnegative cents")
}

pub(crate) fn project(cleaned: &Cleaned) -> Draft {
    let mut draft = match cleaned {
        Cleaned::Paper(p) => {
            let (year, precision, day) = date_parts(p.date);
            Draft {
                kind: "paper",
                title: p.normalized_title.clone(),
                primary: p.doi.clone(),
                doi: p.doi.clone(),
                venue: p
                    .venue
                    .as_ref()
                    .filter(|s| s.chars().count() <= 300)
                    .cloned(),
                year,
                precision,
                keywords: p.keywords.clone(),
                details: json!({
                    "type":"paper", "paper_kind":p.paper_kind, "doi":p.doi,
                    "venue":p.venue, "published_on":day, "abstract":null, "open_access_url":null
                }),
                review: (p.date == SourceDate::NeedsReview).then_some("paper_date"),
                supplement: false,
            }
        }
        Cleaned::Patent(p) => {
            let review = if p.supplement_only {
                Some("patent_supplement")
            } else if !p.can_publish() || p.granted_on.is_none() || p.grant_evidence_url.is_none() {
                Some("unverified_grant")
            } else {
                None
            };
            let granted = p.granted_on.filter(|_| review.is_none());
            let precision = granted.map_or("unknown", |_| "day");
            Draft {
                kind: "patent",
                title: p.normalized_title.clone(),
                primary: Some(p.primary_identifier.clone()),
                doi: None,
                venue: None,
                year: granted.map(|day| day.year()),
                precision,
                keywords: Vec::new(),
                details: json!({
                    "type":"patent", "office":p.version.office,
                    "application_number":p.application_number,
                    "publication_numbers":[p.version.publication_number],
                    "patent_kind":p.patent_kind, "applied_on":p.applied_on,
                    "applied_on_precision":p.applied_on.map_or("unknown", |_| "day"),
                    "granted_on":granted, "granted_on_precision":precision,
                    "grant_evidence_url":p.grant_evidence_url, "legal_status":null
                }),
                review,
                supplement: p.supplement_only,
            }
        }
        Cleaned::Project(p) => {
            let (year, precision, start) = date_parts(p.start);
            let (_, end_precision, end) = date_parts(p.end);
            Draft {
                kind: "project",
                title: p.normalized_title.clone(),
                primary: Some(p.primary_identifier.clone()),
                doi: None,
                venue: None,
                year,
                precision,
                keywords: Vec::new(),
                details: json!({
                    "type":"project", "funder":p.funder, "approval_number":p.approval_number,
                    "program":p.program, "status":p.status,
                    "start_on":start, "start_on_precision":precision,
                    "end_on":end, "end_on_precision":end_precision,
                    "amount":p.amount.as_ref().map(|m| amount(m.cents)),
                    "currency":p.amount.as_ref().map(|m| &m.currency)
                }),
                review: p.needs_review.then_some("project_date"),
                supplement: false,
            }
        }
        Cleaned::Award(a) => {
            let (_, announcement_precision, day) = date_parts(a.announcement_date);
            Draft {
                kind: "award",
                title: a.normalized_title.clone(),
                primary: a.primary_identifier.clone(),
                doi: None,
                venue: None,
                year: a.award_year,
                precision: a.award_year.map_or("unknown", |_| "year"),
                keywords: Vec::new(),
                details: json!({
                    "type":"award", "award_system":a.award_system, "award_year":a.award_year,
                    "category":a.category, "grade":a.grade, "official_entry_id":a.official_entry_id,
                    "issuer":a.issuer, "announcement_url":a.announcement_url,
                    "announcement_date":day, "announcement_date_precision":announcement_precision,
                    "release_status":a.release_status, "identifier_type":a.identifier_type,
                    "local_sequence":a.local_sequence
                }),
                review: (!a.can_publish()).then_some("unconfirmed_award"),
                supplement: false,
            }
        }
    };
    if draft.keywords.is_empty() {
        draft.keywords = crate::keyword_extract::extract_for_achievement(draft.kind, &draft.title);
    }
    draft
}

#[cfg(test)]
#[path = "details_tests.rs"]
mod tests;
