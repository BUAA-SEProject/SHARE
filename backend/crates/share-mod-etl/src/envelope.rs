//! Streaming sources for the internal batch worker.
use serde::Deserialize;
use serde_json::{Map, Value};
use share_domain::{AchievementType, DataScope};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

const MAX_LINE: usize = 1024 * 1024;
const MAX_UPLOAD: u64 = 20 * 1024 * 1024;
const MAX_ROWS: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowError {
    Malformed,
    InvalidEnvelope,
    Oversize,
    Scope,
    FileLimit,
    UnrecognizableFile,
    ReadFailed,
}

// Arbitrary vendor keys belong inside source_fields. At the exchange boundary
// only declared top-level source attributes are split off before decoding.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    kind: AchievementType,
    source: String,
    source_record_id: String,
    source_url: Option<String>,
    title: String,
    #[serde(default = "real")]
    data_scope: DataScope,
    source_fields: Map<String, Value>,
}

fn real() -> DataScope {
    DataScope::Real
}

/// Batch-local data, never an HTTP response. Keep original attributes intact.
pub struct SourceRecord {
    pub kind: AchievementType,
    pub source: String,
    pub source_record_id: String,
    pub source_url: Option<String>,
    pub title: String,
    pub data_scope: DataScope,
    pub source_fields: Map<String, Value>,
    pub fields: Map<String, Value>,
}

pub fn parse_line(bytes: &[u8]) -> Result<SourceRecord, RowError> {
    decode(bytes, false)
}

// Deserializing directly into a Map would silently let the last data_scope,
// kind or source identifier override an earlier one.
fn unique_object(bytes: &[u8]) -> Result<Map<String, Value>, RowError> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let result = unique_fields(&mut decoder).map_err(|_| RowError::Malformed)?;
    decoder.end().map_err(|_| RowError::Malformed)?;
    Ok(result)
}

pub(crate) fn unique_fields<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<Map<String, Value>, D::Error> {
    use serde::de::{Error, MapAccess, Visitor};
    struct UniqueKeys;

    impl<'de> Visitor<'de> for UniqueKeys {
        type Value = Map<String, Value>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a source object with unique keys")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
            let mut result = Map::new();
            while let Some((key, value)) = input.next_entry::<String, Value>()? {
                if result.insert(key, value).is_some() {
                    return Err(A::Error::custom("duplicate source field"));
                }
            }
            Ok(result)
        }
    }
    decoder.deserialize_map(UniqueKeys)
}

fn decode(bytes: &[u8], archived: bool) -> Result<SourceRecord, RowError> {
    if bytes.len() > MAX_LINE {
        return Err(RowError::Oversize);
    }
    decode_fields(unique_object(bytes)?, archived, false)
}

// Internal SourceEnvelope payloads carry their scope separately. They keep
// the explicit null URL of historical records, but never infer vendor fields.
pub(crate) fn internal_payload(
    mut obj: Map<String, Value>,
    scope: DataScope,
) -> Result<SourceRecord, RowError> {
    if obj.contains_key("data_scope") || !obj.contains_key("source_url") {
        return Err(RowError::InvalidEnvelope);
    }
    obj.insert("data_scope".into(), serde_json::json!(scope));
    decode_fields(obj, false, true)
}

