//! A checkpoint is scoped to one registered API query. A subpage can only
//! resume against the same ordered response and the same outgoing cursor.
use super::{Failure, Page, Task};
use crate::{
    batch::InputStamp, envelope::SourceRecord, nsf, openalex, source::PreparedSource,
    transport::FetchError,
};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use share_core::AppState;
use share_storage::sha256_hex;

enum Query {
    Works(openalex::Window),
    Awards(String),
}

// The externally tagged enum requires exactly one key, even when a second
// filter is explicitly null.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum WorksScope {
    PublicationYear(u16),
    FromUpdatedDate(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AwardsScope {
    keyword: String,
}

fn scope(code: &str, stamp: &InputStamp) -> Result<Query, Failure> {
    if stamp.data_scope != "real" {
        return Err(Failure::Scope);
    }
    if !(1..=1000).contains(&stamp.batch_size) {
        return Err(Failure::InvalidInput);
    }
    match code {
        "openalex" => {
            let filter: WorksScope = serde_json::from_value(stamp.scope_params.clone())
                .map_err(|_| Failure::InvalidInput)?;
            let window = match filter {
                WorksScope::PublicationYear(year @ 1000..=9999) => {
                    openalex::Window::PublicationYear(year)
                }
                WorksScope::FromUpdatedDate(s) => {
                    let date = s.parse::<NaiveDate>().map_err(|_| Failure::InvalidInput)?;
                    if s.len() != 10 || date.to_string() != s {
                        return Err(Failure::InvalidInput);
                    }
                    openalex::Window::UpdatedSince(date)
                }
                _ => return Err(Failure::InvalidInput),
            };
            Ok(Query::Works(window))
        }
        "nsf" => {
            let AwardsScope { keyword } = serde_json::from_value(stamp.scope_params.clone())
                .map_err(|_| Failure::InvalidInput)?;
            if keyword.trim().is_empty() || keyword.contains('\0') {
                return Err(Failure::InvalidInput);
            }
            Ok(Query::Awards(keyword))
        }
        _ => Err(Failure::InvalidInput),
    }
}

fn digest(value: impl Serialize) -> String {
    sha256_hex(&serde_json::to_vec(&value).expect("JSON API fields"))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint<T> {
    binding: String,
    position: T,
}

fn encode(stamp: &InputStamp, position: impl Serialize) -> String {
    let binding = digest((
        stamp.source_id,
        &stamp.mapping_version,
        &stamp.scope_params,
        &position,
    ));
    serde_json::to_string(&Checkpoint { binding, position }).expect("API position")
}

fn decode<T: DeserializeOwned + Serialize>(stamp: &InputStamp, cursor: &str) -> Result<T, Failure> {
    let saved: Checkpoint<T> = serde_json::from_str(cursor).map_err(|_| Failure::InvalidCursor)?;
    // Also catches a missing nullable field or accidental cursor corruption.
    if encode(stamp, &saved.position) != cursor {
        return Err(Failure::InvalidCursor);
    }
    Ok(saved.position)
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    token: Option<String>,
    offset: usize,
    digest: Option<String>,
}

fn valid_token(s: &str) -> bool {
    !s.is_empty() && s != "*" && s.bytes().all(|b| b.is_ascii_graphic())
}

fn work_position(stamp: &InputStamp, cursor: Option<&str>) -> Result<Position, Failure> {
    let Some(cursor) = cursor else {
        return Ok(Position::default());
    };
    let pos: Position = decode(stamp, cursor)?;
    if pos.token.as_deref().is_some_and(|t| !valid_token(t))
        || (pos.offset == 0 && pos.token.is_none())
        || pos.offset >= 100
        || (pos.offset > 0) != pos.digest.is_some()
    {
        return Err(Failure::InvalidCursor);
    }
    Ok(pos)
}

fn nsf_offset(stamp: &InputStamp, cursor: Option<&str>) -> Result<u32, Failure> {
    let Some(cursor) = cursor else { return Ok(1) };
    let offset = decode::<u32>(stamp, cursor)?;
    if offset <= 1 {
        return Err(Failure::InvalidCursor);
    }
    Ok(offset)
}

fn edition(row: &SourceRecord) -> String {
    if row.source == "openalex"
        && let Some(s) = row
            .source_fields
            .get("updated_date")
            .and_then(|v| v.as_str())
        && (s.parse::<NaiveDate>().is_ok()
            || s.parse::<NaiveDateTime>().is_ok()
            || DateTime::parse_from_rfc3339(s).is_ok())
    {
        return s.to_owned();
    }
    digest(&row.source_fields)
}

fn prepare(records: &[SourceRecord], cursor: Option<String>, basis: &str) -> Result<Page, Failure> {
    let at = Utc::now();
    let rows = records
        .iter()
        .map(|row| {
            PreparedSource::from_record(row, &edition(row), basis, at)
                .map_err(|_| Failure::Fetch(FetchError::InvalidResponse))
        })
        .collect::<Result<_, _>>()?;
    Ok(Page {
        rows,
        last: cursor.is_none(),
        cursor,
    })
}

fn work_page(
    stamp: &InputStamp,
    pos: Position,
    page: openalex::Page,
    basis: &str,
) -> Result<Page, Failure> {
    if page.next_cursor.as_deref().is_some_and(|s| !valid_token(s)) {
        return Err(Failure::Fetch(FetchError::InvalidResponse));
    }
    let len = page.records.len();
    let end = (pos.offset + stamp.batch_size as usize).min(len);
    let mut next = page.next_cursor.as_ref().map(|token| Position {
        token: Some(token.clone()),
        ..Position::default()
    });
    if pos.offset > 0 || end < len {
        // The adapter retains every selected field (including ID and title).
        let fields = page
            .records
            .iter()
            .map(|r| &r.source_fields)
            .collect::<Vec<_>>();
        let current = digest((fields, &page.next_cursor));
        if pos.offset >= len || pos.digest.is_some_and(|d| d != current) {
            return Err(Failure::InvalidCursor);
        }
        if end < len {
            next = Some(Position {
                token: pos.token,
                offset: end,
                digest: Some(current),
            });
        }
    }
    prepare(
        &page.records[pos.offset..end],
        next.map(|p| encode(stamp, p)),
        basis,
    )
}

fn nsf_page(stamp: &InputStamp, page: nsf::Page, basis: &str) -> Result<Page, Failure> {
    prepare(
        &page.records,
        page.next_offset.map(|n| encode(stamp, n)),
        basis,
    )
}

pub(super) async fn read(
    state: &AppState,
    task: &Task,
    cursor: Option<&str>,
) -> Result<Page, Failure> {
    let stamp = &task.stamp;
    match scope(task.registration.adapter(), stamp)? {
        Query::Works(window) => {
            let position = work_position(stamp, cursor)?;
            let mut adapter = openalex::OpenAlex::new(
                state,
                &task.registration.allowed_hosts,
                &task.registration.entrypoints,
            )
            .map_err(Failure::Fetch)?;
            adapter.clock.defer_rate_limits = true;
            let page = adapter
                .read_page(window, position.token.as_deref())
                .await
                .map_err(Failure::Fetch)?;
            work_page(stamp, position, page, &task.use_basis)
        }
        Query::Awards(keyword) => {
            let offset = nsf_offset(stamp, cursor)?;
            let mut adapter = nsf::Nsf::new(
                &task.registration.allowed_hosts,
                &task.registration.entrypoints,
                &keyword,
                stamp.batch_size as u32,
            )
            .map_err(Failure::Fetch)?;
            adapter.clock.defer_rate_limits = true;
            let page = adapter.read_page(offset).await.map_err(Failure::Fetch)?;
            nsf_page(stamp, page, &task.use_basis)
        }
    }
}

#[cfg(test)]
#[path = "worker_api_tests.rs"]
mod tests;
