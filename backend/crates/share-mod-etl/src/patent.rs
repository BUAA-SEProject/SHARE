//! DI07, DI08 and DI30. Each row describes one version of an application.
use crate::envelope::SourceRecord;
use crate::normalize::normalize;
use chrono::{Datelike, NaiveDate};
use serde_json::Value;
use share_domain::{AchievementType, DataScope};

#[derive(Debug, PartialEq, Eq)]
pub enum PatentError {
    UnsupportedType,
    PendingLink,
    InvalidTitle,
    InvalidApplication,
    InvalidPublication,
    InvalidInventor,
    Conflict,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReviewReason {
    PublicationKind,
    GrantDate,
    GrantEvidence,
    InvalidDate,
}

#[derive(Debug)]
pub struct PublicationVersion {
    pub office: String,
    pub publication_number: String,
    pub kind_code: Option<String>,
    pub published_on: Option<NaiveDate>,
    pub is_grant: bool,
}

#[derive(Debug)]
pub struct Patent {
    pub primary_identifier: String,
    pub source_record_key: String,
    pub data_scope: DataScope,
    pub normalized_title: String,
    pub application_number: String,
    pub patent_kind: &'static str,
    pub applied_on: Option<NaiveDate>,
    pub granted_on: Option<NaiveDate>,
    pub grant_evidence_url: Option<String>,
    pub inventors: Vec<String>,
    pub review_reasons: Vec<ReviewReason>,
    pub supplement_only: bool,
    pub version: PublicationVersion,
}

impl Patent {
    /// A necessary condition for publication. The batch still checks source
    /// registration, identity conflicts and existing governance decisions.
    pub fn can_publish(&self) -> bool {
        !self.supplement_only && self.version.is_grant && self.review_reasons.is_empty()
    }
}

// The original source row remains untouched. Never let a vendor attribute
// silently override a conflicting value from an exchange extension.
fn field<'a>(row: &'a SourceRecord, names: &[&str]) -> Result<Option<&'a Value>, PatentError> {
    let mut value = None;
    for name in names {
        for map in [&row.fields, &row.source_fields] {
            if let Some(v) = map.get(*name) {
                if value.is_some_and(|other| other != v) {
                    return Err(PatentError::Conflict);
                }
                value = Some(v);
            }
        }
    }
    Ok(value)
}

fn text<'a>(row: &'a SourceRecord, names: &[&str]) -> Result<Option<&'a str>, PatentError> {
    match field(row, names)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim()).filter(|v| !v.is_empty())),
        _ => Err(PatentError::Conflict),
    }
}

pub(crate) fn office_and_application(row: &SourceRecord) -> Result<(String, String), PatentError> {
    use PatentError::*;
    let raw = text(row, &["application_number_raw", "application_number"])?
        .ok_or(PendingLink)?
        .to_ascii_uppercase();
    let declared = text(row, &["office"])?.map(str::to_ascii_uppercase);
    let domestic = matches!(row.source.as_str(), "dicp_patents" | "nhri_patents");
    let country = if domestic {
        if declared.as_deref().is_some_and(|o| o != "CN") {
            return Err(Conflict);
        }
        "CN"
    } else {
        declared
            .as_deref()
            .or_else(|| raw.get(..2))
            .ok_or(InvalidApplication)?
    };
    if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(InvalidApplication);
    }
    let number = match country {
        "CN" => {
            let n = raw.strip_prefix("CN").unwrap_or(&raw).trim();
            // The Google export appends the application document kind after
            // the check digit. No other adapter is allowed to strip it.
            let n = if row.source == "google_patents" {
                n.strip_suffix('A').unwrap_or(n)
            } else {
                n
            };
            let digits = n.get(..12).ok_or(InvalidApplication)?;
            let suffix = n[12..].strip_prefix('.').unwrap_or(&n[12..]);
            if !digits.bytes().all(|b| b.is_ascii_digit())
                || !matches!(suffix.as_bytes(), [b'0'..=b'9' | b'X'])
            {
                return Err(InvalidApplication);
            }
            format!("{digits}.{suffix}")
        }
        "US" => {
            let n = raw
                .strip_prefix("US")
                .unwrap_or(&raw)
                .replace(['/', ',', ' ', '-'], "");
            if !n.bytes().all(|b| b.is_ascii_digit()) {
                return Err(InvalidApplication);
            }
            n
        }
        _ => raw.replace(' ', ""),
    };
    if !(1..=64).contains(&number.chars().count()) || number.chars().any(char::is_control) {
        return Err(InvalidApplication);
    }
    Ok((country.to_owned(), number))
}

