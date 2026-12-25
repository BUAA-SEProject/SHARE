//! The registered CIE 2025 edition is a verified 20-page text PDF. Bind its
//! bytes to the exact extraction reviewed with that edition. Never execute
//! PDF content or infer a document's layout, page count or issuer from tokens.
use super::{Failure, Page};
use crate::{cie, envelope::SourceRecord, source::PreparedSource};
use chrono::{DateTime, Utc};
use share_storage::sha256_hex;
use std::{fs::File, io::Read, path::Path};

// docs/dev/evidence/data-source-tests/2026-10-24/round3/cie_pdf/{document.pdf,tables.json}
const PDF_SHA256: &str = "0af97cb7facad31f4826ad90028fb64cd088060257b3fc1f60c78b2a32d24563";
const TABLE_SHA256: &str = "361c7b6ae65ea05695bf54d87c51cb63ca8e1068a261d346292a9f450e39638b";

fn checked_table(bytes: &[u8]) -> Result<Vec<SourceRecord>, Failure> {
    if sha256_hex(bytes) != TABLE_SHA256 {
        return Err(Failure::Storage);
    }
    cie::parse_table(bytes).map_err(|_| Failure::Storage)
}

pub(super) fn read(
    bytes: &[u8],
    cursor: Option<&str>,
    batch_size: usize,
    basis: &str,
    at: DateTime<Utc>,
) -> Result<Page, Failure> {
    if !(1..=1000).contains(&batch_size) {
        return Err(Failure::InvalidInput);
    }
    if bytes.len() > 20 * 1024 * 1024 {
        return Err(Failure::Limit);
    }
    if sha256_hex(bytes) != PDF_SHA256 {
        return Err(Failure::Unrecognized);
    }

    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/dev/evidence/data-source-tests/2026-10-24/round3/cie_pdf/tables.json");
    let mut table = Vec::new();
    File::open(path)
        .and_then(|file| file.take(1024 * 1024 + 1).read_to_end(&mut table))
        .map_err(|_| Failure::Storage)?;
    let records = checked_table(&table)?;
    let prefix = format!("cie:{PDF_SHA256}:");
    let start = match cursor {
        None => 0,
        Some(value) => value
            .strip_prefix(&prefix)
            .filter(|s| !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n < records.len())
            .ok_or(Failure::InvalidCursor)?,
    };
    let end = (start + batch_size).min(records.len());
    let rows = records[start..end]
        .iter()
        .map(|row| {
            PreparedSource::from_record(row, PDF_SHA256, basis, at)
                .map_err(|_| Failure::InvalidInput)
        })
        .collect::<Result<_, _>>()?;
    let last = end == records.len();
    Ok(Page {
        rows,
        total_count: None,
        cursor: (!last).then(|| format!("{prefix}{end}")),
        last,
    })
}

#[cfg(test)]
#[path = "worker_pdf_tests.rs"]
mod tests;
