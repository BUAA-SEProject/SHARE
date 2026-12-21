use chrono::Utc;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Serialize)]
struct Manifest<'a> {
    dataset_name: &'a str,
    data_scope: &'a str,
    counts_by_kind: BTreeMap<String, usize>,
    sha256: String,
    generated_at: String,
}

pub(super) fn write_dataset(
    root: &Path,
    name: &str,
    scope: &str,
    records: impl IntoIterator<Item = io::Result<Value>>,
) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    let destination = root.join(name);
    if destination.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("dataset already exists at {}", destination.display()),
        ));
    }

    let staging = root.join(format!(".{name}-{}.tmp", Uuid::new_v4()));
    fs::create_dir(&staging)?;
    let result = (|| {
        let (sha256, counts_by_kind) = write_records(
            BufWriter::new(File::create(staging.join("records.jsonl"))?),
            records,
        )?;
        let manifest = Manifest {
            dataset_name: name,
            data_scope: scope,
            counts_by_kind,
            sha256,
            generated_at: Utc::now().to_rfc3339(),
        };
        let mut writer = BufWriter::new(File::create(staging.join("dataset_manifest.json"))?);
        serde_json::to_writer_pretty(&mut writer, &manifest)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        drop(writer);
        fs::rename(&staging, &destination)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(staging);
    }
    result?;
    Ok(destination)
}

pub(super) fn write_records(
    mut writer: impl Write,
    records: impl IntoIterator<Item = io::Result<Value>>,
) -> io::Result<(String, BTreeMap<String, usize>)> {
    let mut hash = Sha256::new();
    let mut counts = BTreeMap::new();
    let mut line = Vec::with_capacity(1024);
    for record in records {
        let record = record?;
        let kind = record["kind"]
            .as_str()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "record kind is missing"))?;
        *counts.entry(kind.to_owned()).or_default() += 1;
        line.clear();
        serde_json::to_writer(&mut line, &record)?;
        line.push(b'\n');
        writer.write_all(&line)?;
        hash.update(&line);
    }
    writer.flush()?;
    Ok((format!("{:x}", hash.finalize()), counts))
}
