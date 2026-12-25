use super::*;
use crate::{award::clean_award, source::Quality};
use serde_json::Value;
use std::collections::HashSet;

fn fixture(file: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/dev/evidence/data-source-tests/2026-10-24/round3/cie_pdf")
            .join(file),
    )
    .unwrap()
}

fn at() -> DateTime<Utc> {
    "2026-12-21T01:00:00Z".parse().unwrap()
}

#[test]
fn verified_pdf_resumes_without_losing_personal_awards_or_splitting_merged_cells() {
    let pdf = fixture("document.pdf");
    let digest = share_storage::sha256_hex(&pdf);
    let mut cursor = None;
    let mut ids = HashSet::new();
    let mut merged = 0;
    let mut excluded = 0;
    for (page, expected) in [64, 64, 59].into_iter().enumerate() {
        let result = read(&pdf, cursor.as_deref(), 64, "fixture", at()).expect("verified edition");
        assert_eq!(result.total_count, None);
        assert_eq!(result.rows.len(), expected);
        assert_eq!(result.last, page == 2);
        cursor = result.cursor;
        assert_eq!(
            cursor,
            (page != 2).then(|| format!("cie:{digest}:{}", (page + 1) * 64))
        );
        for item in result.rows {
            let envelope: Value = serde_json::from_slice(&item.private_bytes()).unwrap();
            assert!(ids.insert(envelope["source_record_key"].as_str().unwrap().to_owned()));
            assert!(envelope["source_version"] == digest);
            assert!(envelope["use_basis"] == "fixture" && envelope["data_scope"] == "real");
            if item.quality() == Quality::OutOfScope {
                assert!(envelope["payload"]["source_fields"]["personal_award"] == true);
                excluded += 1;
                continue;
            }
            assert_eq!(item.quality(), Quality::Normalized);
            let row = item.raw_record().unwrap().unwrap();
            if row.fields["award_category"] == "自然科学奖" {
                merged += 1;
                let award = clean_award(&row, 2026).unwrap();
                assert!(award.persons_raw.is_some() && row.fields["organizations_raw"].is_null());
                assert!(award.completing_organizations.is_empty() && award.recipients.is_empty());
            }
        }
    }
    assert_eq!((ids.len(), excluded, merged), (187, 18, 24));
}

#[test]
fn unregistered_or_mutated_pdf_cannot_inherit_an_official_edition() {
    let mut altered = fixture("document.pdf");
    let middle = altered.len() / 2;
    altered[middle] ^= 1;
    for bytes in [
        b"".as_slice(),
        b"%PDF-1.7\n/Type /Pages /Count 201\n%%EOF",
        b"%PDF-1.7\n/Type /XObject /Subtype /Image\n%%EOF",
        &altered,
    ] {
        assert!(matches!(
            read(bytes, None, 100, "fixture", at()),
            Err(Failure::Unrecognized)
        ));
    }
    assert!(matches!(
        read(&vec![0; 20 * 1024 * 1024 + 1], None, 1, "fixture", at()),
        Err(Failure::Limit)
    ));
}

#[test]
fn changed_extraction_cannot_be_attributed_to_the_registered_pdf() {
    let mut changed = fixture("tables.json");
    changed.push(b' ');
    assert!(matches!(checked_table(&changed), Err(Failure::Storage)));
}

#[test]
fn stale_or_impossible_offsets_never_restart_or_skip_a_file() {
    let pdf = fixture("document.pdf");
    let digest = share_storage::sha256_hex(&pdf);
    for offset in [
        "0",
        "01",
        "+1",
        "-1",
        "187",
        "188",
        "1:2",
        "18446744073709551616",
    ] {
        let cursor = format!("cie:{digest}:{offset}");
        assert!(matches!(
            read(&pdf, Some(&cursor), 100, "fixture", at()),
            Err(Failure::InvalidCursor)
        ));
    }
    for cursor in ["", "1", "cie:wrong:1", &format!("jsonl:{digest}:1")] {
        assert!(matches!(
            read(&pdf, Some(cursor), 100, "fixture", at()),
            Err(Failure::InvalidCursor)
        ));
    }
}

#[test]
fn invalid_task_limits_or_missing_use_basis_do_not_return_a_page() {
    let pdf = fixture("document.pdf");
    for (size, basis) in [(0, "fixture"), (1001, "fixture"), (1, "   ")] {
        assert!(matches!(
            read(&pdf, None, size, basis, at()),
            Err(Failure::InvalidInput)
        ));
    }
}
