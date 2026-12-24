//! DI07 project adaptation and annual funding evidence.
pub use crate::normalize::SourceDate;
use crate::{envelope::SourceRecord, normalize::normalize};
use ProjectError::{Funding as BadFunding, Identity, InvalidRecord};
use chrono::{Datelike, NaiveDate};
use serde::Deserialize;
use serde_json::Value;
use share_domain::{AchievementType, DataScope};

#[derive(Debug, PartialEq, Eq)]
pub enum ProjectError {
    Identity,
    Funding,
    InvalidRecord,
    MissingTitle,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Money {
    pub cents: i64,
    pub currency: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Funding {
    pub fiscal_year: i16,
    pub external_grant_id: String,
    pub amount: Option<Money>,
}

#[derive(Debug)]
pub struct Project {
    pub source_record_key: String,
    pub primary_identifier: String,
    pub data_scope: DataScope,
    pub normalized_title: String,
    pub funder: String,
    pub approval_number: String,
    pub status: String,
    pub program: Option<String>,
    pub start: SourceDate,
    pub end: SourceDate,
    pub amount: Option<Money>,
    pub fundings: Vec<Funding>,
    pub investigators: Vec<String>,
    pub host: Option<String>,
    pub needs_review: bool,
}

fn field<'a>(row: &'a SourceRecord, key: &str) -> Option<&'a Value> {
    row.fields
        .get(key)
        .or_else(|| row.source_fields.get(key))
        .filter(|v| !v.is_null())
}

fn bounded(text: &str, limit: usize) -> bool {
    !text.trim().is_empty() && !text.contains('\0') && text.chars().count() <= limit
}

fn text(v: Option<&Value>, limit: usize) -> Result<Option<String>, ProjectError> {
    v.map(|x| {
        x.as_str()
            .filter(|s| bounded(s, limit))
            .map(|s| s.trim().to_owned())
            .ok_or(InvalidRecord)
    })
    .transpose()
}

// A project number is opaque. Only the NIH application's *event* ID
// comes as an integer, never the project number itself.
fn identity(row: &SourceRecord) -> Result<(String, String), ProjectError> {
    for key in ["funder", "project_code"] {
        if let (Some(top), Some(raw)) = (row.fields.get(key), row.source_fields.get(key))
            && top != raw
        {
            return Err(Identity);
        }
    }
    let id = row.source_record_id.trim();
    let supplied = text(field(row, "funder"), 300)?.map(|s| normalize(&s));
    let code = text(field(row, "approval_number"), 128)?;
    let local = text(field(row, "project_code"), 128)?;
    let (funder, number) = match row.source.as_str() {
        "nsf" => {
            if field(row, "id").and_then(Value::as_str) != Some(id)
                || !id.bytes().all(|c| c.is_ascii_digit())
                || field(row, "agency").is_some_and(|v| v != "NSF")
            {
                return Err(Identity);
            }
            ("NSF", id)
        }
        "nih" => {
            let app = field(row, "appl_id").ok_or(Identity)?;
            if app.as_str() != Some(id) && !app.as_u64().is_some_and(|n| n.to_string() == id) {
                return Err(Identity);
            }
            (
                "NIH",
                field(row, "core_project_num")
                    .and_then(Value::as_str)
                    .ok_or(Identity)?
                    .trim(),
            )
        }
        "nju_projects" | "ahpu_projects" => ("NSFC", id),
        _ => (
            supplied.as_deref().ok_or(Identity)?,
            code.as_deref().or(local.as_deref()).ok_or(Identity)?,
        ),
    };
    if !bounded(funder, 300)
        || !bounded(number, 128)
        || supplied.as_deref().is_some_and(|s| s != funder)
        || code.as_deref().is_some_and(|s| s != number)
        || local.as_deref().is_some_and(|s| s != number)
    {
        return Err(Identity);
    }
    Ok((funder.into(), number.into()))
}

fn project_key(funder: &str, number: &str) -> String {
    // Length-prefix the first component so embedded separators are unambiguous.
    let key = format!("{}:{funder}:{number}", funder.len());
    if key.chars().count() > 320 {
        format!("sha256:{}", share_storage::sha256_hex(key.as_bytes()))
    } else {
        key
    }
}

fn parse_project_date(value: Option<&Value>, source: &str) -> SourceDate {
    use SourceDate::*;
    let Some(v) = value else { return Unknown };
    if let Some(year) = v.as_i64() {
        return if (1000..=9999).contains(&year) {
            Year(year as i32)
        } else {
            NeedsReview
        };
    }
    let Some(s) = v.as_str() else {
        return NeedsReview;
    };
    let parsed = match (source, s.len()) {
        (_, 4) => {
            return s
                .parse()
                .ok()
                .filter(|y| (1000..=9999).contains(y))
                .map_or(NeedsReview, Year);
        }
        (_, 7) => {
            if let Some((y, m)) = s.split_once('-')
                && let (Ok(y), Ok(m)) = (y.parse(), m.parse())
                && (1000..=9999).contains(&y)
                && (1..=12).contains(&m)
            {
                return Month(y, m);
            }
            return NeedsReview;
        }
        ("nsf", 10) => NaiveDate::parse_from_str(s, "%m/%d/%Y").ok(),
        ("nih", 19) => chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S")
            .ok()
            .map(|d| d.date()),
        (_, 10) => s.parse::<NaiveDate>().ok(),
        _ => None,
    };
    parsed
        .filter(|d| (1000..=9999).contains(&d.year()))
        .map_or(NeedsReview, Day)
}

