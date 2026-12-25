//! Verified JSONL pages. Cursors count selected rows, while rejected line
//! locators always refer to the physical line in the original file.
use super::{Failure, Page};
use crate::{
    envelope::{self, RowError, SourceRecord},
    evidence::scope_name,
    source::PreparedSource,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use share_domain::{AchievementType, DataScope};
use share_storage::sha256_hex;
use std::{
    collections::VecDeque,
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const ARCHIVE: &str = "normalized-records.jsonl";
const ARCHIVE_HASH: &str = "a1737653ff12ec37e3a760321d2e81eb30c89260960db3399fbba111c0c6b046";

struct Request<'a> {
    scope: DataScope,
    cursor: Option<&'a str>,
    batch_size: usize,
    basis: &'a str,
    at: DateTime<Utc>,
}

impl Request<'_> {
    fn validate(&self) -> Result<(), Failure> {
        if self.scope == DataScope::Mixed {
            return Err(Failure::Scope);
        }
        if !(1..=1000).contains(&self.batch_size) {
            return Err(Failure::InvalidInput);
        }
        Ok(())
    }

    fn start(&self, name: &str, hash: &str) -> Result<(String, usize), Failure> {
        let prefix = format!("jsonl:{name}:{}:{hash}:", scope_name(self.scope));
        let start = match self.cursor {
            None => 0,
            Some(c) => c
                .strip_prefix(&prefix)
                .filter(|v| !v.starts_with('0') && v.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or(Failure::InvalidCursor)?,
        };
        Ok((prefix, start))
    }

    fn row(
        &self,
        row: Result<SourceRecord, RowError>,
        hash: &str,
        line: usize,
    ) -> Result<PreparedSource, Failure> {
        let error = match row {
            Ok(record) => match PreparedSource::from_record(&record, hash, self.basis, self.at) {
                Ok(prepared) => return Ok(prepared),
                Err(_) => RowError::InvalidEnvelope,
            },
            Err(RowError::FileLimit) => return Err(Failure::Limit),
            Err(RowError::UnrecognizableFile) => return Err(Failure::Unrecognized),
            Err(RowError::ReadFailed) => return Err(Failure::Storage),
            Err(e) => e,
        };
        PreparedSource::rejected_line(hash, line, error, self.scope, self.basis, self.at)
            .map_err(|_| Failure::InvalidInput)
    }

    // Drain bounded inputs so a limit violation or wholly unrecognizable file
    // cannot be discovered only after an earlier batch committed.
    fn bounded(
        &self,
        name: &str,
        hash: &str,
        records: impl Iterator<Item = Result<SourceRecord, RowError>>,
    ) -> Result<Page, Failure> {
        let (prefix, start) = self.start(name, hash)?;
        let mut rows = Vec::new();
        let mut total = 0;
        for (offset, record) in records.enumerate() {
            total = offset + 1;
            if matches!(
                record,
                Err(RowError::FileLimit | RowError::UnrecognizableFile | RowError::ReadFailed)
            ) || (offset >= start && rows.len() < self.batch_size)
            {
                rows.push(self.row(record, hash, total)?);
            }
        }
        if start >= total {
            return Err(Failure::InvalidCursor);
        }
        Ok(page(rows, &prefix, start, total))
    }
}

fn page(rows: Vec<PreparedSource>, prefix: &str, start: usize, total: usize) -> Page {
    let next = start + rows.len();
    let last = next == total;
    Page {
        rows,
        total_count: Some(total),
        cursor: (!last).then(|| format!("{prefix}{next}")),
        last,
    }
}

#[cfg(test)]
pub(super) fn upload(
    bytes: &[u8],
    scope: DataScope,
    cursor: Option<&str>,
    batch_size: usize,
    basis: &str,
    at: DateTime<Utc>,
) -> Result<Page, Failure> {
    upload_with_hash(bytes, &sha256_hex(bytes), scope, cursor, batch_size, basis, at)
}

pub(super) fn upload_with_hash(
    bytes: &[u8],
    verified_sha256: &str,
    scope: DataScope,
    cursor: Option<&str>,
    batch_size: usize,
    basis: &str,
    at: DateTime<Utc>,
) -> Result<Page, Failure> {
    let request = Request {
        scope,
        cursor,
        batch_size,
        basis,
        at,
    };
    request.validate()?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err(Failure::Limit);
    }
    request.bounded("", verified_sha256, envelope::upload(bytes, scope))
}

pub(super) fn dataset(
    name: &str,
    scope: DataScope,
    cursor: Option<&str>,
    batch_size: usize,
    basis: &str,
    at: DateTime<Utc>,
) -> Result<Page, Failure> {
    dataset_at(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .as_path(),
        name,
        scope,
        cursor,
        batch_size,
        basis,
        at,
    )
}

