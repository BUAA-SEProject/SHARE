use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    env,
    error::Error,
    ffi::OsStr,
    fs::File,
    io::{self, BufRead, BufReader},
    path::PathBuf,
    process::ExitCode,
};

#[path = "gen-dataset/cr02_queries.rs"]
mod cr02_queries;
#[path = "gen-dataset/dataset.rs"]
mod dataset;
#[path = "gen-dataset/seed.rs"]
mod seed;
#[path = "gen-dataset/simulated.rs"]
mod simulated;

pub(crate) use seed::generate_seed;
pub(crate) use simulated::{generate_cr02, generate_demo};

const ARCHIVE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl"
);

#[derive(Debug, Default, Serialize)]
struct SeedReport {
    counts_by_kind: BTreeMap<String, usize>,
    patents_pending_linkage: usize,
    missing_source_url: usize,
    missing_source_fields: usize,
}

impl SeedReport {
    fn validate_archive_size(&self) -> io::Result<()> {
        if self.counts_by_kind
            != BTreeMap::from([
                ("award".into(), 287),
                ("paper".into(), 35),
                ("patent".into(), 125),
                ("project".into(), 40),
            ])
            || self.patents_pending_linkage != 64
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "seed archive must contain 287 awards, 35 papers, 125 patents (64 pending linkage), and 40 projects",
            ));
        }
        Ok(())
    }
}

fn validate_seed(source: impl BufRead) -> io::Result<SeedReport> {
    let mut report = SeedReport::default();
    let mut seen = HashSet::new();
    for (index, line) in source.lines().enumerate() {
        let line_number = index + 1;
        let invalid = |message: &str| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("line {line_number}: {message}"),
            )
        };
        let record: Value =
            serde_json::from_str(&line?).map_err(|error| invalid(&error.to_string()))?;
        let object = record
            .as_object()
            .ok_or_else(|| invalid("expected JSON object"))?;
        let required_text = |field| {
            object
                .get(field)
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| invalid(&format!("{field} must be a nonempty string")))
        };

        let kind = required_text("kind")?;
        if !matches!(kind, "award" | "paper" | "patent" | "project") {
            return Err(invalid("unrecognized achievement kind"));
        }
        let source = required_text("source")?;
        let source_record_id = required_text("source_record_id")?;
        required_text("title")?;
        if !seen.insert((
            kind.to_owned(),
            source.to_owned(),
            source_record_id.to_owned(),
        )) {
            return Err(invalid("duplicate kind/source/source_record_id"));
        }

        match object.get("source_url") {
            None | Some(Value::Null) => report.missing_source_url += 1,
            Some(Value::String(url)) if url.trim().is_empty() => report.missing_source_url += 1,
            Some(Value::String(_)) => {}
            Some(_) => return Err(invalid("source_url must be a string")),
        }
        match object.get("source_fields") {
            None | Some(Value::Null) => report.missing_source_fields += 1,
            Some(Value::Object(_)) => {}
            Some(_) => return Err(invalid("source_fields must be an object")),
        }
        if kind == "patent" {
            match object.get("application_number_raw") {
                None | Some(Value::Null) => report.patents_pending_linkage += 1,
                Some(Value::String(number)) if number.trim().is_empty() => {
                    report.patents_pending_linkage += 1;
                }
                Some(Value::String(_)) => {}
                Some(_) => return Err(invalid("application_number_raw must be a string")),
            }
        }
        *report.counts_by_kind.entry(kind.to_owned()).or_default() += 1;
    }
    Ok(report)
}

fn run() -> Result<(), Box<dyn Error>> {
    const USAGE: &str = "usage: gen-dataset --validate-seed [archive.jsonl] | --generate-seed [output-root] | --generate-demo [output-root] | --generate-cr02 [output-root] | --generate-cr02-queries [queries.jsonl]";
    let mut args = env::args_os().skip(1);
    let command = args.next();
    let path = args.next().map(PathBuf::from);
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    if command.as_deref() == Some(OsStr::new("--validate-seed")) {
        let archive = path.unwrap_or_else(|| ARCHIVE.into());
        let report = validate_seed(BufReader::new(File::open(archive)?))?;
        report.validate_archive_size()?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    if command.as_deref() == Some(OsStr::new("--generate-cr02-queries")) {
        let output = path.unwrap_or_else(|| {
            PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../data/generated/cr02-queries-v1.jsonl"
            ))
        });
        cr02_queries::write(&output)?;
        println!("Generated {}", output.display());
        return Ok(());
    }

    let root = path.unwrap_or_else(|| {
        PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../data/generated"
        ))
    });
    let output = match command.as_deref().and_then(OsStr::to_str) {
        Some("--generate-seed") => generate_seed(&root)?,
        Some("--generate-demo") => generate_demo(&root)?,
        Some("--generate-cr02") => generate_cr02(&root)?,
        _ => return Err(USAGE.into()),
    };
    println!("Generated {}", output.display());
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_historical_seed_archive() {
        let report = validate_seed(BufReader::new(File::open(ARCHIVE).unwrap())).unwrap();
        report.validate_archive_size().unwrap();
        assert_eq!(report.missing_source_url, 65);
        assert_eq!(report.missing_source_fields, 422);
    }

    #[test]
    fn rejects_duplicate_source_records() {
        let entry = r#"{"kind":"paper","source":"test","source_record_id":"1","title":"Example"}"#;
        let two_lines = format!("{entry}\n{entry}");
        let error = validate_seed(two_lines.as_bytes()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "line 2: duplicate kind/source/source_record_id"
        );
    }
}
