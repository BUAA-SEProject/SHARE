use super::*;
use serde_json::json;
use std::io::Cursor;

#[test]
fn conflicting_keys_cannot_override_a_records_scope() {
    let data =
        sample()
            .to_string()
            .replacen('{', r#"{"data_scope":"simulated","data_scope":"real","#, 1);
    assert!(parse_line(data.as_bytes()).is_err());
}

#[test]
fn unreadable_upload_cannot_finish_as_a_successful_empty_stream() {
    for input in ["", "[]\n{not-json}\n"] {
        let mut rows = upload(Cursor::new(input), DataScope::Real);
        for _ in input.lines() {
            assert_eq!(rows.next().unwrap().err(), Some(RowError::Malformed));
        }
        assert_eq!(
            rows.next().unwrap().err(),
            Some(RowError::UnrecognizableFile)
        );
        assert!(rows.next().is_none());
    }
}

#[test]
fn upload_budget_is_measured_in_bytes_and_stops_on_overflow() {
    let line = format!("{}\n", " ".repeat(MAX_LINE - 1));
    let buf = line.repeat(20) + &sample().to_string();
    let mut rows = upload(Cursor::new(buf), DataScope::Real);
    for _ in 0..20 {
        assert_eq!(rows.next().unwrap().err(), Some(RowError::Malformed));
    }
    assert_eq!(rows.next().unwrap().err(), Some(RowError::FileLimit));
    assert_eq!(rows.line_number(), 21);
    assert!(rows.next().is_none());
}

#[test]
fn all_archived_papers_are_cleanable_including_authorless_crossref() {
    use crate::paper::{PublicationDate, clean_paper};
    let mut count = 0;
    let mut authorless = 0;
    for item in archive().unwrap() {
        let record = item.unwrap();
        if record.kind != AchievementType::Paper {
            continue;
        }
        count += 1;
        let paper = clean_paper(&record, 2026).unwrap();
        if paper.authors.is_empty() {
            authorless += 1;
            assert_eq!(record.source, "crossref");
            assert_eq!(paper.date, PublicationDate::Month(1967, 1));
        }
    }
    assert_eq!((count, authorless), (35, 1));
}

#[test]
fn mixed_demo_dataset_preserves_each_rows_real_or_simulated_scope() {
    let mut row = sample();
    let mut data = format!("{row}\n");
    row["data_scope"] = json!("simulated");
    data.push_str(&format!("{row}\n"));
    row["data_scope"] = json!("mixed");
    data.push_str(&row.to_string());
    let mut records = generated(Cursor::new(data), DataScope::Mixed);
    assert_eq!(records.next().unwrap().unwrap().data_scope, DataScope::Real);
    assert_eq!(
        records.next().unwrap().unwrap().data_scope,
        DataScope::Simulated
    );
    assert_eq!(records.next().unwrap().err(), Some(RowError::Scope));
}

fn sample() -> Value {
    json!({"kind":"paper","source":"openalex","source_record_id":"W42",
           "source_url":"https://openalex.org/W42","title":"A study","source_fields":{}})
}

#[test]
fn archived_rows_keep_stable_keys_and_unavailable_urls() {
    let mut counts = [0; 4];
    let mut missing_url = 0;
    let mut pending = 0;
    let mut keys = std::collections::HashSet::new();
    for row in archive().unwrap() {
        let r = row.unwrap();
        assert_eq!(r.data_scope, DataScope::Real);
        assert!(keys.insert((r.source.clone(), r.source_record_id.clone())));
        if r.source_url.is_none() {
            missing_url += 1;
            assert!(!r.source_fields.is_empty());
        } else {
            assert_eq!(r.source_fields, r.fields);
        }
        counts[match r.kind {
            AchievementType::Paper => 0,
            AchievementType::Patent => {
                pending += usize::from(r.fields["application_number_raw"].is_null());
                1
            }
            AchievementType::Project => 2,
            AchievementType::Award => 3,
        }] += 1;
    }
    assert_eq!(counts, [35, 125, 40, 287]);
    assert_eq!((missing_url, pending), (65, 64));
}

#[test]
fn strict_input_requires_all_six_fields_and_checks_scope() {
    for name in [
        "kind",
        "source",
        "source_record_id",
        "source_url",
        "title",
        "source_fields",
    ] {
        let mut value = sample();
        value.as_object_mut().unwrap().remove(name);
        assert!(parse_line(value.to_string().as_bytes()).is_err(), "{name}");
    }
    for (key, value) in [
        ("kind", json!("dataset")),
        ("source_record_id", json!(42)),
        ("source_record_id", json!(" ")),
        ("title", json!("\t")),
        ("source_url", Value::Null),
        ("source_url", json!("file:///data")),
        ("source_fields", json!([])),
        ("data_scope", json!("mixed")),
        ("data_scope", Value::Null),
        ("extra", json!(true)),
        ("authors", json!({})),
    ] {
        let mut row = sample();
        row[key] = value;
        assert!(parse_line(row.to_string().as_bytes()).is_err(), "{key}");
    }
    let mut data = sample();
    let mut file = format!("{data}\n");
    for kind in ["paper", "patent", "project", "award"] {
        data["kind"] = json!(kind);
        data["data_scope"] = json!("simulated");
        data["source_fields"] = json!({"custom_source_key": "x"});
        file.push_str(&format!("{data}\r\n"));
    }
    let mut rows = generated(Cursor::new(file), DataScope::Simulated);
    assert_eq!(rows.next().unwrap().err(), Some(RowError::Scope));
    assert_eq!(
        rows.map(|r| r.unwrap().data_scope).collect::<Vec<_>>(),
        [DataScope::Simulated; 4]
    );
}

#[test]
fn bad_rows_are_isolated_without_losing_the_next_line() {
    let mut buf = b"\xff\n\n{broken}\n".to_vec();
    buf.extend(vec![b'x'; MAX_LINE + 1]);
    buf.push(b'\n');
    let mut valid = sample().to_string();
    valid.push_str(&" ".repeat(MAX_LINE - valid.len()));
    buf.extend(format!("{valid}\r\n{}", sample()).as_bytes());
    let mut rows = generated(Cursor::new(buf), DataScope::Real);
    for _ in 0..3 {
        assert_eq!(rows.next().unwrap().err(), Some(RowError::Malformed));
    }
    assert_eq!(rows.next().unwrap().err(), Some(RowError::Oversize));
    assert_eq!(rows.filter(Result::is_ok).count(), 2);
}

#[test]
fn benchmark_stream_is_not_limited_to_upload_size() {
    let row = format!("{}\n", sample());
    let buf = row.repeat(10_001);
    assert_eq!(
        generated(Cursor::new(&buf), DataScope::Real)
            .filter(Result::is_ok)
            .count(),
        10_001
    );
    let mut input = upload(Cursor::new(buf), DataScope::Real).skip(10_000);
    assert_eq!(input.next().unwrap().err(), Some(RowError::FileLimit));
    assert!(input.next().is_none());
}
