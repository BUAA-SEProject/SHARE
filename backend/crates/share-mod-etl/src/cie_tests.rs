use super::*;
use crate::envelope;
use serde_json::{Value, json};
use std::collections::HashSet;

#[test]
fn project_rows_match_all_archived_fields_without_splitting_merged_cells() {
    let rows = archive().unwrap();
    let projects = &rows[18..];
    let mut expected = envelope::archive()
        .unwrap()
        .map(Result::unwrap)
        .filter(|r| r.source == "cie_award");
    assert_eq!(projects.len(), 169);
    let mut merged = 0;
    for row in projects {
        let reference = expected.next().unwrap();
        // Don't dump award citations or personal data on mismatch.
        assert!(row.source_record_id == reference.source_record_id);
        assert!(row.kind == reference.kind && row.source == reference.source);
        assert!(row.source_url == reference.source_url && row.data_scope == reference.data_scope);
        assert!(row.title == reference.title);
        assert!(row.fields == reference.fields && row.source_fields == reference.source_fields);
        if row.fields["award_category"] == "自然科学奖" {
            merged += 1;
            assert!(row.fields["organizations_raw"].is_null());
            assert!(row.fields["persons_raw"].is_string());
        }
    }
    assert_eq!(merged, 24);
    assert!(expected.next().is_none());
}

#[test]
fn personal_rows_are_locatable_without_creating_person_or_organization_fields() {
    let rows = archive().unwrap();
    let mut keys = HashSet::new();
    for (i, row) in rows[..18].iter().enumerate() {
        let category = if i == 0 {
            "创新成就奖（个人）"
        } else {
            "青年科学家奖"
        };
        assert!(row.source == "cie_award" && row.title == category);
        assert!(row.fields["award_category"] == category);
        assert!(row.source_fields["personal_award"] == true);
        assert!(!row.fields.contains_key("persons_raw"));
        assert!(!row.fields.contains_key("organizations_raw"));
        assert!(keys.insert(&row.source_record_id));
    }
}

fn invalid(edit: impl FnOnce(&mut Vec<Value>), reason: TableError) {
    let mut input: Vec<Value> = serde_json::from_slice(&std::fs::read(path()).unwrap()).unwrap();
    edit(&mut input);
    assert_eq!(
        parse_table(&serde_json::to_vec(&input).unwrap()).err(),
        Some(reason)
    );
}

#[test]
fn broken_headers_and_misaligned_columns_stop_before_emitting_any_rows() {
    invalid(|r| r[0]["extra"] = json!(true), TableError::Malformed);
    invalid(|r| r[22]["cells"][0] = json!("提名"), TableError::Layout);
    invalid(
        |r| r[23]["cells"][4] = json!("所在单位"),
        TableError::Layout,
    );
    invalid(
        |r| {
            r[24]["cells"].as_array_mut().unwrap().remove(3);
        },
        TableError::Layout,
    );
    invalid(|r| r[24]["cells"][1] = json!("未知"), TableError::Layout);
    invalid(|r| r[24]["cells"][2] = json!("  "), TableError::Layout);
}

#[test]
fn truncation_duplicate_sequence_or_page_discontinuity_is_not_a_complete_list() {
    invalid(|r| r[25]["cells"][0] = json!("1"), TableError::Sequence);
    invalid(|r| r[25]["cells"][0] = json!("+2"), TableError::Sequence);
    invalid(|r| r[37]["page"] = json!(5), TableError::Layout);
    invalid(
        |r| {
            r.pop();
        },
        TableError::Sequence,
    );
    invalid(|r| r.clear(), TableError::Layout);
}
