use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::{self, BufWriter, Write},
    path::Path,
};

const KINDS: [(&str, usize); 4] = [
    ("paper", 950_000),
    ("patent", 30_000),
    ("project", 15_000),
    ("award", 5_000),
];

pub(super) fn write(path: &Path) -> io::Result<()> {
    if let Some(directory) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(directory)?;
    }
    let file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let result = write_cases(BufWriter::new(file));
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

fn write_cases(mut output: impl Write) -> io::Result<()> {
    for index in 0..1_000 {
        serde_json::to_writer(&mut output, &query(index))?;
        output.write_all(b"\n")?;
    }
    output.flush()
}

fn query(index: usize) -> Value {
    let (kind, count) = KINDS[index % KINDS.len()];
    let record = 1 + (index * 997 % count);
    let id = format!("cr02-case-{:04}", index + 1);
    match index % 10 {
        0..=5 => json!({
            "id": id, "category": "search", "method": "POST", "path": "/api/v1/search/achievements",
            "body": {"search_query": {"mode": "achievement", "data_scope": "simulated",
                "q": format!("CR02 Synthetic {kind} {record:07}"), "types": [kind]}}
        }),
        6 | 7 => json!({
            "id": id, "category": "detail", "method": "GET", "path": "/api/v1/achievements/{achievement_id}",
            "query": {"data_scope": "simulated"},
            "lookup": {"source": "cr02_simulated", "source_record_id": format!("cr02-v1-{kind}-{record:07}")}
        }),
        8 => json!({
            "id": id, "category": "portal", "method": "GET", "path": "/api/v1/scholars/{scholar_id}",
            "query": {"data_scope": "simulated"},
            "lookup": {"name": format!("CR02 Synthetic Person {record:06}", record = record % 100_000)}
        }),
        _ => json!({
            "id": id, "category": "statistics", "method": "POST", "path": "/api/v1/statistics/query",
            "body": {"statistics_query": {"data_scope": "simulated", "type": "paper",
                "statistic": "institution_ranking", "year_from": 2015 + (index / 10) % 10,
                "year_to": 2026, "top_n": 20}}
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn query_set_is_stable_and_matches_cr02_request_mix() {
        let mut first = Vec::new();
        let mut second = Vec::new();
        write_cases(&mut first).unwrap();
        write_cases(&mut second).unwrap();
        assert_eq!(first, second);
        let mut counts = HashMap::new();
        let mut ids = HashSet::new();
        for line in first
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
        {
            let case: Value = serde_json::from_slice(line).unwrap();
            assert!(ids.insert(case["id"].as_str().unwrap().to_owned()));
            *counts
                .entry(case["category"].as_str().unwrap().to_owned())
                .or_insert(0) += 1;
        }
        assert_eq!(ids.len(), 1_000);
        assert_eq!(counts["search"], 600);
        assert_eq!(counts["detail"], 200);
        assert_eq!(counts["portal"], 100);
        assert_eq!(counts["statistics"], 100);
    }
}
