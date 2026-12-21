//! DI07/08, DI22 and DI30. Award list locators are scoped to the issuing list.
pub use crate::normalize::SourceDate;
use crate::{envelope::SourceRecord, normalize::normalize, scholar_input::public_host};
use AwardError::{Identity, InvalidRecord, OutOfScope};
use chrono::{Datelike, NaiveDate};
use serde_json::Value;
use share_domain::{AchievementType, DataScope};

#[derive(Debug, PartialEq, Eq)]
pub enum AwardError {
    InvalidRecord,
    Identity,
    OutOfScope,
}

#[derive(Debug)]
pub struct Award {
    pub source_record_key: String,
    pub primary_identifier: Option<String>,
    pub data_scope: DataScope,
    pub normalized_title: String,
    pub award_system: String,
    pub award_year: Option<i32>,
    pub category: String,
    pub grade: Option<String>,
    pub official_entry_id: Option<String>,
    pub local_sequence: Option<String>,
    pub identifier_type: &'static str,
    pub issuer: Option<String>,
    pub announcement_url: String,
    pub announcement_date: SourceDate,
    pub release_status: &'static str,
    pub recipients: Vec<String>,
    pub completing_organizations: Vec<String>,
    pub persons_raw: Option<String>,
    pub needs_review: bool,
}

const MOST: &str = "国家科学技术奖";
const CIE: &str = "中国电子学会科学技术奖";

impl Award {
    /// Content eligibility only. The caller must check source registration
    /// and compare prior versions before any publication.
    pub fn can_publish(&self) -> bool {
        !self.needs_review && self.release_status == "official" && self.primary_identifier.is_some()
    }

    /// Compare with candidates in the previous list, including the old slot
    /// and the old title. A replacement file can have a different URL.
    pub fn requires_version_review(&self, previous: &Self) -> bool {
        if self.data_scope != previous.data_scope
            || self.award_system != previous.award_system
            || self.award_year.is_none()
            || self.award_year != previous.award_year
            || self.category != previous.category
            || ((self.identifier_type == "local" || previous.identifier_type == "local")
                && self.grade != previous.grade)
        {
            return false;
        }
        let same_slot = self.primary_identifier.is_some()
            && self.primary_identifier == previous.primary_identifier;
        let same_title = title_key(&self.normalized_title) == title_key(&previous.normalized_title);
        let same_record = self.source_record_key == previous.source_record_key;
        (same_slot && !same_title)
            || ((same_title || same_record)
                && (self.primary_identifier != previous.primary_identifier
                    || self.local_sequence != previous.local_sequence))
    }
}

fn title_key(text: &str) -> String {
    normalize(&caseless::default_case_fold_str(text).replace(
        |c: char| {
            c.is_ascii_punctuation()
                || "。、《》【】·\u{201c}\u{201d}\u{2018}\u{2019}—…".contains(c)
        },
        " ",
    ))
}

// The historical envelope duplicates some fields verbatim. Neither layer
// nor a conflicting alternate name may silently override the other.
fn field<'a>(row: &'a SourceRecord, names: &[&str]) -> Result<Option<&'a Value>, AwardError> {
    let mut found = None;
    for name in names {
        for value in [row.fields.get(*name), row.source_fields.get(*name)]
            .into_iter()
            .flatten()
        {
            if found.is_some_and(|old| old != value) {
                return Err(Identity);
            }
            found = Some(value);
        }
    }
    Ok(found.filter(|v| !v.is_null()))
}

fn raw<'a>(row: &'a SourceRecord, names: &[&str]) -> Result<Option<&'a str>, AwardError> {
    field(row, names)?
        .map(|v| {
            v.as_str()
                .filter(|s| !s.contains('\0'))
                .ok_or(InvalidRecord)
        })
        .transpose()
}

fn bounded(text: &str, limit: usize) -> Result<String, AwardError> {
    let clean = normalize(text);
    if clean.is_empty() || clean.contains('\0') || clean.chars().count() > limit {
        Err(InvalidRecord)
    } else {
        Ok(clean)
    }
}

fn text(row: &SourceRecord, names: &[&str], limit: usize) -> Result<Option<String>, AwardError> {
    raw(row, names)?.map(|s| bounded(s, limit)).transpose()
}

// IDs are opaque. NFKC and whitespace folding are for labels, never IDs.
fn identifier(
    row: &SourceRecord,
    names: &[&str],
    limit: usize,
) -> Result<Option<String>, AwardError> {
    raw(row, names)?
        .map(|s| {
            if s.trim().is_empty() || s.chars().count() > limit {
                Err(Identity)
            } else {
                Ok(s.into())
            }
        })
        .transpose()
}

fn flag(row: &SourceRecord, name: &str) -> Result<bool, AwardError> {
    field(row, &[name])?
        .map(|v| v.as_bool().ok_or(InvalidRecord))
        .transpose()
        .map(Option::unwrap_or_default)
}

fn year(value: &Value) -> Option<i32> {
    let y = match value.as_str() {
        Some(s) if s.len() == 4 => s.parse().ok()?,
        _ => i32::try_from(value.as_i64()?).ok()?,
    };
    (1000..=9999).contains(&y).then_some(y)
}

