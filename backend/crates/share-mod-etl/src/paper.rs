//! DI07–DI08 and SP01 paper normalization. The input remains unmodified.
use crate::envelope::SourceRecord;
use chrono::{Datelike, NaiveDate};
use serde_json::{Map, Value};
use share_domain::AchievementType;
use unicode_normalization::UnicodeNormalization;

pub use crate::normalize::SourceDate as PublicationDate;
use crate::normalize::normalize;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Institution {
    pub name: String,
    pub source_id: Option<String>,
    pub ror: Option<String>,
}

#[derive(Debug)]
pub struct Author {
    pub order: usize,
    pub raw_name: String,
    pub normalized_name: String,
    pub source_author_key: Option<String>,
    pub orcid: Option<String>,
    pub institutions: Vec<Institution>,
}

#[derive(Debug)]
pub struct Paper {
    pub source_record_key: String,
    pub source_version: Option<String>,
    pub normalized_title: String,
    pub paper_kind: &'static str,
    pub date: PublicationDate,
    pub doi: Option<String>,
    pub venue: Option<String>,
    pub authors: Vec<Author>,
    pub raw_keywords: Vec<String>,
    pub keywords: Vec<String>,
    pub keyword_rule_version: &'static str,
    pub topics: Vec<Value>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PaperError {
    UnsupportedType,
    InvalidTitle,
    InvalidAuthor,
    InvalidInstitution,
    InvalidKeyword,
    InvalidVenue,
    InvalidTopic,
}

fn folded(text: &str) -> String {
    caseless::default_case_fold_str(&normalize(text))
}

fn doi(raw: &str) -> Option<String> {
    let normalized = raw.trim().nfkc().collect::<String>().to_lowercase();
    let key = normalized
        .strip_prefix("https://doi.org/")
        .or_else(|| normalized.strip_prefix("doi:"))
        .unwrap_or(&normalized)
        .trim();
    let (registrant, suffix) = key.strip_prefix("10.")?.split_once('/')?;
    (registrant.len() >= 4
        && registrant.bytes().all(|c| c.is_ascii_digit())
        && !suffix.is_empty()
        && !suffix.chars().any(char::is_whitespace)
        && key.chars().count() <= 255
        && !key.contains('\0'))
    .then(|| key.to_owned())
}

pub(crate) fn source_identity(row: &SourceRecord) -> (String, Option<String>) {
    let id = row.source_record_id.as_str();
    if row.source == "arxiv"
        && let Some((key, digits)) = id.rsplit_once('v')
        && !key.is_empty()
        && !digits.is_empty()
        && digits.bytes().all(|c| c.is_ascii_digit())
    {
        return (key.into(), Some(format!("v{digits}")));
    }
    (id.into(), None)
}

// Dates without a day are not padded to January 1 or the first of a month.
fn parse_date(value: &Value) -> Option<PublicationDate> {
    use PublicationDate::*;
    if value.is_object() {
        let parts = value.pointer("/date-parts/0")?.as_array()?;
        let year = i32::try_from(parts.first()?.as_i64()?).ok()?;
        return match parts.as_slice() {
            [_] => Some(Year(year)),
            [_, month] => Some(Month(year, u32::try_from(month.as_u64()?).ok()?)),
            [_, month, day] => NaiveDate::from_ymd_opt(
                year,
                u32::try_from(month.as_u64()?).ok()?,
                u32::try_from(day.as_u64()?).ok()?,
            )
            .map(Day),
            _ => None,
        };
    }
    let text = value.as_str()?;
    match text.len() {
        4 => Some(Year(text.parse().ok()?)),
        7 => {
            let (year, month) = text.split_once('-')?;
            Some(Month(year.parse().ok()?, month.parse().ok()?))
        }
        10 => text.parse::<NaiveDate>().ok().map(Day),
        _ => chrono::DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|d| Day(d.date_naive())),
    }
}