fn date_parts(d: SourceDate) -> Option<(i32, u32, u32)> {
    match d {
        SourceDate::Year(y) => Some((y, 0, 0)),
        SourceDate::Month(y, m) => Some((y, m, 0)),
        SourceDate::Day(d) => Some((d.year(), d.month(), d.day())),
        _ => None,
    }
}

fn dates(row: &SourceRecord, current_year: i32) -> (SourceDate, SourceDate, bool) {
    let f = |k| field(row, k);
    let (first, last) = match row.source.as_str() {
        "nsf" => (f("startDate"), f("expDate")),
        "nih" => (f("project_start_date"), f("project_end_date")),
        _ => (
            f("start_on")
                .or_else(|| f("start_date"))
                .or_else(|| f("start_year")),
            f("end_on")
                .or_else(|| f("end_date"))
                .or_else(|| f("end_year")),
        ),
    };
    let start = parse_project_date(first, &row.source);
    let end = parse_project_date(last, &row.source);
    let mut review = start == SourceDate::NeedsReview || end == SourceDate::NeedsReview;
    for (keys, expected) in [
        (["start_on", "start_date"], start),
        (["end_on", "end_date"], end),
    ] {
        for value in keys
            .iter()
            .flat_map(|key| [row.fields.get(*key), row.source_fields.get(*key)])
            .flatten()
            .filter(|v| !v.is_null())
        {
            review |= parse_project_date(Some(value), "file") != expected;
        }
    }
    if let Some((year, month, day)) = date_parts(start) {
        // Only the start is a statistical year. A planned end may be in the future.
        review |= year > current_year;
        if let Some(v) = f("start_year") {
            review |= parse_project_date(Some(v), &row.source) != SourceDate::Year(year);
        }
        if let Some((y, m, d)) = date_parts(end) {
            review |=
                year > y || (year == y && m > 0 && (month > m || (month == m && d > 0 && day > d)));
        }
    }
    (start, end, review)
}

// NUMERIC(18,2). Parse decimal digits directly, without binary rounding,
// accepting only valid thousands groups in NSF formatted USD amounts.
fn cents(raw: &str) -> Result<i64, ProjectError> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (whole, frac) = match raw.split_once('.') {
        Some((w, f)) if digits(f) && f.len() <= 2 => (w, f),
        Some(_) => return Err(BadFunding),
        None => (raw, "00"),
    };
    let mut groups = whole.split(',');
    let lead = groups.next().ok_or(BadFunding)?;
    if !digits(lead)
        || (whole.contains(',') && lead.len() > 3)
        || groups.any(|g| g.len() != 3 || !digits(g))
    {
        return Err(BadFunding);
    }
    let integer = whole.replace(',', "");
    if integer.trim_start_matches('0').len() > 16 {
        return Err(BadFunding);
    }
    format!("{integer}{frac:0<2}")
        .parse()
        .map_err(|_| BadFunding)
}