fn dataset_at(
    root: &Path,
    name: &str,
    scope: DataScope,
    cursor: Option<&str>,
    batch_size: usize,
    basis: &str,
    at: DateTime<Utc>,
) -> Result<Page, Failure> {
    let request = Request {
        scope,
        cursor,
        batch_size,
        basis,
        at,
    };
    request.validate()?;
    if name == ARCHIVE {
        if scope != DataScope::Real {
            return Err(Failure::Scope);
        }
        let path = root
            .join("docs/dev/evidence/data-source-tests/2026-10-24")
            .join(ARCHIVE);
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|f| f.take(1024 * 1024).read_to_end(&mut bytes))
            .map_err(|_| Failure::Storage)?;
        if sha256_hex(&bytes) != ARCHIVE_HASH {
            return Err(Failure::Integrity);
        }
        return request.bounded(name, ARCHIVE_HASH, envelope::archive_bytes(&bytes));
    }
    generated_page(root, name, &request)
}

#[derive(Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields, default)]
struct Counts {
    paper: usize,
    project: usize,
    patent: usize,
    award: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    dataset_name: String,
    data_scope: DataScope,
    counts_by_kind: Counts,
    sha256: String,
    #[serde(rename = "generated_at")]
    _generated_at: DateTime<Utc>,
}

fn generated_dir(root: &Path, name: &str) -> Result<PathBuf, Failure> {
    if name.is_empty()
        || name.len() > 255
        || name.starts_with('.')
        || name.ends_with('.')
        || name.contains("..")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        return Err(Failure::InvalidInput);
    }
    let mut dir = root.canonicalize().map_err(|_| Failure::Storage)?;
    for part in ["data", "generated", name] {
        dir.push(part);
        if !dir
            .symlink_metadata()
            .map_err(|_| Failure::Storage)?
            .is_dir()
        {
            return Err(Failure::InvalidInput);
        }
    }
    Ok(dir)
}

fn open(path: &Path) -> Result<File, Failure> {
    if !path
        .symlink_metadata()
        .map_err(|_| Failure::Storage)?
        .is_file()
    {
        return Err(Failure::InvalidInput);
    }
    let file = File::open(path).map_err(|_| Failure::Storage)?;
    if path.canonicalize().map_err(|_| Failure::Storage)? != path {
        return Err(Failure::InvalidInput);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata().map_err(|_| Failure::Storage)?;
        let named = path.symlink_metadata().map_err(|_| Failure::Storage)?;
        if (opened.dev(), opened.ino()) != (named.dev(), named.ino()) || !opened.is_file() {
            return Err(Failure::InvalidInput);
        }
    }
    Ok(file)
}

#[derive(PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn stamp(file: &File) -> Result<Stamp, Failure> {
    let metadata = file.metadata().map_err(|_| Failure::Storage)?;
    Ok(Stamp {
        len: metadata.len(),
        modified: metadata.modified().map_err(|_| Failure::Storage)?,
        #[cfg(unix)]
        identity: {
            use std::os::unix::fs::MetadataExt;
            (
                metadata.dev(),
                metadata.ino(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            )
        },
    })
}

struct Line {
    offset: u64,
    number: usize,
}

#[derive(Default)]
struct Selection {
    lines: Vec<Line>,
    recognized: bool,
}

struct Index {
    path: PathBuf,
    manifest_hash: String,
    stamp: Stamp,
    real: Selection,
    simulated: Selection,
}

fn read_line(reader: &mut BufReader<File>, buf: &mut Vec<u8>) -> Result<usize, Failure> {
    const MAX: usize = 1024 * 1024;
    buf.clear();
    let n = reader
        .by_ref()
        .take((MAX + 2) as u64)
        .read_until(b'\n', buf)
        .map_err(|_| Failure::Storage)?;
    if body(buf).len() > MAX {
        return Err(Failure::Limit);
    }
    Ok(n)
}

fn body(bytes: &[u8]) -> &[u8] {
    match bytes.strip_suffix(b"\n") {
        Some(v) => v.strip_suffix(b"\r").unwrap_or(v),
        None => bytes,
    }
}

// A bad envelope can still be counted and quarantined if both its kind and
// partition are unambiguous. Never guess either from a manifest subtotal.
fn classify(bytes: &[u8]) -> Result<(AchievementType, DataScope, bool), Failure> {
    if let Ok(row) = envelope::parse_line(bytes) {
        return Ok((row.kind, row.data_scope, true));
    }
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let mut obj = envelope::unique_fields(&mut decoder).map_err(|_| Failure::Unrecognized)?;
    decoder.end().map_err(|_| Failure::Unrecognized)?;
    let kind = serde_json::from_value(obj.remove("kind").ok_or(Failure::Unrecognized)?)
        .map_err(|_| Failure::Unrecognized)?;
    let scope = obj
        .remove("data_scope")
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| Failure::Scope)?
        .unwrap_or(DataScope::Real);
    Ok((kind, scope, false))
}