fn announcement(value: Option<&Value>, precision: Option<&str>, current_year: i32) -> SourceDate {
    use SourceDate::*;
    let Some(v) = value else {
        return if matches!(precision, None | Some("unknown")) {
            Unknown
        } else {
            NeedsReview
        };
    };
    let date = if let Some(y) = year(v) {
        Year(y)
    } else if let Some(s) = v.as_str()
        && matches!(s.len(), 7 | 10)
    {
        let (full, partial) = if s.len() == 7 {
            (format!("{s}-01"), true)
        } else {
            (s.into(), false)
        };
        match NaiveDate::parse_from_str(&full, "%Y-%m-%d") {
            Ok(d) if d.year() >= 1000 && d.to_string() == full => {
                if partial {
                    Month(d.year(), d.month())
                } else {
                    Day(d)
                }
            }
            _ => return NeedsReview,
        }
    } else {
        return NeedsReview;
    };
    let y = match date {
        Year(y) | Month(y, _) => y,
        Day(d) => d.year(),
        _ => return NeedsReview,
    };
    if y > current_year {
        return NeedsReview;
    }
    match (date, precision) {
        (_, None) | (Day(_), Some("day")) | (Month(_, _), Some("month")) => date,
        (_, Some("year")) => Year(y),
        (Day(d), Some("month")) => Month(y, d.month()),
        _ => NeedsReview,
    }
}

fn release(value: Option<&str>) -> &'static str {
    match value.map(str::trim) {
        Some("提名" | "nominated") => "nominated",
        Some("受理" | "accepted") => "accepted",
        Some("公示" | "publicized") => "publicized",
        Some("正式授奖" | "official") => "official",
        _ => "unknown",
    }
}

fn release_status(row: &SourceRecord) -> Result<&'static str, AwardError> {
    let status = raw(row, &["status"])?;
    let declared = raw(row, &["release_status"])?;
    if status.is_some() && declared.is_some() && release(status) != release(declared) {
        return Err(Identity);
    }
    Ok(release(declared.or(status)))
}

fn primary(award: &Award) -> Option<String> {
    let year = award.award_year?;
    let (grade, entry) = match award.official_entry_id.as_deref() {
        Some(id) => (None, id),
        None => (
            Some(award.grade.as_deref()?),
            award.local_sequence.as_deref()?,
        ),
    };
    // Tuple encoding keeps embedded delimiters unambiguous. Retain the
    // official/local namespace even when the tuple exceeds the DB limit.
    let tuple =
        serde_json::to_string(&(&award.award_system, year, &award.category, grade, entry)).ok()?;
    let prefix = award.identifier_type;
    let key = format!("{prefix}:{tuple}");
    if key.chars().count() > 320 {
        Some(format!(
            "{prefix}:sha256:{}",
            share_storage::sha256_hex(key.as_bytes())
        ))
    } else {
        Some(key)
    }
}

// Registered archive IDs contain evidence unavailable from a bare file
// row. Validate each component before using a suffix as a local sequence.
fn check_locator(award: &mut Award, source: &str) -> Result<(), AwardError> {
    let id = award.source_record_key.as_str();
    if source == "most_award" && id.contains(':') {
        let mut parts = id.splitn(3, ':');
        let y = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .ok_or(Identity)?;
        let category = parts.next().ok_or(Identity)?;
        let code = parts.next().ok_or(Identity)?;
        let historical_alias =
            category == "国家科技进步奖" && award.category == "国家科学技术进步奖";
        if award.award_year.is_some_and(|year| year != y)
            || (!historical_alias && category != award.category)
            || award
                .official_entry_id
                .as_deref()
                .is_some_and(|v| v != code)
        {
            return Err(Identity);
        }
    }
    if source == "cie_award" {
        // The CIE list supplies only row numbers. No independent official
        // project code is present in this adapter.
        if award.official_entry_id.is_some() {
            return Err(Identity);
        }
        if id.contains(':') {
            let mut parts = id.splitn(4, ':');
            let y = parts
                .next()
                .and_then(|v| v.parse::<i32>().ok())
                .ok_or(Identity)?;
            let category = parts.next().ok_or(Identity)?;
            let grade = parts.next().ok_or(Identity)?;
            let seq = parts.next().ok_or(Identity)?;
            if award.award_year.is_some_and(|year| year != y)
                || category != award.category
                || award.grade.as_deref().is_some_and(|g| g != grade)
                || award.local_sequence.as_deref().is_some_and(|v| v != seq)
            {
                return Err(Identity);
            }
            award.local_sequence = Some(seq.into());
        }
        if let Some(seq) = &award.local_sequence
            && (seq.len() > 100
                || !seq.bytes().all(|b| b.is_ascii_digit())
                || seq.bytes().all(|b| b == b'0'))
        {
            return Err(Identity);
        }
    }
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedEntry {
    name: String,
}

fn column(
    row: &SourceRecord,
    names: &[&str],
    raw: Option<&str>,
    limit: usize,
) -> Result<Vec<String>, AwardError> {
    if let Some(entries) = field(row, names)? {
        return entries
            .as_array()
            .ok_or(InvalidRecord)?
            .iter()
            .map(|entry| {
                if let Some(s) = entry.as_str() {
                    return bounded(s, limit);
                }
                let value: NamedEntry =
                    serde::Deserialize::deserialize(entry).map_err(|_| InvalidRecord)?;
                bounded(&value.name, limit)
            })
            .collect();
    }
    let Some(s) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    // Never split on whitespace within a display name or punctuation
    // inside an organization's parenthesized designation.
    let mut depth = 0usize;
    let mut result = Vec::new();
    let mut start = 0;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' | '（' => depth += 1,
            ')' | '）' => depth = depth.checked_sub(1).ok_or(InvalidRecord)?,
            '，' | ',' | ';' | '；' | '、' if depth == 0 => {
                result.push(bounded(&s[start..i], limit)?);
                start = i + ch.len_utf8();
            }
            _ => (),
        }
    }
    if depth != 0 {
        return Err(InvalidRecord);
    }
    result.push(bounded(&s[start..], limit)?);
    Ok(result)
}

