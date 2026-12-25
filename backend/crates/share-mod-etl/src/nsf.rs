//! The NSF Awards API returns research grants (projects), not prizes.
//! Only the transaction owner may commit a returned one-based offset.
use crate::envelope::SourceRecord;
pub use crate::transport::FetchError;
use crate::transport::{self, MAX_PAGE_BYTES, Pacer};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Map, Value};
use share_domain::{AchievementType, DataScope};

const HOST: &str = "api.nsf.gov";
const ENDPOINT: &str = "https://api.nsf.gov/services/v1/awards.json";

pub struct Page {
    pub records: Vec<SourceRecord>,
    pub next_offset: Option<u32>,
    pub total_count: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AwardsResponse {
    response: Awards,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Awards {
    award: Vec<Map<String, Value>>,
    metadata: Metadata,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Metadata {
    offset: u32,
    rpp: u32,
    total_count: Value,
}

fn award_record(fields: Map<String, Value>) -> Result<SourceRecord, FetchError> {
    let id = fields
        .get("id")
        .and_then(Value::as_str)
        .ok_or(FetchError::InvalidResponse)?;
    if id.is_empty()
        || id.len() > 128
        || !id.bytes().all(|b| b.is_ascii_digit())
        || [
            "agency",
            "startDate",
            "expDate",
            "awardeeName",
            "piFirstName",
            "piLastName",
            "fundProgramName",
            "fundsObligatedAmt",
            "estimatedTotalAmt",
        ]
        .iter()
        .any(|name| {
            fields
                .get(*name)
                .is_some_and(|v| !v.is_null() && !v.is_string())
        })
        || fields.get("fundsObligated").is_some_and(|v| {
            !v.is_null()
                && !v
                    .as_array()
                    .is_some_and(|items| items.iter().all(Value::is_string))
        })
    {
        return Err(FetchError::InvalidResponse);
    }
    // Explicitly untitled rows stay available for per-record quarantine.
    let title = match fields.get("title") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => String::new(),
        _ => return Err(FetchError::InvalidResponse),
    };
    Ok(SourceRecord {
        source: "nsf".into(),
        source_record_id: id.into(),
        source_url: Some(ENDPOINT.into()),
        kind: AchievementType::Project,
        title,
        data_scope: DataScope::Real,
        source_fields: fields,
        fields: Map::new(),
    })
}

pub fn parse_page(bytes: &[u8], offset: u32, rpp: u32) -> Result<Page, FetchError> {
    if offset == 0 || !(1..=1000).contains(&rpp) {
        return Err(FetchError::InvalidWindow);
    }
    if bytes.len() > MAX_PAGE_BYTES {
        return Err(FetchError::InvalidResponse);
    }
    let payload: AwardsResponse =
        serde_json::from_slice(bytes).map_err(|_| FetchError::InvalidResponse)?;
    let Awards { award, metadata } = payload.response;
    if metadata.offset != offset || metadata.rpp != rpp {
        return Err(FetchError::InvalidResponse);
    }
    // Never advance past a missing row, even when the upstream total
    // changes between requests. Zero matches are valid on the first page.
    let total = metadata
        .total_count
        .as_u64()
        .or_else(|| metadata.total_count.as_str()?.parse::<u64>().ok())
        .ok_or(FetchError::InvalidResponse)?;
    let remaining = total
        .checked_sub(u64::from(offset - 1))
        .ok_or(FetchError::InvalidResponse)?;
    if (remaining == 0 && offset != 1) || award.len() != remaining.min(u64::from(rpp)) as usize {
        return Err(FetchError::InvalidResponse);
    }
    let next_offset = if remaining > u64::from(rpp) {
        Some(offset.checked_add(rpp).ok_or(FetchError::InvalidResponse)?)
    } else {
        None
    };
    let records = award
        .into_iter()
        .map(award_record)
        .collect::<Result<_, _>>()?;
    Ok(Page {
        records,
        next_offset,
        total_count: Some(total),
    })
}

/// One registered source and fixed query per worker. The caller supplies
/// the next uncommitted offset (first page = 1).
pub struct Nsf {
    query: Url,
    rpp: u32,
    pub(crate) clock: Pacer,
}

impl Nsf {
    pub fn new(
        allowed_hosts: &[String],
        entrypoints: &[String],
        keyword: &str,
        rpp: u32,
    ) -> Result<Self, FetchError> {
        if !allowed_hosts
            .iter()
            .any(|host| host.eq_ignore_ascii_case(HOST))
            || !entrypoints.iter().any(|entry| entry == ENDPOINT)
        {
            return Err(FetchError::Unregistered);
        }
        if keyword.trim().is_empty() || keyword.contains('\0') || !(1..=1000).contains(&rpp) {
            return Err(FetchError::InvalidWindow);
        }
        let mut query = Url::parse(ENDPOINT).expect("fixed NSF endpoint");
        query
            .query_pairs_mut()
            .append_pair("keyword", keyword)
            .append_pair("rpp", &rpp.to_string())
            .append_pair(
                "printFields",
                concat!(
                    "id,title,agency,startDate,expDate,awardeeName,piFirstName,piLastName,",
                    "fundProgramName,fundsObligated,fundsObligatedAmt,estimatedTotalAmt"
                ),
            );
        Ok(Self {
            query,
            rpp,
            clock: Pacer::default(),
        })
    }

    async fn read_with(
        &mut self,
        offset: u32,
        send: &mut impl AsyncFnMut(Url) -> Result<Vec<u8>, FetchError>,
    ) -> Result<Page, FetchError> {
        if offset == 0 {
            return Err(FetchError::InvalidWindow);
        }
        let mut url = self.query.clone();
        url.query_pairs_mut()
            .append_pair("offset", &offset.to_string());
        let bytes = self.clock.request(url, send).await?;
        parse_page(&bytes, offset, self.rpp)
    }

    pub async fn read_page(&mut self, offset: u32) -> Result<Page, FetchError> {
        self.read_with(offset, &mut async |url| transport::fetch(HOST, url).await)
            .await
    }
}

#[cfg(test)]
#[path = "nsf_tests.rs"]
mod tests;