fn index(
    reader: &mut BufReader<File>,
    path: PathBuf,
    manifest: &Manifest,
    manifest_hash: String,
) -> Result<Arc<Index>, Failure> {
    // Store offsets, never the full dataset or its rows. Re-check the manifest
    // and opened file identity on every page, including resumed workers.
    static CACHE: Mutex<VecDeque<Arc<Index>>> = Mutex::new(VecDeque::new());
    let current = stamp(reader.get_ref())?;
    if let Some(cached) = CACHE
        .lock()
        .map_err(|_| Failure::Storage)?
        .iter()
        .find(|i| i.path == path && i.manifest_hash == manifest_hash && i.stamp == current)
    {
        return Ok(Arc::clone(cached));
    }
    let mut result = Index {
        path,
        manifest_hash,
        stamp: current,
        real: Selection::default(),
        simulated: Selection::default(),
    };
    let mut hash = Sha256::new();
    let mut counts = Counts::default();
    let mut buf = Vec::new();
    let mut offset = 0;
    let mut number = 0;
    loop {
        let n = read_line(reader, &mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf);
        let (kind, scope, valid) = classify(body(&buf))?;
        if manifest.data_scope != DataScope::Mixed && manifest.data_scope != scope {
            return Err(Failure::Scope);
        }
        let selected = match scope {
            DataScope::Real => &mut result.real,
            DataScope::Simulated => &mut result.simulated,
            DataScope::Mixed => return Err(Failure::Scope),
        };
        match kind {
            AchievementType::Paper => counts.paper += 1,
            AchievementType::Patent => counts.patent += 1,
            AchievementType::Project => counts.project += 1,
            AchievementType::Award => counts.award += 1,
        }
        number += 1;
        selected.lines.push(Line { offset, number });
        selected.recognized |= valid;
        offset += n as u64;
    }
    if stamp(reader.get_ref())? != result.stamp
        || hex::encode(hash.finalize()) != manifest.sha256
        || counts != manifest.counts_by_kind
    {
        return Err(Failure::Integrity);
    }
    let index = Arc::new(result);
    let mut cache = CACHE.lock().map_err(|_| Failure::Storage)?;
    cache.retain(|i| i.path != index.path);
    cache.push_front(Arc::clone(&index));
    cache.truncate(2);
    Ok(index)
}

fn generated_page(root: &Path, name: &str, request: &Request<'_>) -> Result<Page, Failure> {
    let dir = generated_dir(root, name)?;
    let mut bytes = Vec::new();
    open(&dir.join("dataset_manifest.json"))?
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Storage)?;
    if bytes.len() > 65536 {
        return Err(Failure::Limit);
    }
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|_| Failure::InvalidInput)?;
    if manifest.dataset_name != name {
        return Err(Failure::InvalidInput);
    }
    if manifest.data_scope != DataScope::Mixed && manifest.data_scope != request.scope {
        return Err(Failure::Scope);
    }
    let path = dir.join("records.jsonl");
    let mut reader = BufReader::new(open(&path)?);
    let index = index(&mut reader, path, &manifest, sha256_hex(&bytes))?;
    let selected = match request.scope {
        DataScope::Real => &index.real,
        DataScope::Simulated => &index.simulated,
        DataScope::Mixed => return Err(Failure::Scope),
    };
    let (prefix, start) = request.start(name, &manifest.sha256)?;
    if !selected.recognized {
        return Err(Failure::Unrecognized);
    }
    let total = selected.lines.len();
    if start >= total {
        return Err(Failure::InvalidCursor);
    }
    let end = (start + request.batch_size).min(total);
    let mut rows = Vec::with_capacity(end - start);
    let mut buf = Vec::new();
    let mut next = None;
    for line in &selected.lines[start..end] {
        if next != Some(line.offset) {
            reader
                .seek(SeekFrom::Start(line.offset))
                .map_err(|_| Failure::Storage)?;
        }
        let n = read_line(&mut reader, &mut buf)?;
        if n == 0 {
            return Err(Failure::Storage);
        }
        next = Some(line.offset + n as u64);
        let row = envelope::parse_line(body(&buf));
        if row.as_ref().is_ok_and(|r| r.data_scope != request.scope) {
            return Err(Failure::Scope);
        }
        rows.push(request.row(row, &manifest.sha256, line.number)?);
    }
    if index.stamp != stamp(reader.get_ref())? {
        return Err(Failure::Integrity);
    }
    Ok(page(rows, &prefix, start, total))
}

#[cfg(test)]
#[path = "worker_files_tests.rs"]
mod tests;