// Lens 的中国发明授权公告使用 B1 或 B2 后缀，规范文献种类统一为 B。
pub(crate) fn lens_kind<'a>(office: &str, kind: &'a str) -> &'a str {
    match (office, kind) {
        ("CN", "B1" | "B2") => "B",
        _ => kind,
    }
}

fn announcement(row: &SourceRecord, office: &str) -> Result<(String, Option<String>), PatentError> {
    use PatentError::*;
    let single = text(row, &["publication_number_raw", "publication_number"])?;
    let raw = match field(row, &["publication_numbers"])? {
        None | Some(Value::Null) => single.ok_or(InvalidPublication)?,
        Some(Value::Array(list)) if list.len() == 1 => {
            let item = list[0].as_str().ok_or(InvalidPublication)?;
            if single.is_some_and(|s| s != item) {
                return Err(Conflict);
            }
            item
        }
        _ => return Err(InvalidPublication),
    };
    let value = raw.trim().to_ascii_uppercase();
    let local = value.strip_prefix(office).unwrap_or(&value);
    if !local.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(if local.starts_with(|c: char| c.is_ascii_uppercase()) {
            Conflict
        } else {
            InvalidPublication
        });
    }
    let kind = local.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = &local[..local.len() - kind.len()];
    // Guard the fixed format of the registered DICP grant list. Do not
    // extrapolate a domestic list's number width to other offices.
    if digits.bytes().all(|v| v == b'0') || (row.source == "dicp_patents" && digits.len() != 9) {
        return Err(InvalidPublication);
    }
    let kind = if row.source == "lens_patents" {
        lens_kind(office, kind)
    } else {
        kind
    };
    let supplied = text(row, &["kind_code"])?.map(str::to_ascii_uppercase);
    if !kind.is_empty() && supplied.as_deref().is_some_and(|s| s != kind) {
        return Err(Conflict);
    }
    let code = if kind.is_empty() {
        supplied
    } else {
        Some(kind.to_owned())
    };
    if let Some(s) = code.as_deref()
        && !matches!(s.as_bytes(), [b'A'..=b'Z'] | [b'A'..=b'Z', b'0'..=b'9'])
    {
        return Err(InvalidPublication);
    }
    let publication = format!("{office}{digits}{}", code.as_deref().unwrap_or_default());
    if publication.len() > 64
        || (row.source == "google_patents" && row.source_record_id != publication)
    {
        return Err(InvalidPublication);
    }
    Ok((publication, code))
}

fn invention_type(
    row: &SourceRecord,
    office: &str,
    application: &str,
) -> Result<&'static str, PatentError> {
    let inferred = if office == "CN" {
        match application.as_bytes()[4] {
            b'1' | b'8' => "invention",
            b'2' | b'9' => "utility_model",
            b'3' => "design",
            _ => "unknown",
        }
    } else {
        "unknown"
    };
    let declared = match text(row, &["patent_kind"])? {
        Some("invention") => "invention",
        Some("utility_model") => "utility_model",
        Some("design") => "design",
        Some("unknown") | None => return Ok(inferred),
        _ => return Err(PatentError::UnsupportedType),
    };
    if inferred != "unknown" && declared != inferred {
        return Err(PatentError::Conflict);
    }
    Ok(declared)
}

fn inventors(row: &SourceRecord) -> Result<Vec<String>, PatentError> {
    use PatentError::InvalidInventor;
    let names: Vec<&str> = match field(row, &["persons", "inventors"])? {
        Some(Value::Array(people)) => people
            .iter()
            .map(|v| {
                v.as_str()
                    .or_else(|| v["name"].as_str())
                    .ok_or(InvalidInventor)
            })
            .collect::<Result<_, _>>()?,
        None | Some(Value::Null) => text(row, &["persons_raw"])?
            .map(|s| s.split(['，', ',', ';', '；']).collect())
            .unwrap_or_default(),
        _ => return Err(InvalidInventor),
    };
    names
        .into_iter()
        .map(|name| {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 200 || name.contains('\0') {
                return Err(InvalidInventor);
            }
            Ok(name.to_owned())
        })
        .collect()
}

