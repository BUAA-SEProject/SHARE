use super::*;
use crate::source::{LineReason, Quality};
use serde_json::{Value, json};
use share_domain::DataScope::{Mixed, Real, Simulated};
use std::fs;

fn at() -> DateTime<Utc> {
    "2026-12-21T01:00:00Z".parse().unwrap()
}

fn record(id: usize, scope: DataScope) -> Value {
    json!({
        "kind":"paper", "source":"file", "title":"Study",
        "source_record_id":id.to_string(), "source_url":"https://example.org/source",
        "data_scope":scope, "source_fields":{"type":"article"}
    })
}

#[test]
fn upload_replays_cursor_without_losing_bad_rows_or_borrowing_another_file() {
    let first = record(1, Real);
    let other = record(2, Simulated);
    let input = format!("bad\n{first}\r\n{other}\n{first}");
    let read = |bytes: &[u8], cursor: Option<&str>| upload(bytes, Real, cursor, 2, "test", at());
    let first_page = read(input.as_bytes(), None).unwrap();
    assert_eq!(first_page.total_count, Some(4));
    assert!(!first_page.last);
    assert_eq!(first_page.rows.len(), 2);
    assert_eq!(
        first_page.rows[0].quality(),
        Quality::RejectedLine(LineReason::Malformed)
    );
    assert_eq!(first_page.rows[1].quality(), Quality::Normalized);
    let cursor = first_page.cursor.as_deref().unwrap();
    let last = read(input.as_bytes(), Some(cursor)).unwrap();
    assert!(last.last);
    assert_eq!(last.rows.len(), 2);
    assert_eq!(
        last.rows[0].quality(),
        Quality::RejectedLine(LineReason::ScopeMismatch)
    );
    let bad: Value = serde_json::from_slice(&last.rows[0].private_bytes()).unwrap();
    assert_eq!(bad["payload"]["line"], 3);
    let replay = read(input.as_bytes(), Some(cursor)).unwrap();
    assert_eq!(last.rows[0].private_bytes(), replay.rows[0].private_bytes());
    assert!(matches!(
        read(format!("{input}\n").as_bytes(), Some(cursor)),
        Err(Failure::InvalidCursor)
    ));
    assert!(matches!(
        read(input.as_bytes(), Some("invalid")),
        Err(Failure::InvalidCursor)
    ));
    assert!(matches!(
        upload(input.as_bytes(), Simulated, Some(cursor), 2, "test", at()),
        Err(Failure::InvalidCursor)
    ));
}

#[test]
fn upload_rejects_whole_file_errors_before_returning_any_page() {
    for input in ["", "bad\n{}", "bad\n[].\n"] {
        assert!(matches!(
            upload(input.as_bytes(), Real, None, 1, "test", at()),
            Err(Failure::Unrecognized)
        ));
    }
    let input = format!("{}\n{}", record(1, Real), "bad\n".repeat(10_000));
    assert!(matches!(
        upload(input.as_bytes(), Real, None, 1, "test", at()),
        Err(Failure::Limit)
    ));
    assert!(matches!(
        upload(input.as_bytes(), Mixed, None, 1, "test", at()),
        Err(Failure::Scope)
    ));
    assert!(matches!(
        upload(input.as_bytes(), Real, None, 0, "test", at()),
        Err(Failure::InvalidInput)
    ));
}

#[test]
fn archived_seed_is_fixed_and_real_only() {
    let read = |cursor: Option<&str>, scope| {
        dataset("normalized-records.jsonl", scope, cursor, 250, "test", at())
    };
    let first = read(None, Real).unwrap();
    assert_eq!(first.rows.len(), 250);
    let second = read(first.cursor.as_deref(), Real).unwrap();
    assert!(second.last);
    assert_eq!(second.rows.len(), 237);
    assert_eq!(
        first
            .rows
            .iter()
            .chain(&second.rows)
            .filter(|r| r.quality() == Quality::MissingApplication)
            .count(),
        64
    );
    assert!(matches!(read(None, Simulated), Err(Failure::Scope)));
}

struct Generated(std::path::PathBuf);

