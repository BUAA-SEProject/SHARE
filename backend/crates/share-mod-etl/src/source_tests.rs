use super::*;
use crate::envelope::{archive, parse_line};
use serde_json::json;

pub(super) fn at() -> DateTime<Utc> {
    "2026-12-21T01:00:00Z".parse().unwrap()
}

pub(crate) fn paper(id: &str, title: &str) -> SourceRecord {
    let mut row = parse_line(
        br#"{"kind":"paper","source":"file","source_record_id":"x","title":"Study",
        "source_url":"https://example.org/item","source_fields":{"type":"article"}}"#,
    )
    .unwrap();
    row.source_record_id = id.into();
    row.title = title.into();
    row
}

pub(crate) fn prepare(row: &SourceRecord) -> PreparedSource {
    PreparedSource::from_record(row, "edition-1", "fixture", at()).unwrap()
}

#[test]
fn untitled_api_rows_round_trip_as_quarantined_without_relaxing_uploads() {
    for (code, kind, quality) in [
        ("openalex", AchievementType::Paper, Quality::InvalidPaper),
        (
            "openalex_awards",
            AchievementType::Project,
            Quality::MissingProjectTitle,
        ),
        (
            "nsf",
            AchievementType::Project,
            Quality::MissingProjectTitle,
        ),
    ] {
        let mut row = paper("1", "");
        row.kind = kind;
        row.source = code.into();
        row.source_fields.insert("title".into(), Value::Null);
        let source = prepare(&row);
        assert_eq!(source.quality(), quality);
        let bytes = source.private_bytes();
        assert_eq!(PreparedSource::parse(&bytes).unwrap().quality(), quality);
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(parse_line(v["payload"].to_string().as_bytes()).is_err());
    }
}

#[test]
fn internal_replay_rejects_duplicate_payload_keys_and_mismatched_identity() {
    let source = prepare(&paper("key", "Study"));
    let encoded = String::from_utf8(source.private_bytes()).unwrap();
    let ambiguous = encoded.replace(r#""source":"file""#, r#""source":"other","source":"file""#);
    assert!(PreparedSource::parse(ambiguous.as_bytes()).is_err());
    let mut value: Value = serde_json::from_str(&encoded).unwrap();
    value["source_record_key"] = json!("other");
    assert!(matches!(
        PreparedSource::parse(&serde_json::to_vec(&value).unwrap()),
        Err(InputError::IdentityMismatch)
    ));
    let mut row = paper("key", "Study");
    row.fields.insert("unexpected".into(), json!(true));
    assert!(PreparedSource::from_record(&row, "v1", "fixture", at()).is_err());
}

#[test]
fn canonical_hash_orders_nested_keys_and_preserves_arrays_and_source_dates() {
    let one: Value = serde_json::from_str(r#"{"z":[{"z":1,"a":"界"},3],"a":2}"#).unwrap();
    let expected = share_storage::sha256_hex(r#"{"a":2,"z":[{"a":"界","z":1},3]}"#.as_bytes());
    assert_eq!(payload_hash(&one), expected);
    assert_ne!(
        payload_hash(&json!({"z":[3,{"a":"界","z":1}],"a":2})),
        expected
    );
    let mut row = paper("key", "Study");
    let a = prepare(&row);
    let b =
        PreparedSource::from_record(&row, "edition-2", "other", at() + chrono::Duration::days(1))
            .unwrap();
    assert_eq!(a.envelope.content_hash, b.envelope.content_hash);
    row.source_fields
        .insert("updated_at".into(), json!("2026-10-01"));
    assert_ne!(a.envelope.content_hash, prepare(&row).envelope.content_hash);
}

#[test]
fn validated_private_envelope_roundtrips_500_character_keys_and_external_versions() {
    let key = "界".repeat(500);
    let row = paper(&key, "Study");
    let captured = prepare(&row);
    let bytes = captured.private_bytes();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["source_record_key"], key);
    assert_eq!(value["source_version"], "edition-1");
    assert_eq!(value["payload"]["source_record_id"], key);
    let parsed = PreparedSource::parse(&bytes).unwrap();
    assert_eq!(parsed.quality, Quality::Normalized);
    assert_eq!(captured.envelope.content_hash, parsed.envelope.content_hash);
    for (field, bad) in [
        ("extra", json!(true)),
        ("use_basis", json!(" ")),
        ("data_scope", json!("mixed")),
        ("source_version", json!("v".repeat(129))),
        ("source_record_key", json!("x".repeat(501))),
        ("content_hash", json!("a".repeat(64))),
        ("captured_at", json!("2026-02-30")),
    ] {
        let mut altered = value.clone();
        altered[field] = bad;
        assert!(
            PreparedSource::parse(&serde_json::to_vec(&altered).unwrap()).is_err(),
            "{field}"
        );
    }
    let mut changed = value;
    changed["payload"]["title"] = json!("Changed");
    assert!(PreparedSource::parse(&serde_json::to_vec(&changed).unwrap()).is_err());
}

#[test]
fn source_keys_are_stable_bounded_and_namespace_safe() {
    let key = |s: &str| storage_key("file", "file", DataScope::Real, s);
    let prefix = "界".repeat(320);
    assert_eq!(key(&prefix), prefix);
    let long = format!("{prefix}A");
    let digest = key(&long);
    assert!(digest.starts_with("~etl:") && digest.len() <= 320);
    assert_eq!(digest, key(&long));
    assert_ne!(digest, key(&format!("{prefix}B")));
    assert_ne!(digest, key(&digest));
    assert_ne!(
        digest,
        storage_key("file", "file", DataScope::Simulated, &long)
    );
    assert_ne!(key("r"), storage_key("file", "other", DataScope::Real, "r"));
    assert_ne!(
        storage_key("file", "A", DataScope::Real, "r"),
        storage_key("file", "B", DataScope::Real, "r")
    );
}

#[test]
fn no_identity_means_exact_payload_deduplication_only() {
    let a = prepare(&paper("", "Study"));
    let b = prepare(&paper("", "Study 2"));
    assert_eq!(a.quality, Quality::MissingIdentity);
    assert_eq!(
        a.envelope.source_record_key,
        prepare(&paper("", "Study")).envelope.source_record_key
    );
    assert_ne!(a.envelope.source_record_key, b.envelope.source_record_key);
    assert!(a.cleaned.is_none());
    assert!(PreparedSource::from_record(&paper("r", "Study"), "v1", " ", at()).is_err());
}

#[test]
fn archive_uses_adapter_identity_and_classifies_exclusions() {
    let mut counts = [0usize; 4];
    for item in archive().unwrap() {
        let row = item.unwrap();
        let source = prepare(&row);
        counts[match source.quality {
            Quality::Normalized => 0,
            Quality::MissingApplication => 1,
            Quality::OutOfScope => 2,
            _ => 3,
        }] += 1;
        if row.source == "arxiv" {
            assert!(
                !source
                    .envelope
                    .source_record_key
                    .ends_with(&source.envelope.source_version)
            );
            assert!(source.envelope.source_version.starts_with('v'));
        }
        let replay = PreparedSource::parse(&source.private_bytes()).unwrap();
        assert_eq!(replay.quality, source.quality);
    }
    assert_eq!(counts, [413, 64, 10, 0]);
}
