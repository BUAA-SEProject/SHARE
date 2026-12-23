use super::{ARCHIVE, dataset::write_dataset, validate_seed};
use serde_json::Value;
use std::{
    fs::File,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
};

const ENVELOPE_FIELDS: &[&str] = &[
    "kind",
    "source",
    "source_record_id",
    "source_url",
    "title",
    "data_scope",
    "source_fields",
];

pub(super) fn generate_seed(root: &Path) -> io::Result<PathBuf> {
    let archive = BufReader::new(File::open(ARCHIVE)?);
    let report = validate_seed(archive)?;
    report.validate_archive_size()?;

    let mut records = Vec::with_capacity(487);
    for line in BufReader::new(File::open(ARCHIVE)?).lines() {
        let row = serde_json::from_str(&line?)?;
        records.push(normalize_record(row)?);
    }
    write_dataset(
        root,
        "real-seed-487-v1",
        "real",
        records.into_iter().map(Ok),
    )
}

fn normalize_record(mut row: Value) -> io::Result<Value> {
    let fields = row
        .as_object_mut()
        .ok_or_else(|| invalid("expected a JSON object"))?;
    let required = |name: &str| {
        fields
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(name))
    };
    let kind = required("kind")?;
    let source = required("source")?;
    let source_id = required("source_record_id")?;
    let missing_patent_number = kind == "patent"
        && fields
            .get("application_number_raw")
            .and_then(Value::as_str)
            .is_none_or(|number| number.trim().is_empty());
    let source_url = fields
        .get("source_url")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .map_or_else(
            || archive_source_url(source, source_id, fields.get("source_fields")),
            Ok,
        )?;

    if fields.get("source_fields").is_none_or(Value::is_null) {
        let original_fields = fields
            .iter()
            .filter(|(key, _)| !ENVELOPE_FIELDS.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        fields.insert("source_fields".into(), Value::Object(original_fields));
    }
    fields.insert("source_url".into(), Value::String(source_url));
    fields.insert("data_scope".into(), Value::String("real".into()));
    if missing_patent_number {
        fields.insert("application_number_raw".into(), Value::Null);
        fields.insert(
            "quality_status".into(),
            Value::String("pending_link".into()),
        );
    }
    Ok(row)
}

fn archive_source_url(source: &str, id: &str, raw: Option<&Value>) -> io::Result<String> {
    let numeric =
        |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
    let valid_segment = |value: &str| {
        !value.is_empty()
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    };
    let url = match source {
        "arxiv" if id.starts_with("http://arxiv.org/abs/") => id.replacen("http://", "https://", 1),
        "openalex" if id.starts_with("https://openalex.org/W") => id.to_owned(),
        "crossref" if id.starts_with("10.") && id.contains('/') => {
            let encoded = id
                .bytes()
                .fold(String::with_capacity(id.len()), |mut encoded, byte| {
                    use std::fmt::Write as _;
                    if byte.is_ascii_alphanumeric()
                        || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~')
                    {
                        encoded.push(char::from(byte));
                    } else {
                        write!(encoded, "%{byte:02X}").expect("writing to String cannot fail");
                    }
                    encoded
                });
            format!("https://doi.org/{encoded}")
        }
        "europepmc" => {
            let (index, record) = id
                .split_once(':')
                .ok_or_else(|| invalid("invalid Europe PMC record id"))?;
            if !matches!(index, "MED" | "PMC" | "PPR") || !valid_segment(record) {
                return Err(invalid("invalid Europe PMC record id"));
            }
            format!("https://europepmc.org/article/{index}/{record}")
        }
        "nih" if numeric(id) => format!("https://reporter.nih.gov/project-details/{id}"),
        "nsf" if numeric(id) => format!("https://www.nsf.gov/awardsearch/showAward?AWD_ID={id}"),
        "nobel" => raw
            .and_then(|fields| fields["links"].as_array())
            .and_then(|links| links.iter().find(|link| link["rel"] == "nobelPrize"))
            .and_then(|link| link["href"].as_str())
            .filter(|link| link.starts_with("https://api.nobelprize.org/"))
            .ok_or_else(|| invalid("missing archived Nobel Prize link"))?
            .to_owned(),
        _ => return Err(invalid(&format!("no source URL mapping for {source}:{id}"))),
    };
    Ok(url)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_records_keep_identity_and_fill_exchange_fields() {
        let reader = BufReader::new(File::open(ARCHIVE).unwrap());
        let mut pending = 0;
        let mut mapped_urls = 0;
        let mut mapped_fields = 0;
        let mut count = 0;
        for line in reader.lines() {
            let original: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let result = normalize_record(original.clone()).unwrap();
            for field in ["kind", "source", "source_record_id", "title"] {
                assert_eq!(result[field], original[field]);
            }
            assert_eq!(result["data_scope"], "real");
            assert!(result["source_url"].as_str().unwrap().starts_with("http"));
            assert!(result["source_fields"].is_object());
            if original["source_url"].is_null() {
                mapped_urls += 1;
            } else {
                assert_eq!(result["source_url"], original["source_url"]);
            }
            if original["source_fields"].is_null() {
                mapped_fields += 1;
                for (key, value) in original.as_object().unwrap() {
                    if !ENVELOPE_FIELDS.contains(&key.as_str()) {
                        assert_eq!(&result["source_fields"][key], value);
                    }
                }
            } else {
                assert_eq!(result["source_fields"], original["source_fields"]);
            }
            if result["quality_status"] == "pending_link" {
                assert_eq!(result["source"], "nhri_patents");
                assert!(result["application_number_raw"].is_null());
                assert_eq!(
                    result["publication_number_raw"],
                    original["publication_number_raw"]
                );
                pending += 1;
            }
            count += 1;
        }
        assert_eq!(
            (count, mapped_urls, mapped_fields, pending),
            (487, 65, 422, 64)
        );
    }
}
