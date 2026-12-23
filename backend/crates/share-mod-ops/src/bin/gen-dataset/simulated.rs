use super::dataset::write_dataset;
use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
};

const CR02: [(&str, usize); 4] = [
    ("paper", 950_000),
    ("patent", 30_000),
    ("project", 15_000),
    ("award", 5_000),
];

const DEMO: [(&str, usize); 4] = [
    ("paper", 9_000),
    ("patent", 500),
    ("project", 300),
    ("award", 200),
];

pub(super) fn generate_cr02(root: &Path) -> io::Result<PathBuf> {
    write_dataset(
        root,
        "cr02-simulated-v1",
        "simulated",
        records(&CR02, "cr02", "CR02"),
    )
}

pub(super) fn generate_demo(root: &Path) -> io::Result<PathBuf> {
    write_dataset(
        root,
        "demo-supplement-10000-v1",
        "simulated",
        records(&DEMO, "demo", "Demo"),
    )
}

fn records<'a>(
    counts: &'a [(&'a str, usize)],
    namespace: &'a str,
    label: &'a str,
) -> impl Iterator<Item = io::Result<Value>> + 'a {
    counts.iter().flat_map(move |&(kind, count)| {
        (1..=count).map(move |index| Ok(record(kind, index, namespace, label)))
    })
}

fn record(kind: &str, index: usize, namespace: &str, label: &str) -> Value {
    let id = format!("{namespace}-v1-{kind}-{index:07}");
    let year = 2015 + (index % 12);
    let institution = format!("{label} Synthetic University {:03}", index % 100);
    let person = format!("{label} Synthetic Person {:06}", index % 100_000);
    let title = format!("{label} Synthetic {kind} {index:07}");
    let source_url = format!("https://example.test/share/{namespace}/{id}");
    let field_data = match kind {
        "paper" => json!({
            "publication_year": year,
            "publication_date": format!("{year}-01-01"),
            "venue": format!("{label} Synthetic Journal"),
            "keywords": [format!("{label} Topic {:02}", index % 20)]
        }),
        "patent" => json!({
            "application_number_raw": format!("CN{year}1{index:07}"),
            "application_date": format!("{year}-02-01")
        }),
        "project" => json!({
            "project_code": format!("{label}-P-{index:07}"),
            "start_year": year,
            "start_date": format!("{year}-03-01"),
            "funder": format!("{label} Synthetic Funder")
        }),
        "award" => json!({
            "award_year": year,
            "award_category": format!("{label} Synthetic Award"),
            "grade": "first"
        }),
        _ => unreachable!("dataset kind is fixed by the generator"),
    };
    let mut envelope = json!({
        "kind": kind,
        "source": format!("{namespace}_simulated"),
        "source_record_id": id,
        "source_url": source_url,
        "title": title,
        "data_scope": "simulated",
        "source_fields": field_data,
        "organizations_raw": [institution],
    });
    if kind == "paper" {
        envelope["authors"] = json!([
            person,
            format!("{label} Synthetic Person {:06}", (index + 1) % 100_000)
        ]);
    } else {
        envelope["persons"] = json!([person]);
    }
    let fields = field_data
        .as_object()
        .expect("all source fields are objects");
    envelope
        .as_object_mut()
        .expect("envelope is an object")
        .extend(fields.clone());
    envelope
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataset::write_records;
    use sha2::{Digest, Sha256};

    #[test]
    fn cr02_has_required_distribution_and_stable_bytes() {
        assert_eq!(
            CR02.iter().map(|(_, count)| count).sum::<usize>(),
            1_000_000
        );
        assert_eq!(DEMO.iter().map(|(_, count)| count).sum::<usize>(), 10_000);
        let demo: Value = records(&DEMO, "demo", "Demo").next().unwrap().unwrap();
        assert_eq!(demo["source"], "demo_simulated");
        assert_eq!(demo["source_record_id"], "demo-v1-paper-0000001");
        let fixture = [("paper", 2), ("patent", 1), ("project", 1), ("award", 1)];
        let mut first = Vec::new();
        let mut second = Vec::new();
        let (digest, _) = write_records(&mut first, records(&fixture, "cr02", "CR02")).unwrap();
        assert_eq!(
            digest,
            write_records(&mut second, records(&fixture, "cr02", "CR02"))
                .unwrap()
                .0
        );
        assert_eq!(first, second);
        assert_eq!(digest, format!("{:x}", Sha256::digest(&first)));
        let records: Vec<Value> = first
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        assert_eq!(records.len(), 5);
        assert!(records.iter().all(|row| row["data_scope"] == "simulated"));
        assert!(records.iter().all(|row| row["source_fields"].is_object()));
        assert_ne!(
            records[0]["source_record_id"],
            records[1]["source_record_id"]
        );
        assert!(records[2]["application_number_raw"].is_string());
        assert!(records[3]["project_code"].is_string());
        assert!(records[4]["award_year"].is_u64());
    }
}
