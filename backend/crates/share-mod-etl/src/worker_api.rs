//! A checkpoint is scoped to one registered API query. A subpage can only
//! resume against the same ordered response and the same outgoing cursor.
use super::{Failure, Page, RawStore, Task, archive_row};
use crate::{
    batch::InputStamp, envelope::SourceRecord, lens, nsf, openalex, openalex_awards,
    source::PreparedSource, transport::FetchError,
};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use share_core::AppState;
use share_storage::sha256_hex;

pub(crate) enum Query {
    Works(openalex::Window),
    StructuredWorks(openalex::WorksQuery),
    Projects(openalex_awards::AwardsQuery),
    Patents(lens::LensQuery),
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
    max_records: Option<usize>,
}

fn scope(code: &str, stamp: &InputStamp) -> Result<Query, Failure> {
    if stamp.data_scope != "real" {
        return Err(Failure::Scope);
    }
    if !(1..=1000).contains(&stamp.batch_size) {
        return Err(Failure::InvalidInput);
    }
    parse_scope(code, &stamp.scope_params).map_err(|_| Failure::InvalidInput)
}

pub(crate) fn parse_scope(code: &str, params: &serde_json::Value) -> Result<Query, FetchError> {
    if !params.is_object()
        || params
            .get("keyword")
            .and_then(|v| v.as_str())
            .is_some_and(|s| s.contains('\0'))
    {
        return Err(FetchError::InvalidWindow);
    }
    match code {
        "openalex"
            if params.as_object().is_some_and(|o| {
                o.len() == 1
                    && (o.contains_key("publication_year") || o.contains_key("from_updated_date"))
            }) =>
        {
            let filter: WorksScope =
                serde_json::from_value(params.clone()).map_err(|_| FetchError::InvalidWindow)?;
            let window = match filter {
                WorksScope::PublicationYear(year @ 1000..=9999) => {
                    openalex::Window::PublicationYear(year)
                }
                WorksScope::FromUpdatedDate(s) => {
                    let date = s
                        .parse::<NaiveDate>()
                        .map_err(|_| FetchError::InvalidWindow)?;
                    if s.len() != 10 || date.to_string() != s {
                        return Err(FetchError::InvalidWindow);
                    }
                    openalex::Window::UpdatedSince(date)
                }
                _ => return Err(FetchError::InvalidWindow),
            };
            Ok(Query::Works(window))
        }
        "openalex" => {
            if params.get("from_updated_date").is_some()
                && (params.get("publication_year").is_some()
                    || crate::normalize::iso_day(&params["from_updated_date"]).is_none())
            {
                return Err(FetchError::InvalidWindow);
            }
            let query: openalex::WorksQuery =
                serde_json::from_value(params.clone()).map_err(|_| FetchError::InvalidWindow)?;
            query.filter()?;
            Ok(Query::StructuredWorks(query))
        }
        "openalex_awards" => {
            let query: openalex_awards::AwardsQuery =
                serde_json::from_value(params.clone()).map_err(|_| FetchError::InvalidWindow)?;
            query.filter()?;
            Ok(Query::Projects(query))
        }
        "lens_patents" => {
            let query: lens::LensQuery =
                serde_json::from_value(params.clone()).map_err(|_| FetchError::InvalidWindow)?;
            query.validate()?;
            Ok(Query::Patents(query))
        }
        "nsf" => {
            let AwardsScope {
                keyword,
                max_records,
            } = serde_json::from_value(params.clone()).map_err(|_| FetchError::InvalidWindow)?;
            if keyword.trim().is_empty() || max_records == Some(0) {
                return Err(FetchError::InvalidWindow);
            }
            Ok(Query::Awards(keyword))
        }
        _ => Err(FetchError::InvalidWindow),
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
    #[serde(default, skip_serializing_if = "is_zero")]
    fetched: usize,
    // Lens 的滚动游标不能回读上一页。小批次只保存尚未提交的私有归档引用。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<(String, usize)>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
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
        || pos.offset >= openalex::MAX_WORKS_PAGE_SIZE
        || !pos.pending.is_empty()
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

fn max_records(stamp: &InputStamp) -> Option<usize> {
    usize::try_from(stamp.scope_params["max_records"].as_u64()?).ok()
}

fn capped_total(total: Option<u64>, limit: Option<usize>) -> Option<usize> {
    let total = total?;
    usize::try_from(limit.map_or(total, |n| total.min(n as u64))).ok()
}

fn prepare(records: &[SourceRecord], basis: &str) -> Result<Vec<PreparedSource>, Failure> {
    let at = Utc::now();
    records
        .iter()
        .map(|row| {
            PreparedSource::from_record(row, &edition(row), basis, at)
                .map_err(|_| Failure::Fetch(FetchError::InvalidResponse))
        })
        .collect()
}

// 旧游标若停在页内，先按原页长校对摘要并读完该页。
fn page_size(stamp: &InputStamp, position: &Position) -> usize {
    if position.offset > 0 {
        return openalex::MAX_WORKS_PAGE_SIZE;
    }
    (stamp.batch_size as usize).min(openalex::MAX_WORKS_PAGE_SIZE)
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
    let limit = max_records(stamp);
    let remaining = limit.unwrap_or(usize::MAX).saturating_sub(pos.fetched);
    if remaining == 0 {
        return Err(Failure::InvalidCursor);
    }
    let end = (pos.offset + (stamp.batch_size as usize).min(remaining)).min(len);
    let mut next = page.next_cursor.as_ref().map(|token| Position {
        token: Some(token.clone()),
        ..Position::default()
    });
    let capped = end == pos.offset.saturating_add(remaining);
    if pos.offset > 0 || (end < len && !capped) {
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
        if end < len && !capped {
            next = Some(Position {
                token: pos.token,
                offset: end,
                digest: Some(current),
                ..Position::default()
            });
        }
    }
    if capped {
        next = None;
    } else if limit.is_some()
        && let Some(p) = &mut next
    {
        p.fetched = pos.fetched + (end - pos.offset);
    }
    Ok(Page {
        rows: prepare(&page.records[pos.offset..end], basis)?,
        total_count: capped_total(page.total_count, limit),
        last: next.is_none(),
        cursor: next.map(|p| encode(stamp, p)),
    })
}

fn nsf_page(
    stamp: &InputStamp,
    offset: u32,
    mut page: nsf::Page,
    basis: &str,
) -> Result<Page, Failure> {
    let limit = max_records(stamp);
    if let Some(limit) = limit {
        // NSF 的偏移量从 1 开始，续跑时只扣除已读的记录。
        let remaining = limit.saturating_sub((offset - 1) as usize);
        if remaining == 0 {
            return Err(Failure::InvalidCursor);
        }
        if page.records.len() >= remaining {
            page.records.truncate(remaining);
            page.next_offset = None;
        }
    }
    Ok(Page {
        rows: prepare(&page.records, basis)?,
        total_count: capped_total(page.total_count, limit),
        last: page.next_offset.is_none(),
        cursor: page.next_offset.map(|n| encode(stamp, n)),
    })
}

fn lens_position(stamp: &InputStamp, cursor: Option<&str>) -> Result<Position, Failure> {
    let Some(cursor) = cursor else {
        return Ok(Position::default());
    };
    let pos: Position = decode(stamp, cursor)?;
    if pos.offset != 0
        || pos.digest.is_some()
        || (pos.token.is_none() && pos.pending.is_empty())
        || pos.token.as_deref().is_some_and(|s| !valid_token(s))
    {
        return Err(Failure::InvalidCursor);
    }
    Ok(pos)
}

pub(super) fn pending_lens(task: &Task) -> Vec<(String, usize)> {
    if task.registration.acquisition_method == "api"
        && task.registration.adapter() == "lens_patents"
        && let Ok(Some(cursor)) = task.cursor()
        && let Ok(pos) = lens_position(&task.stamp, Some(cursor))
    {
        return pos.pending;
    }
    Vec::new()
}

async fn lens_page(
    stamp: &InputStamp,
    mut pos: Position,
    page: Option<lens::Page>,
    limit: Option<usize>,
    basis: &str,
    raw: &impl RawStore,
) -> Result<Page, Failure> {
    let remaining = limit.unwrap_or(usize::MAX).saturating_sub(pos.fetched);
    if remaining == 0 {
        return Err(Failure::InvalidCursor);
    }
    let size = stamp.batch_size as usize;
    let total_count = capped_total(page.as_ref().and_then(|p| p.total_count), limit);
    let rows = if let Some(mut page) = page {
        if page
            .next_scroll_id
            .as_deref()
            .is_some_and(|s| !valid_token(s))
        {
            return Err(Failure::Fetch(FetchError::InvalidResponse));
        }
        pos.token = page.next_scroll_id;
        page.records.truncate(remaining);
        let mut rows = prepare(&page.records, basis)?;
        for row in rows.drain(size.min(rows.len())..) {
            pos.pending.push(archive_row(raw, &row).await?);
        }
        rows
    } else {
        let mut rows = Vec::new();
        for (key, len) in pos.pending.drain(..size.min(pos.pending.len())) {
            let bytes = raw.get(&key, len).await?;
            if key != format!("etl/envelopes/{}.json", sha256_hex(&bytes)) {
                return Err(Failure::Integrity);
            }
            rows.push(PreparedSource::parse(&bytes).map_err(|_| Failure::Integrity)?);
        }
        rows
    };
    pos.fetched += rows.len();
    let last = rows.len() == remaining || (pos.pending.is_empty() && pos.token.is_none());
    Ok(Page {
        rows,
        total_count,
        last,
        cursor: (!last).then(|| encode(stamp, pos)),
    })
}

pub(super) async fn read(
    state: &AppState,
    task: &Task,
    cursor: Option<&str>,
    raw: &impl RawStore,
) -> Result<Page, Failure> {
    let stamp = &task.stamp;
    match scope(task.registration.adapter(), stamp)? {
        query @ (Query::Works(_) | Query::StructuredWorks(_)) => {
            let position = work_position(stamp, cursor)?;
            let mut adapter = openalex::OpenAlex::new(
                state,
                &task.registration.allowed_hosts,
                &task.registration.entrypoints,
            )
            .map_err(Failure::Fetch)?;
            adapter.clock.defer_rate_limits = true;
            let token = position.token.as_deref();
            let page = match query {
                Query::Works(window) => adapter.read_page(window, token).await,
                Query::StructuredWorks(query) => {
                    adapter
                        .read_sized(&query, token, page_size(stamp, &position))
                        .await
                }
                _ => unreachable!(),
            }
            .map_err(Failure::Fetch)?;
            work_page(stamp, position, page, &task.use_basis)
        }
        Query::Projects(query) => {
            let position = work_position(stamp, cursor)?;
            let mut adapter = openalex_awards::OpenAlexAwards::new(
                state,
                &task.registration.allowed_hosts,
                &task.registration.entrypoints,
            )
            .map_err(Failure::Fetch)?;
            adapter.clock.defer_rate_limits = true;
            let page = adapter
                .read_sized(
                    &query,
                    position.token.as_deref(),
                    page_size(stamp, &position),
                )
                .await
                .map_err(Failure::Fetch)?;
            work_page(stamp, position, page, &task.use_basis)
        }
        Query::Patents(query) => {
            let position = lens_position(stamp, cursor)?;
            let page = if position.pending.is_empty() {
                let adapter = lens::LensPatents::new(
                    &task.registration.allowed_hosts,
                    &task.registration.entrypoints,
                )
                .map_err(Failure::Fetch)?;
                Some(
                    adapter
                        .read_page(&query, position.token.as_deref())
                        .await
                        .map_err(Failure::Fetch)?,
                )
            } else {
                None
            };
            lens_page(
                stamp,
                position,
                page,
                query.max_records,
                &task.use_basis,
                raw,
            )
            .await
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
            nsf_page(stamp, offset, page, &task.use_basis)
        }
    }
}

#[cfg(test)]
#[path = "worker_api_tests.rs"]
mod tests;

#[cfg(test)]
mod structured_tests {
    use super::*;
    use serde_json::json;

    fn input(params: serde_json::Value, batch_size: i32) -> InputStamp {
        InputStamp {
            source_id: 1,
            source_version: 1,
            data_scope: "real".into(),
            mapping_version: "v1".into(),
            source_mapping: "v1".into(),
            scope_params: params,
            batch_size,
            parent_task_id: None,
            preview_id: None,
            cursor_state: None,
        }
    }

    #[test]
    fn structured_scopes_and_limits() {
        let mut stamp = input(json!({}), 2);
        for code in ["openalex", "openalex_awards", "lens_patents"] {
            assert!(scope(code, &input(json!({"keyword":"机器学习"}), 100)).is_ok());
            assert!(scope(code, &input(json!({"keyword":" "}), 100)).is_err());
        }
        for (code, params, limit) in [
            (
                "openalex",
                json!({"institution_ids":["I1"],"year_from":2022,"year_to":2026,"impact_tier":"top_10_percent"}),
                200_000,
            ),
            ("openalex_awards", json!({"funder_id":"F1"}), 50_000),
            ("lens_patents", json!({"applicants":["甲大学"]}), 100_000),
        ] {
            stamp.scope_params = params;
            stamp.scope_params["max_records"] = json!(limit);
            assert!(scope(code, &stamp).is_ok());
            for bad in [0, limit + 1] {
                stamp.scope_params["max_records"] = json!(bad);
                assert!(matches!(scope(code, &stamp), Err(Failure::InvalidInput)));
            }
        }
    }

    #[test]
    fn structured_pages_match_batch_and_keep_old_offsets() {
        for code in ["openalex", "openalex_awards"] {
            let mut stamp = input(json!({"keyword":" C++ "}), 100);
            for size in [37, 100, 200, 1000] {
                stamp.batch_size = size;
                let len = page_size(&stamp, &Position::default());
                let url = match scope(code, &stamp).unwrap() {
                    Query::StructuredWorks(q) => q.page_url(None, len),
                    Query::Projects(q) => q.page_url(None, len),
                    _ => unreachable!(),
                }
                .unwrap();
                let params = url
                    .query_pairs()
                    .into_owned()
                    .collect::<std::collections::HashMap<_, _>>();
                assert_eq!(params["per_page"], size.min(200).to_string());
                assert_eq!(params["search"], "C++");
                assert!(!params.contains_key("filter"));
            }
            stamp.batch_size = 37;
            let old = Position {
                offset: 37,
                ..Position::default()
            };
            assert_eq!(page_size(&stamp, &old), 200);
        }
    }

    #[test]
    fn invalid_scopes_are_rejected_before_fetch() {
        for (code, params) in [
            ("openalex", json!(["论文"])),
            ("openalex", json!({"institution_ids":["I1|I2"]})),
            ("openalex", json!({"year_from":2025,"year_to":2024})),
            (
                "openalex",
                json!({"publication_year":2022,"year_from":2023}),
            ),
            ("openalex", json!({"field_id":"fields/17"})),
            ("openalex", json!({"work_types":["other"]})),
            (
                "openalex",
                json!({"from_updated_date":"2023-1-1","field_id":"17"}),
            ),
            ("openalex_awards", json!({"year_from":2024})),
            ("openalex_awards", json!({"funder_id":"I1"})),
            ("openalex_awards", json!({"funder_id":"F1","cursor":"*"})),
            ("lens_patents", json!({"applicants":[" "]})),
            ("lens_patents", json!({"applicants":vec!["a";31]})),
            (
                "lens_patents",
                json!({"applicants":["a"],"jurisdictions":["cn"]}),
            ),
            (
                "lens_patents",
                json!({"applicants":["a"],"scroll_id":"abc"}),
            ),
        ] {
            assert!(matches!(
                scope(code, &input(params, 2)),
                Err(Failure::InvalidInput)
            ));
        }
    }

    #[test]
    fn cap_across_subpages_and_next_token() {
        let stamp = input(json!({"funder_id":"F1","max_records":203}), 120);
        let page = |start: usize| {
            let results = (start..start + 200)
                .map(|n| json!({"id":format!("https://openalex.org/G{n}"),"display_name":"项目"}))
                .collect::<Vec<_>>();
            let bytes = serde_json::to_vec(
                &json!({"meta":{"count":500,"next_cursor":format!("after{start}")},"results":results}),
            )
            .unwrap();
            openalex_awards::parse_page(&bytes, "*").unwrap()
        };
        let first = work_page(&stamp, Position::default(), page(1), "fixture").unwrap();
        assert_eq!(first.total_count, Some(203));
        assert_eq!(first.rows.len(), 120);
        let pos = work_position(&stamp, first.cursor.as_deref()).unwrap();
        assert_eq!((pos.fetched, pos.offset), (120, 120));
        let second = work_page(&stamp, pos, page(1), "fixture").unwrap();
        assert_eq!(second.rows.len(), 80);
        let pos = work_position(&stamp, second.cursor.as_deref()).unwrap();
        assert_eq!(pos.token.as_deref(), Some("after1"));
        assert_eq!(pos.fetched, 200);
        let last = work_page(&stamp, pos, page(201), "fixture").unwrap();
        assert_eq!(last.rows.len(), 3);
        assert!(last.last && last.cursor.is_none());
        assert_eq!(
            serde_json::to_value(Position::default()).unwrap(),
            json!({"token":null,"offset":0,"digest":null})
        );
    }

    #[derive(Default)]
    struct Archive(std::cell::RefCell<std::collections::HashMap<String, Vec<u8>>>);
    impl RawStore for Archive {
        async fn put(&self, key: &str, body: Vec<u8>) -> Result<(), Failure> {
            self.0.borrow_mut().insert(key.into(), body);
            Ok(())
        }
        async fn get(&self, key: &str, len: usize) -> Result<Vec<u8>, Failure> {
            let bytes = self.0.borrow()[key].clone();
            assert_eq!(bytes.len(), len);
            Ok(bytes)
        }
    }

    #[tokio::test]
    async fn lens_drains_private_rows_before_advancing_and_caps_next_page() {
        let stamp = input(json!({"applicants":["甲大学"],"max_records":4}), 2);
        let token = "a+/=".repeat(1024);
        let response = |start: usize| {
            let data = (start..start+3).map(|i| json!({
                "lens_id":format!("lens-{i}"),"jurisdiction":"CN","doc_number":"1234","kind":"B",
                "date_published":"2024-01-01","biblio":{
                    "application_number":"CN201310633348.X","invention_title":[{"text":"测试专利"}]
                }
            })).collect::<Vec<_>>();
            let bytes =
                serde_json::to_vec(&json!({"data":data,"scroll_id":token,"total":6})).unwrap();
            lens::parse_page(&bytes, true).unwrap()
        };
        let raw = Archive::default();
        let first = lens_page(
            &stamp,
            Position::default(),
            Some(response(1)),
            Some(4),
            "fixture",
            &raw,
        )
        .await
        .unwrap();
        assert_eq!(first.total_count, Some(4));
        assert_eq!(first.rows.len(), 2);
        let pos = lens_position(&stamp, first.cursor.as_deref()).unwrap();
        assert_eq!(pos.pending.len(), 1);
        assert_eq!(pos.fetched, 2);
        let second = lens_page(&stamp, pos, None, Some(4), "fixture", &raw)
            .await
            .unwrap();
        assert_eq!(second.rows.len(), 1);
        assert_eq!(
            second.rows[0]
                .raw_record()
                .unwrap()
                .unwrap()
                .source_record_id,
            "lens-3"
        );
        let pos = lens_position(&stamp, second.cursor.as_deref()).unwrap();
        assert!(pos.pending.is_empty());
        assert_eq!(pos.token.as_deref(), Some(token.as_str()));
        let last = lens_page(&stamp, pos, Some(response(4)), Some(4), "fixture", &raw)
            .await
            .unwrap();
        assert_eq!(last.rows.len(), 1);
        assert!(last.last && last.cursor.is_none());
    }
}