fn date(
    value: Option<&Value>,
    current_year: i32,
    reasons: &mut Vec<ReviewReason>,
) -> Option<NaiveDate> {
    let v = match value? {
        Value::Null => return None,
        Value::Array(items) if items.len() == 1 => &items[0],
        v => v,
    };
    let parsed = v
        .as_str()
        .filter(|s| s.len() == 10)
        .and_then(|s| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .or_else(|_| NaiveDate::parse_from_str(s, "%Y.%m.%d"))
                .ok()
        })
        .filter(|d| (1000..=9999).contains(&d.year()) && d.year() <= current_year);
    if parsed.is_none() && !reasons.contains(&ReviewReason::InvalidDate) {
        reasons.push(ReviewReason::InvalidDate);
    }
    parsed
}

pub fn clean_patent(row: &SourceRecord, current_year: i32) -> Result<Patent, PatentError> {
    if row.kind != AchievementType::Patent
        || text(row, &["type"])?.is_some_and(|value| value != "patent")
    {
        return Err(PatentError::UnsupportedType);
    }
    let (office, application_number) = office_and_application(row)?;
    let normalized_title = normalize(&row.title);
    if normalized_title.is_empty()
        || normalized_title.contains('\0')
        || normalized_title.chars().count() > 500
    {
        return Err(PatentError::InvalidTitle);
    }
    let primary_identifier = match office.as_str() {
        "CN" | "US" => format!("{office}:{application_number}"),
        _ => format!(
            "{office}:{}:{}:{application_number}",
            row.source.len(),
            row.source
        ),
    };
    let source_record_key = if row.source == "dicp_patents" {
        application_number.clone()
    } else {
        row.source_record_id.clone()
    };
    let (publication_number, kind_code) = announcement(row, &office)?;
    let patent_kind = invention_type(row, &office, &application_number)?;
    let mut review_reasons = Vec::new();
    let grant_code = matches!(
        (office.as_str(), kind_code.as_deref(), patent_kind),
        ("CN", Some("B"), "invention")
            | ("CN", Some("U"), "utility_model")
            | ("CN", Some("S"), "design")
            | ("US", Some("B1" | "B2"), _)
    );
    if !grant_code {
        review_reasons.push(ReviewReason::PublicationKind);
    }
    let applied_on = date(
        field(row, &["application_date", "applied_on", "filing_date"])?,
        current_year,
        &mut review_reasons,
    );
    let granted_on = date(
        field(row, &["grant_date", "granted_on"])?,
        current_year,
        &mut review_reasons,
    );
    if granted_on.is_none()
        || !matches!(
            field(row, &["granted_on_precision"])?.map(Value::as_str),
            None | Some(Some("day"))
        )
    {
        review_reasons.push(ReviewReason::GrantDate);
    }
    // A disclosure date is not a verified grant date. Only a listed grant
    // can supply its announcement date in the absence of a separate value.
    let publication = field(row, &["published_on", "grant_publication_date"])?;
    let published_on = match publication {
        None if grant_code && row.source == "dicp_patents" => granted_on,
        _ => date(publication, current_year, &mut review_reasons),
    };
    if let Some(applied) = applied_on
        && [granted_on, published_on]
            .into_iter()
            .flatten()
            .any(|day| day < applied)
        && !review_reasons.contains(&ReviewReason::InvalidDate)
    {
        review_reasons.push(ReviewReason::InvalidDate);
    }
    let grant_evidence_url = match field(row, &["grant_evidence_url"])? {
        None if row.source == "dicp_patents" => row
            .source_url
            .as_deref()
            .filter(|s| s.split('#').next() == Some("https://105.dicp.ac.cn/yjcg/zlxx.htm")),
        Some(value) => value.as_str(),
        _ => None,
    }
    .filter(|s| crate::scholar_input::public_host(s).is_some())
    .map(str::to_owned);
    if grant_evidence_url.is_none()
        || !matches!(field(row, &["is_grant"])?, None | Some(Value::Bool(true)))
    {
        review_reasons.push(ReviewReason::GrantEvidence);
    }
    let supplement_only = matches!(row.source.as_str(), "google_patents" | "nhri_patents");
    let version = PublicationVersion {
        office,
        publication_number,
        kind_code,
        published_on,
        is_grant: !supplement_only && review_reasons.is_empty(),
    };
    Ok(Patent {
        primary_identifier,
        source_record_key,
        data_scope: row.data_scope,
        normalized_title,
        application_number,
        patent_kind,
        applied_on,
        granted_on,
        grant_evidence_url,
        inventors: inventors(row)?,
        review_reasons,
        supplement_only,
        version,
    })
}
#[cfg(test)]
#[path = "patent_tests.rs"]
mod tests;