impl Generated {
    fn new() -> Self {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root).unwrap();
        let result = Self(root);
        fs::create_dir_all(result.dir()).unwrap();
        result
    }

    fn dir(&self) -> std::path::PathBuf {
        self.0.join("data/generated/sample")
    }

    fn make(&self, data: &str, scope: DataScope, count: usize) -> Value {
        fs::write(self.dir().join("records.jsonl"), data).unwrap();
        let manifest = json!({
            "dataset_name":"sample","data_scope":scope,
            "counts_by_kind":{"paper":count,"project":0,"patent":0,"award":0},
            "generated_at":at(),"sha256":share_storage::sha256_hex(data.as_bytes())
        });
        self.manifest(&manifest);
        manifest
    }

    fn manifest(&self, manifest: &Value) {
        fs::write(
            self.dir().join("dataset_manifest.json"),
            manifest.to_string(),
        )
        .unwrap();
    }

    fn read(&self, scope: DataScope, cursor: Option<&str>) -> Result<Page, Failure> {
        dataset_at(&self.0, "sample", scope, cursor, 1, "test", at())
    }
}

impl Drop for Generated {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn generated_mixed_pages_filter_scope_and_preserve_physical_bad_line_numbers() {
    let generated = Generated::new();
    let mut bad = record(3, Real);
    bad["source_url"] = Value::Null;
    let data = format!(
        "{}\r\n{}\n{bad}\n{}",
        record(1, Real),
        record(2, Simulated),
        record(4, Simulated)
    );
    generated.make(&data, Mixed, 4);
    let first = generated.read(Real, None).unwrap();
    assert!(!first.last);
    let cursor = first.cursor.as_deref().unwrap();
    let last = generated.read(Real, Some(cursor)).unwrap();
    assert!(last.last);
    assert_eq!(
        last.rows[0].quality(),
        Quality::RejectedLine(LineReason::InvalidEnvelope)
    );
    let locator: Value = serde_json::from_slice(&last.rows[0].private_bytes()).unwrap();
    assert_eq!(locator["payload"]["line"], 3);
    assert_eq!(
        locator["payload"]["file_sha256"],
        share_storage::sha256_hex(data.as_bytes())
    );
    assert!(matches!(
        generated.read(Simulated, Some(cursor)),
        Err(Failure::InvalidCursor)
    ));
    let sim = generated.read(Simulated, None).unwrap();
    let sim_last = generated.read(Simulated, sim.cursor.as_deref()).unwrap();
    assert!(sim_last.last);
    for page in [sim, sim_last] {
        assert_eq!(page.rows[0].quality(), Quality::Normalized);
        let row: Value = serde_json::from_slice(&page.rows[0].private_bytes()).unwrap();
        assert_eq!(row["data_scope"], "simulated");
    }
    let changed = data.replace("Study", "Other");
    fs::write(generated.dir().join("records.jsonl"), &changed).unwrap();
    assert!(matches!(
        generated.read(Real, None),
        Err(Failure::Integrity)
    ));
    generated.make(&changed, Mixed, 4);
    assert!(matches!(
        generated.read(Real, Some(cursor)),
        Err(Failure::InvalidCursor)
    ));
}

#[test]
fn generated_rejects_invalid_counts_hash_scope_name_unknown_fields_and_empty_input() {
    let generated = Generated::new();
    let data = record(1, Real).to_string();
    let manifest = generated.make(&data, Real, 1);
    assert!(generated.read(Real, None).unwrap().last);
    assert!(matches!(
        generated.read(Simulated, None),
        Err(Failure::Scope)
    ));
    for (k, v) in [
        ("dataset_name", json!("another")),
        ("data_scope", json!("simulated")),
        ("unexpected", json!(1)),
        (
            "counts_by_kind",
            json!({"paper":0,"project":1,"award":0,"patent":0}),
        ),
        (
            "counts_by_kind",
            json!({"paper":1,"project":0,"award":0,"patent":0,"other":1}),
        ),
        ("sha256", json!("0".repeat(64))),
        ("generated_at", json!("invalid")),
    ] {
        let mut changed = manifest.clone();
        changed[k] = v;
        generated.manifest(&changed);
        if k == "sha256" || (k == "counts_by_kind" && changed[k].get("other").is_none()) {
            assert!(
                matches!(generated.read(Real, None), Err(Failure::Integrity)),
                "{k}"
            );
        } else {
            assert!(generated.read(Real, None).is_err(), "{k}");
        }
    }
    generated.make("", Real, 0);
    assert!(matches!(
        generated.read(Real, None),
        Err(Failure::Unrecognized)
    ));
    generated.make(r#"{"kind":"paper"}"#, Real, 1);
    assert!(matches!(
        generated.read(Real, None),
        Err(Failure::Unrecognized)
    ));
    generated.make(&format!("{data}\ninvalid"), Real, 2);
    assert!(generated.read(Real, None).is_err());
    generated.make(&format!("{data}\n{}", record(2, Simulated)), Real, 2);
    assert!(matches!(generated.read(Real, None), Err(Failure::Scope)));
}

#[test]
fn generated_names_are_single_safe_path_segments() {
    let generated = Generated::new();
    for name in [
        "",
        "..",
        ".",
        "/tmp",
        "../sample",
        r"..\sample",
        "a/b",
        "C:sample",
    ] {
        assert!(matches!(
            dataset_at(&generated.0, name, Real, None, 1, "test", at()),
            Err(Failure::InvalidInput)
        ));
    }
}

#[cfg(unix)]
#[test]
fn generated_refuses_symlinked_directories_manifest_and_data() {
    for part in [
        "data",
        "data/generated",
        "data/generated/sample",
        "data/generated/sample/dataset_manifest.json",
        "data/generated/sample/records.jsonl",
    ] {
        let generated = Generated::new();
        generated.make(&record(1, Real).to_string(), Real, 1);
        assert!(generated.read(Real, None).is_ok());
        let path = generated.0.join(part);
        let outside = generated.0.join("outside");
        fs::rename(&path, &outside).unwrap();
        std::os::unix::fs::symlink(outside, path).unwrap();
        assert!(generated.read(Real, None).is_err(), "{part}");
    }
}

// 直接使用 08 的生成器，避免为跨模块测试增加 Cargo 依赖。
#[path = "../../share-mod-ops/src/bin/gen-dataset.rs"]
#[allow(dead_code)]
mod generator;

#[test]
fn pipeline_generated_seed_preserves_all_rows_and_missing_applications() {
    let root = Generated::new();
    generator::generate_seed(&root.0.join("data/generated")).unwrap();
    let page = dataset_at(&root.0, "real-seed-487-v1", Real, None, 500, "test", at()).unwrap();
    assert!(page.last);
    assert_eq!(page.rows.len(), 487);
    assert!(
        page.rows
            .iter()
            .all(|r| !matches!(r.quality(), Quality::RejectedLine(_)))
    );
    assert_eq!(
        page.rows
            .iter()
            .filter(|r| r.quality() == Quality::MissingApplication)
            .count(),
        64
    );
}

#[test]
fn pipeline_generated_demo_normalizes_all_four_kinds_and_links_authors() {
    let root = Generated::new();
    let path = generator::generate_demo(&root.0.join("data/generated")).unwrap();
    let rows = envelope::generated(
        BufReader::new(File::open(path.join("records.jsonl")).unwrap()),
        Simulated,
    );
    let mut count = 0;
    use std::collections::{HashMap, HashSet};
    let mut coauthors: HashMap<String, HashSet<String>> = HashMap::new();
    let mut institutions = HashSet::new();
    let mut topics = HashSet::new();
    for row in rows {
        let row = row.unwrap();
        let prepared = PreparedSource::from_record(&row, "v1", "test", at()).unwrap();
        assert_eq!(prepared.quality(), Quality::Normalized);
        if row.kind == AchievementType::Paper {
            let paper = crate::paper::clean_paper(&row, 2026).unwrap();
            assert!(!paper.keywords.is_empty() && !paper.topics.is_empty());
            assert!(paper.authors.len() >= 2);
            topics.insert(paper.topics[0]["code"].as_str().unwrap().to_owned());
            let mut team = HashSet::new();
            for author in paper.authors {
                institutions.insert(author.institutions[0].name.clone());
                assert!(!author.raw_name.ends_with(char::is_numeric));
                assert!(team.insert(author.source_author_key.unwrap()));
            }
            for key in &team {
                coauthors
                    .entry(key.clone())
                    .or_default()
                    .extend(team.iter().filter(|other| *other != key).cloned());
            }
        }
        count += 1;
    }
    assert_eq!(count, 10_000);
    assert_eq!(institutions.len(), 100);
    assert_eq!(topics.len(), 8);
    assert_eq!(coauthors.len(), 1500);
    // 从任意作者出发，沿论文合著关系应能到达整个演示网络。
    let mut reached = HashSet::new();
    let mut queue = VecDeque::from([coauthors.keys().next().unwrap()]);
    while let Some(author) = queue.pop_front() {
        if reached.insert(author) {
            queue.extend(&coauthors[author]);
        }
    }
    assert_eq!(reached.len(), coauthors.len());
}

#[test]
fn absurd_manifest_count_returns_integrity_error_without_oom_panic() {
    let root = Generated::new();
    let line = format!("{}\n", record(1, Real));
    fs::write(root.dir().join("records.jsonl"), &line).unwrap();
    let manifest = json!({
        "dataset_name": "sample",
        "data_scope": "real",
        "counts_by_kind": { "paper": usize::MAX / 2, "project": 0, "patent": 0, "award": 0 },
        "sha256": sha256_hex(line.as_bytes()),
        "generated_at": at()
    });
    fs::write(
        root.dir().join("dataset_manifest.json"),
        manifest.to_string(),
    )
    .unwrap();
    assert!(matches!(
        dataset_at(&root.0, "sample", Real, None, 10, "test", at()),
        Err(Failure::Integrity)
    ));
}

#[test]
#[ignore = "1M-row CR02 benchmark; run explicitly with --release -- --ignored --nocapture"]
fn benchmark_1m_cr02_first_load_index_and_lease_safety() {
    use std::time::Instant;
    let root = Generated::new();
    let t_gen = Instant::now();
    let dir = generator::generate_cr02(&root.0.join("data/generated")).unwrap();
    let gen_secs = t_gen.elapsed().as_secs_f64();
    let file_bytes = fs::metadata(dir.join("records.jsonl")).unwrap().len();

    let t_first = Instant::now();
    let first = dataset_at(
        &root.0,
        "cr02-simulated-v1",
        Simulated,
        None,
        500,
        "bench",
        at(),
    )
    .unwrap();
    let first_secs = t_first.elapsed().as_secs_f64();
    assert_eq!(first.total_count, Some(1_000_000));
    assert_eq!(first.rows.len(), 500);
    assert!(!first.last);

    // Warm offset-cache page reads (10 batches = 5,000 rows)
    let t_warm = Instant::now();
    let mut cursor = first.cursor;
    for _ in 0..10 {
        let page = dataset_at(
            &root.0,
            "cr02-simulated-v1",
            Simulated,
            cursor.as_deref(),
            500,
            "bench",
            at(),
        )
        .unwrap();
        assert_eq!(page.rows.len(), 500);
        cursor = page.cursor;
    }
    let warm_ms = t_warm.elapsed().as_secs_f64() * 1000.0;
    println!(
        "CR02_1M_BENCH file_mb={:.1} gen_secs={:.2} first_load_index_secs={:.2} (lease_limit=300s) throughput_mb_s={:.1} warm_10pages_ms={:.2} per_page_ms={:.2}",
        file_bytes as f64 / (1024.0 * 1024.0),
        gen_secs,
        first_secs,
        (file_bytes as f64 / (1024.0 * 1024.0)) / first_secs.max(0.001),
        warm_ms,
        warm_ms / 10.0,
    );
    // Must stay far below the 5-minute (300s) collection_tasks lease!
    assert!(
        first_secs < 60.0,
        "1M first-load indexing took {first_secs:.2}s, risking 300s lease expiry"
    );
}