fn money(value: Option<&Value>, currency: Option<&str>) -> Result<Option<Money>, ProjectError> {
    match (value, currency) {
        (None, None) => Ok(None),
        (Some(v), Some(unit))
            if unit.len() == 3 && unit.bytes().all(|b| b.is_ascii_uppercase()) =>
        {
            let amount = match v {
                Value::Number(n) => cents(&n.to_string())?,
                Value::String(v) => cents(v.trim())?,
                _ => return Err(BadFunding),
            };
            Ok(Some(Money {
                cents: amount,
                currency: unit.into(),
            }))
        }
        _ => Err(BadFunding),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FundingInput {
    year: i16,
    external_grant_id: Option<String>,
    amount: Option<Value>,
    currency: Option<String>,
}

fn annual_events(row: &SourceRecord) -> Result<Vec<Funding>, ProjectError> {
    let mut events = Vec::<Funding>::new();
    let mut push = |event: Funding| {
        if !(1900..=9999).contains(&event.fiscal_year) || !bounded(&event.external_grant_id, 128) {
            return Err(BadFunding);
        }
        if let Some(previous) = events.iter().find(|e| {
            e.fiscal_year == event.fiscal_year && e.external_grant_id == event.external_grant_id
        }) {
            if previous != &event {
                return Err(BadFunding);
            }
        } else {
            events.push(event);
        }
        Ok(())
    };
    let id = row.source_record_id.trim();
    if row.source == "nih" {
        let year = field(row, "fiscal_year")
            .and_then(Value::as_i64)
            .and_then(|y| i16::try_from(y).ok())
            .ok_or(BadFunding)?;
        let amount = field(row, "award_amount");
        push(Funding {
            fiscal_year: year,
            external_grant_id: id.to_owned(),
            amount: money(amount, amount.map(|_| "USD"))?,
        })?;
    } else if row.source == "nsf" {
        if let Some(raw) = field(row, "fundsObligated") {
            for item in raw
                .as_array()
                .filter(|a| a.len() <= 100)
                .ok_or(BadFunding)?
            {
                let (year, dollars) = item
                    .as_str()
                    .and_then(|s| s.trim().strip_prefix("FY "))
                    .and_then(|s| s.split_once(" = $"))
                    .ok_or(BadFunding)?;
                if year.len() != 4 || !year.bytes().all(|c| c.is_ascii_digit()) {
                    return Err(BadFunding);
                }
                push(Funding {
                    fiscal_year: year.parse().map_err(|_| BadFunding)?,
                    external_grant_id: id.to_owned(),
                    amount: Some(Money {
                        cents: cents(dollars)?,
                        currency: "USD".into(),
                    }),
                })?;
            }
        }
    } else if let Some(raw) = field(row, "funding_events") {
        for item in raw
            .as_array()
            .filter(|a| a.len() <= 100)
            .ok_or(BadFunding)?
        {
            let e: FundingInput = serde_json::from_value(item.clone()).map_err(|_| BadFunding)?;
            push(Funding {
                fiscal_year: e.year,
                external_grant_id: e.external_grant_id.unwrap_or_else(|| id.to_owned()),
                amount: money(e.amount.as_ref(), e.currency.as_deref())?,
            })?;
        }
    }
    Ok(events)
}

fn investigators(row: &SourceRecord) -> Result<Vec<String>, ProjectError> {
    if let Some(persons) = field(row, "persons") {
        return persons
            .as_array()
            .ok_or(InvalidRecord)?
            .iter()
            .map(|v| text(Some(v), 200)?.ok_or(InvalidRecord))
            .collect();
    }
    if row.source == "nsf" {
        let names = [
            text(field(row, "piFirstName"), 200)?,
            text(field(row, "piLastName"), 200)?,
        ];
        let name = names.into_iter().flatten().collect::<Vec<_>>().join(" ");
        if name.chars().count() > 200 {
            return Err(InvalidRecord);
        }
        return Ok((!name.is_empty()).then_some(name).into_iter().collect());
    }
    if row.source == "nih"
        && let Some(persons) = field(row, "principal_investigators")
    {
        return persons
            .as_array()
            .ok_or(InvalidRecord)?
            .iter()
            .map(|p| text(p.get("full_name"), 200)?.ok_or(InvalidRecord))
            .collect();
    }
    Ok(Vec::new())
}

pub fn clean_project(row: &SourceRecord, current_year: i32) -> Result<Project, ProjectError> {
    let normalized_title = normalize(&row.title);
    if normalized_title.is_empty() {
        return Err(ProjectError::MissingTitle);
    }
    if row.kind != AchievementType::Project
        || !bounded(&normalized_title, 500)
        || field(row, "type").is_some_and(|v| v != "project")
    {
        return Err(InvalidRecord);
    }
    let (funder, approval_number) = identity(row)?;
    let (start, end, needs_review) = dates(row, current_year);
    let f = |k| field(row, k);
    let host = match row.source.as_str() {
        "nih" => f("organization").and_then(|o| o.get("org_name")),
        "nsf" => f("awardeeName").or_else(|| f("organization")),
        "openalex_awards" => f("host_organization").or_else(|| f("organization")),
        _ => f("organization"),
    };
    let status = text(f("status"), 20)?.unwrap_or_else(|| "unknown".into());
    if !matches!(
        status.as_str(),
        "planned" | "ongoing" | "completed" | "terminated" | "unknown"
    ) {
        return Err(InvalidRecord);
    }
    let amount = match row.source.as_str() {
        "nsf" => {
            let total = f("fundsObligatedAmt");
            money(total, total.map(|_| "USD"))?
        }
        "nih" => None,
        _ => money(f("amount"), text(f("currency"), 3)?.as_deref())?,
    };
    Ok(Project {
        source_record_key: row.source_record_id.clone(),
        primary_identifier: project_key(&funder, &approval_number),
        data_scope: row.data_scope,
        normalized_title,
        funder,
        approval_number,
        status,
        program: text(
            match row.source.as_str() {
                "nsf" => f("fundProgramName").or_else(|| {
                    f("program").filter(|v| v.as_str().is_none_or(|s| !s.trim().is_empty()))
                }),
                _ => f("project_type").or_else(|| f("program")),
            },
            300,
        )?,
        start,
        end,
        amount,
        fundings: annual_events(row)?,
        investigators: investigators(row)?,
        host: text(host, 300)?,
        needs_review,
    })
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