pub fn clean_award(row: &SourceRecord, current_year: i32) -> Result<Award, AwardError> {
    if row.kind != AchievementType::Award || row.data_scope == DataScope::Mixed {
        return Err(InvalidRecord);
    }
    if row.source == "nobel" || flag(row, "personal_award")? {
        return Err(OutOfScope);
    }
    let category = text(row, &["award_category", "category"], 200)?.ok_or(InvalidRecord)?;
    if matches!(category.as_str(), "创新成就奖(个人)" | "青年科学家奖") {
        return Err(OutOfScope);
    }
    let source = row.source.as_str();
    let registered = match source {
        "most_award" => Some(MOST),
        "cie_award" => Some(CIE),
        _ => None,
    };
    let supplied = text(row, &["award_system"], 300)?;
    let award_system = match (registered, supplied) {
        (Some(name), Some(value)) if value != name => return Err(Identity),
        (Some(name), _) => name.into(),
        (None, Some(name)) => name,
        _ => return Err(Identity),
    };
    let award_year = field(row, &["award_year"])?.and_then(year);
    let source_record_key = row.source_record_id.as_str();
    if source_record_key.trim().is_empty()
        || source_record_key.contains('\0')
        || source_record_key.chars().count() > 500
    {
        return Err(Identity);
    }
    let announcement_url = raw(row, &["announcement_url"])?
        .or(row.source_url.as_deref())
        .filter(|url| public_host(url).is_some() && !url.contains('\0'))
        .ok_or(InvalidRecord)?;
    // A PDF or directory URL identifies the entire list, even when
    // different page fragments are attached.
    if [Some(announcement_url), row.source_url.as_deref()]
        .into_iter()
        .flatten()
        .any(|url| url.split('#').next() == source_record_key.trim().split('#').next())
    {
        return Err(Identity);
    }
    let announcement_date = announcement(
        field(row, &["announcement_date"])?,
        raw(row, &["announcement_date_precision"])?,
        current_year,
    );
    let persons_raw = raw(row, &["persons_raw"])?;
    let merged = (award_system == CIE && category == "自然科学奖") || flag(row, "merged_cells")?;
    let (recipients, completing_organizations) = if merged {
        (Vec::new(), Vec::new())
    } else {
        (
            column(row, &["recipients", "persons"], persons_raw, 200)?,
            column(
                row,
                &["completing_organizations"],
                raw(row, &["organizations_raw"])?,
                300,
            )?,
        )
    };
    let mut award = Award {
        source_record_key: source_record_key.into(),
        primary_identifier: None,
        normalized_title: bounded(&row.title, 500)?,
        data_scope: row.data_scope,
        award_system,
        award_year,
        category,
        grade: text(row, &["grade"], 100)?,
        official_entry_id: identifier(row, &["project_code", "official_entry_id"], 200)?,
        local_sequence: identifier(row, &["local_sequence"], 100)?,
        identifier_type: "unknown",
        issuer: text(row, &["issuer"], 300)?,
        announcement_date,
        announcement_url: announcement_url.into(),
        release_status: release_status(row)?,
        recipients,
        completing_organizations,
        persons_raw: persons_raw.map(str::to_owned),
        needs_review: award_year.is_none_or(|year| year > current_year)
            || announcement_date == SourceDate::NeedsReview,
    };
    check_locator(&mut award, source)?;
    award.identifier_type = if award.official_entry_id.is_some() {
        "official"
    } else if award.local_sequence.is_some() {
        "local"
    } else {
        "unknown"
    };
    if raw(row, &["identifier_type"])?.is_some_and(|t| t != award.identifier_type) {
        return Err(Identity);
    }
    award.primary_identifier = primary(&award);
    award.needs_review |= award.primary_identifier.is_none();
    Ok(award)
}

#[cfg(test)]
#[path = "award_tests.rs"]
mod tests;