fn publication_date(fields: &Map<String, Value>, current_year: i32) -> PublicationDate {
    use PublicationDate::*;
    let first = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| fields.get(*key).filter(|v| !v.is_null()))
    };
    let year = match first(&["publication_year", "year", "pubYear"]) {
        None => None,
        Some(v) => match v
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .or_else(|| v.as_str()?.parse::<i32>().ok())
        {
            Some(y) => Some(y),
            None => return NeedsReview,
        },
    };
    let date = match first(&["publication_date", "published_on", "published", "date"]) {
        Some(value) => parse_date(value).unwrap_or(NeedsReview),
        None => year.map_or(Unknown, Year),
    };
    let found = match date {
        Year(y) => y,
        Month(y, m) if (1..=12).contains(&m) => y,
        Day(d) => d.year(),
        Unknown => return Unknown,
        _ => return NeedsReview,
    };
    if !(1000..=9999).contains(&found) || found > current_year || year.is_some_and(|y| y != found) {
        NeedsReview
    } else {
        date
    }
}

fn list(value: Option<&Value>, err: PaperError) -> Result<&[Value], PaperError> {
    match value {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        _ => Err(err),
    }
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

fn institutions(byline: &Value) -> Result<Vec<Institution>, PaperError> {
    let groups = byline
        .get("institutions")
        .or_else(|| byline.get("affiliation"))
        .or_else(|| byline.pointer("/authorAffiliationDetailsList/authorAffiliation"));
    let mut result = Vec::new();
    for entry in list(groups, PaperError::InvalidInstitution)? {
        let name = nonempty(entry)
            .or_else(|| nonempty(&entry["display_name"]))
            .or_else(|| nonempty(&entry["name"]))
            .or_else(|| nonempty(&entry["affiliation"]))
            .ok_or(PaperError::InvalidInstitution)?;
        // Free-form contact details stay in the source, never become institution names.
        if name.contains('@') {
            continue;
        }
        if name.chars().count() > 300 || name.contains('\0') {
            return Err(PaperError::InvalidInstitution);
        }
        result.push(Institution {
            name: name.into(),
            source_id: nonempty(&entry["id"]).map(str::to_owned),
            ror: nonempty(&entry["ror"]).map(str::to_owned),
        });
    }
    Ok(result)
}

pub fn normalize_orcid(raw: &str) -> Option<String> {
    let mut id = raw.trim();
    for prefix in ["https://orcid.org/", "http://orcid.org/"] {
        if let Some((host, rest)) = id.split_at_checked(prefix.len())
            && host.eq_ignore_ascii_case(prefix)
        {
            id = rest.trim();
            break;
        }
    }
    (id.len() == 19
        && id.bytes().enumerate().all(|(pos, byte)| match pos {
            4 | 9 | 14 => byte == b'-',
            18 => byte.is_ascii_digit() || matches!(byte, b'x' | b'X'),
            _ => byte.is_ascii_digit(),
        }))
    .then(|| id.to_ascii_uppercase())
}

fn author(byline: &Value, order: usize) -> Result<Author, PaperError> {
    let person = byline.get("author").unwrap_or(byline);
    let raw_name = nonempty(&byline["raw_author_name"])
        .or_else(|| nonempty(person))
        .or_else(|| nonempty(&person["display_name"]))
        .or_else(|| nonempty(&person["name"]))
        .or_else(|| nonempty(&person["fullName"]))
        .map(str::to_owned)
        .unwrap_or_else(|| {
            [nonempty(&person["given"]), nonempty(&person["family"])]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        });
    let source_author_key = nonempty(&person["id"]).map(str::to_owned);
    if raw_name.is_empty()
        || raw_name.contains('\0')
        || raw_name.chars().count() > 200
        || source_author_key
            .as_deref()
            .is_some_and(|id| id.chars().count() > 300 || id.contains('\0'))
    {
        return Err(PaperError::InvalidAuthor);
    }
    // This is source evidence only. Identity confirmation belongs to the mapping step.
    let orcid = nonempty(&person["orcid"])
        .or_else(|| nonempty(&person["ORCID"]))
        .or_else(|| {
            if person["authorId"]["type"] == "ORCID" {
                nonempty(&person["authorId"]["value"])
            } else {
                None
            }
        })
        .and_then(normalize_orcid);
    Ok(Author {
        order,
        normalized_name: folded(&raw_name),
        raw_name,
        source_author_key,
        orcid,
        institutions: institutions(byline)?,
    })
}

fn keywords(value: Option<&Value>) -> Result<(Vec<String>, Vec<String>), PaperError> {
    let mut raw = Vec::new();
    let mut keys = Vec::new();
    for v in list(value, PaperError::InvalidKeyword)? {
        let word = v
            .as_str()
            .or_else(|| v["display_name"].as_str())
            .ok_or(PaperError::InvalidKeyword)?;
        raw.push(word.into());
        let key = folded(word);
        if key.is_empty() || keys.contains(&key) {
            continue;
        }
        if key.chars().count() > 100 || key.contains('\0') || keys.len() == 50 {
            return Err(PaperError::InvalidKeyword);
        }
        keys.push(key);
    }
    Ok((raw, keys))
}

pub fn clean_paper(row: &SourceRecord, current_year: i32) -> Result<Paper, PaperError> {
    if row.kind != AchievementType::Paper {
        return Err(PaperError::UnsupportedType);
    }
    let f = &row.source_fields;
    let paper_kind = match f
        .get("type")
        .or_else(|| f.get("paper_kind"))
        .and_then(Value::as_str)
    {
        Some("article" | "journal-article" | "review") => "article",
        Some("proceedings-article" | "conference-paper") => "conference-paper",
        Some("preprint") => "preprint",
        None if row.source == "arxiv" => "preprint",
        None if row.source == "europepmc" => "article",
        _ => return Err(PaperError::UnsupportedType),
    };
    let normalized_title = normalize(&row.title);
    if normalized_title.is_empty()
        || normalized_title.chars().count() > 500
        || row.title.contains('\0')
    {
        return Err(PaperError::InvalidTitle);
    }
    let doi = f
        .get("doi")
        .and_then(nonempty)
        .or_else(|| {
            if row.source == "crossref" {
                Some(
                    f.get("id")
                        .and_then(nonempty)
                        .unwrap_or(&row.source_record_id),
                )
            } else {
                None
            }
        })
        .and_then(doi);
    let venue = f
        .get("venue")
        .or_else(|| f.get("primary_location")?.pointer("/source/display_name"))
        .or_else(|| f.get("journalInfo")?.pointer("/journal/title"))
        .and_then(nonempty)
        .map(normalize);
    if venue
        .as_deref()
        .is_some_and(|s| s.chars().count() > 500 || s.contains('\0'))
    {
        return Err(PaperError::InvalidVenue);
    }
    let bylines = f
        .get("authorships")
        .or_else(|| row.fields.get("authors"))
        .or_else(|| f.get("authors"))
        .or_else(|| f.get("authorList")?.get("author"));
    let authors = list(bylines, PaperError::InvalidAuthor)?
        .iter()
        .enumerate()
        .map(|(i, v)| author(v, i + 1))
        .collect::<Result<_, _>>()?;
    let (source_record_key, source_version) = source_identity(row);
    let (raw_keywords, keywords) = keywords(f.get("keywords"))?;
    Ok(Paper {
        source_record_key,
        source_version,
        normalized_title,
        paper_kind,
        date: publication_date(f, current_year),
        doi,
        venue,
        authors,
        raw_keywords,
        keywords,
        keyword_rule_version: "kw-v1",
        topics: list(f.get("topics"), PaperError::InvalidTopic)?.to_vec(),
    })
}

#[cfg(test)]
#[path = "paper_tests.rs"]
mod tests;