fn decode_fields(
    mut obj: Map<String, Value>,
    archived: bool,
    internal: bool,
) -> Result<SourceRecord, RowError> {
    let mut fields = Map::new();
    for key in [
        "authors",
        "persons",
        "assignees",
        "filing_date",
        "grant_publication_date",
        "award_year",
        "source_page",
        "award_category",
        "nominator",
        "status",
        "grade",
        "project_code",
        "organization",
        "organizations_raw",
        "funder",
        "project_type",
        "start_date",
        "start_year",
        "persons_raw",
        "application_number_raw",
        "publication_number_raw",
        "application_date",
        "grant_date",
        "review",
    ] {
        if let Some(value) = obj.remove(key) {
            let valid = match key {
                "authors" | "persons" | "assignees" | "filing_date" | "grant_publication_date" => {
                    value.is_array()
                }
                "award_year" | "start_year" => value.is_string() || value.is_i64(),
                "source_page" => value.is_u64(),
                _ => value.is_string() || value.is_null(),
            };
            if !valid {
                return Err(RowError::InvalidEnvelope);
            }
            fields.insert(key.into(), value);
        }
    }
    // Only the pinned historical file has the two legacy shapes. Do not
    // accept missing fields just because an incoming source name matches.
    if archived && !obj.contains_key("source_fields") && obj.contains_key("source_url") {
        obj.insert("source_fields".into(), Value::Object(fields.clone()));
    }
    let e: Envelope =
        serde_json::from_value(Value::Object(obj)).map_err(|_| RowError::InvalidEnvelope)?;
    if e.data_scope == DataScope::Mixed {
        return Err(RowError::Scope);
    }
    let usable =
        |s: &str, max| !s.trim().is_empty() && !s.contains('\0') && s.chars().count() <= max;
    if !usable(&e.source, 64)
        || (!internal && !usable(&e.source_record_id, 320))
        || (internal
            && (e.source_record_id.chars().count() > 500 || e.source_record_id.contains('\0')))
        // API adapters preserve missing titles for per-record quarantine.
        // File input must still satisfy the full JSONL envelope.
        || (!usable(&e.title, 500)
            && !(internal && matches!(e.source.as_str(), "openalex" | "openalex_awards" | "lens_patents" | "nsf")
                && !e.title.contains('\0')))
        || match &e.source_url {
            Some(url) => crate::scholar_input::public_host(url).is_none(),
            None => !archived && !internal,
        }
    {
        return Err(RowError::InvalidEnvelope);
    }
    Ok(SourceRecord {
        kind: e.kind,
        source: e.source,
        source_record_id: e.source_record_id,
        source_url: e.source_url,
        title: e.title,
        data_scope: e.data_scope,
        source_fields: e.source_fields,
        fields,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Input {
    Archive,
    Generated,
    Upload,
}

/// A record-level error consumes exactly one line. File and I/O failures
/// terminate the stream; the worker must not commit them as successful EOF.
pub struct JsonLines<R> {
    reader: R,
    input: Input,
    expected: DataScope,
    rows: usize,
    bytes: u64,
    done: bool,
    recognized: bool,
    buf: Vec<u8>,
}

pub fn archive() -> io::Result<JsonLines<BufReader<File>>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl");
    Ok(JsonLines::new(
        BufReader::new(File::open(path)?),
        Input::Archive,
        DataScope::Real,
    ))
}

/// Only for the worker's already digest-checked historical artifact.
pub(crate) fn archive_bytes(bytes: &[u8]) -> JsonLines<&[u8]> {
    JsonLines::new(bytes, Input::Archive, DataScope::Real)
}

pub fn generated<R: BufRead>(reader: R, scope: DataScope) -> JsonLines<R> {
    JsonLines::new(reader, Input::Generated, scope)
}

pub fn upload<R: BufRead>(reader: R, scope: DataScope) -> JsonLines<R> {
    JsonLines::new(reader, Input::Upload, scope)
}

impl<R: BufRead> JsonLines<R> {
    fn new(reader: R, input: Input, expected: DataScope) -> Self {
        Self {
            reader,
            input,
            expected,
            rows: 0,
            bytes: 0,
            done: false,
            recognized: false,
            buf: Vec::new(),
        }
    }

    pub fn line_number(&self) -> usize {
        self.rows
    }

    fn read_row(&mut self) -> io::Result<usize> {
        self.buf.clear();
        // Allow LF and CRLF without counting the terminator against 1 MiB.
        let n = self
            .reader
            .by_ref()
            .take((MAX_LINE + 2) as u64)
            .read_until(b'\n', &mut self.buf)?;
        if n == MAX_LINE + 2 && !self.buf.ends_with(b"\n") {
            // Discard the rest without allocating the entire offending line.
            let remaining = if self.input == Input::Upload {
                MAX_UPLOAD + 1 - self.bytes
            } else {
                u64::MAX
            };
            return Ok(n + self.reader.by_ref().take(remaining).skip_until(b'\n')?);
        }
        if self.buf.ends_with(b"\n") {
            self.buf.pop();
            if self.buf.ends_with(b"\r") {
                self.buf.pop();
            }
        }
        Ok(n)
    }
}

impl<R: BufRead> Iterator for JsonLines<R> {
    type Item = Result<SourceRecord, RowError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        match self.read_row() {
            Ok(0) => {
                self.done = true;
                return (self.input == Input::Upload && !self.recognized)
                    .then_some(Err(RowError::UnrecognizableFile));
            }
            Ok(n) => {
                self.bytes += n as u64;
                self.rows += 1;
            }
            Err(_) => {
                self.done = true;
                return Some(Err(RowError::ReadFailed));
            }
        }
        if self.input == Input::Upload && (self.bytes > MAX_UPLOAD || self.rows > MAX_ROWS) {
            self.done = true;
            return Some(Err(RowError::FileLimit));
        }
        Some(
            decode(&self.buf, self.input == Input::Archive).and_then(|r| {
                // Mixed is a dataset selector only. decode rejects it on a row.
                if r.data_scope == self.expected
                    || (self.input == Input::Generated && self.expected == DataScope::Mixed)
                {
                    self.recognized = true;
                    Ok(r)
                } else {
                    Err(RowError::Scope)
                }
            }),
        )
    }
}

#[cfg(test)]
#[path = "envelope_tests.rs"]
mod tests;
