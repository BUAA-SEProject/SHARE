use super::*;
use crate::{source::Quality, transport::FetchError};
use serde_json::{Value, json};

fn input(params: Value, size: i32) -> InputStamp {
    InputStamp {
        source_id: 3,
        source_version: 1,
        data_scope: "real".into(),
        mapping_version: "v1".into(),
        source_mapping: "v1".into(),
        scope_params: params,
        batch_size: size,
        parent_task_id: None,
        preview_id: None,
        cursor_state: None,
    }
}

#[test]
fn only_the_registered_query_shape_and_real_data_are_eligible() {
    let mut stamp = input(json!({"publication_year":2025}), 3);
    assert!(matches!(
        scope("openalex", &stamp),
        Ok(Query::Works(openalex::Window::PublicationYear(2025)))
    ));
    assert!(matches!(scope("nsf", &stamp), Err(Failure::InvalidInput)));
    stamp.scope_params = json!({"from_updated_date":"2024-02-29"});
    assert!(
        matches!(scope("openalex",&stamp),Ok(Query::Works(openalex::Window::UpdatedSince(d))) if d.to_string()=="2024-02-29")
    );
    stamp.scope_params = json!({"keyword":"AI + data"});
    assert!(matches!(scope("nsf",&stamp),Ok(Query::Awards(s)) if s=="AI + data"));
    assert!(scope("unknown", &stamp).is_err());
    for size in [0, -1, 1001] {
        stamp.batch_size = size;
        assert!(matches!(scope("nsf", &stamp), Err(Failure::InvalidInput)));
    }
    stamp.batch_size = 1;
    stamp.data_scope = "simulated".into();
    assert!(matches!(scope("nsf", &stamp), Err(Failure::Scope)));
}

#[test]
fn malformed_filters_do_not_become_an_unbounded_or_different_query() {
    for params in [
        json!({}),
        json!({"publication_year":"2023"}),
        json!({"publication_year":999}),
        json!({"from_updated_date":"2023-02-29"}),
        json!({"from_updated_date":"2023-1-1"}),
        json!({"publication_year":2025,"from_updated_date":"2024-01-01"}),
        json!({"publication_year":2025,"from_updated_date":null}),
        json!({"publication_year":2025,"cursor":"*"}),
        json!({"publication_year":2025,"extra":true}),
    ] {
        assert!(matches!(
            scope("openalex", &input(params, 1)),
            Err(Failure::InvalidInput)
        ));
    }
    for params in [
        json!({"keyword":" "}),
        json!({"keyword":"a\u{0}b"}),
        json!({"keyword":"data","offset":4}),
    ] {
        assert!(matches!(
            scope("nsf", &input(params, 1)),
            Err(Failure::InvalidInput)
        ));
    }
}

// Only synthetic API responses pass through the registered adapter.
fn works(n: usize, next: Option<&str>) -> openalex::Page {
    let records = (1..=n)
        .map(|id| {
            json!({
                "id":format!("https://openalex.org/W{id}"),"type":"article","title":"Study",
                "authorships":[],"updated_date":"2025-02-01T01:00:00.012345"
            })
        })
        .collect::<Vec<_>>();
    openalex::parse_page(
        &serde_json::to_vec(&json!({"meta":{"next_cursor":next},"results":records})).unwrap(),
        "*",
    )
    .unwrap()
}

#[test]
fn a_hundred_works_survive_subpages_before_the_opaque_token_advances() {
    let stamp = input(json!({"publication_year":2024}), 37);
    let mut cursor = None;
    let mut id = 1;
    for size in [37, 37, 26] {
        let position = work_position(&stamp, cursor.as_deref()).unwrap();
        assert!(position.token.is_none());
        let page = work_page(&stamp, position, works(100, Some("a+/=&")), "fixture").unwrap();
        assert_eq!(page.total_count, None);
        assert_eq!(page.rows.len(), size);
        for item in page.rows {
            assert_eq!(item.quality(), Quality::Normalized);
            let raw: Value = serde_json::from_slice(&item.private_bytes()).unwrap();
            assert!(raw["source_record_key"] == format!("https://openalex.org/W{id}"));
            assert!(raw["source_version"] == "2025-02-01T01:00:00.012345");
            id += 1;
        }
        assert!(!page.last);
        cursor = page.cursor;
        assert!(!cursor.as_ref().unwrap().contains("Study"));
    }
    let position = work_position(&stamp, cursor.as_deref()).unwrap();
    assert_eq!(position.token.as_deref(), Some("a+/=&"));
    let final_page = work_page(&stamp, position, works(0, None), "fixture").unwrap();
    assert!(final_page.last && final_page.cursor.is_none() && final_page.rows.is_empty());
}

#[test]
fn partial_second_page_remembers_its_token_and_detects_any_response_drift() {
    let stamp = input(json!({"publication_year":2024}), 2);
    let first = work_page(
        &stamp,
        work_position(&stamp, None).unwrap(),
        works(2, Some("after")),
        "fixture",
    )
    .unwrap();
    let second = work_page(
        &stamp,
        work_position(&stamp, first.cursor.as_deref()).unwrap(),
        works(3, None),
        "fixture",
    )
    .unwrap();
    let resume = || work_position(&stamp, second.cursor.as_deref()).unwrap();
    assert_eq!(resume().token.as_deref(), Some("after"));
    let mut changed = works(3, None);
    changed.records[2]
        .source_fields
        .insert("type".into(), json!("preprint"));
    let mut reordered = works(3, None);
    reordered.records.swap(0, 1);
    for drift in [changed, reordered, works(2, None), works(3, Some("later"))] {
        assert!(matches!(
            work_page(&stamp, resume(), drift, "fixture"),
            Err(Failure::InvalidCursor)
        ));
    }
    let done = work_page(&stamp, resume(), works(3, None), "fixture").unwrap();
    assert!(done.last && done.cursor.is_none() && done.rows.len() == 1);
}

#[test]
fn damaged_foreign_or_rebound_cursors_do_not_default_to_the_first_page() {
    let mut stamp = input(json!({"publication_year":2024}), 1);
    let cursor = work_page(
        &stamp,
        work_position(&stamp, None).unwrap(),
        works(2, None),
        "fixture",
    )
    .unwrap()
    .cursor
    .unwrap();
    for invalid in ["", "*", "null", "{}", "1", &format!("{cursor}x")] {
        assert!(matches!(
            work_position(&stamp, Some(invalid)),
            Err(Failure::InvalidCursor)
        ));
        assert!(matches!(
            nsf_offset(&stamp, Some(invalid)),
            Err(Failure::InvalidCursor)
        ));
    }
    assert!(matches!(
        nsf_offset(&stamp, Some(&cursor)),
        Err(Failure::InvalidCursor)
    ));
    stamp.scope_params = json!({"publication_year":2023});
    assert!(matches!(
        work_position(&stamp, Some(&cursor)),
        Err(Failure::InvalidCursor)
    ));
    stamp.scope_params = json!({"publication_year":2024});
    stamp.mapping_version = "v2".into();
    assert!(matches!(
        work_position(&stamp, Some(&cursor)),
        Err(Failure::InvalidCursor)
    ));
}

#[test]
fn nsf_string_total_respects_record_limit() {
    let stamp = input(json!({"keyword":"data","max_records":1}), 2);
    assert!(scope("nsf", &stamp).is_ok());
    let data = br#"{"response":{"award":[{"id":"1","title":"A"},{"id":"2","title":"B"}],"metadata":{"offset":1,"rpp":2,"totalCount":"7"}}}"#;
    let page = nsf_page(&stamp, 1, nsf::parse_page(data, 1, 2).unwrap(), "fixture").unwrap();
    assert_eq!(page.total_count, Some(1));
    assert!(page.last && page.rows.len() == 1);
}

#[test]
fn nsf_advances_from_one_and_persists_the_source_edition() {
    let stamp = input(json!({"keyword":"data"}), 1);
    assert_eq!(nsf_offset(&stamp, None).unwrap(), 1);
    let data = |offset| {
        serde_json::to_vec(&json!({"response":{
            "award":[{"id":format!("{offset}"),"title":"Grant","agency":"NSF"}],
            "metadata":{"rpp":1,"offset":offset,"totalCount":2}
        }}))
        .unwrap()
    };
    let first = nsf_page(
        &stamp,
        1,
        nsf::parse_page(&data(1), 1, 1).unwrap(),
        "fixture",
    )
    .unwrap();
    assert_eq!(first.total_count, Some(2));
    assert!(!first.last && first.rows.len() == 1);
    let raw: Value = serde_json::from_slice(&first.rows[0].private_bytes()).unwrap();
    assert!(
        raw["source_version"].as_str().unwrap().len() == 64 && raw["payload"]["source"] == "nsf"
    );
    assert_eq!(nsf_offset(&stamp, first.cursor.as_deref()).unwrap(), 2);
    let final_page = nsf_page(
        &stamp,
        2,
        nsf::parse_page(&data(2), 2, 1).unwrap(),
        "fixture",
    )
    .unwrap();
    assert!(final_page.last && final_page.cursor.is_none() && final_page.rows.len() == 1);
}

#[test]
fn malformed_upstream_token_cannot_be_committed() {
    let stamp = input(json!({"publication_year":2024}), 4);
    assert!(matches!(
        work_page(
            &stamp,
            work_position(&stamp, None).unwrap(),
            works(1, Some("x\n")),
            "fixture"
        ),
        Err(Failure::Fetch(FetchError::InvalidResponse))
    ));
}

#[test]
fn pipeline_only_resumed_first_pages_accept_legacy_restart_markers() {
    let mut stamp = input(json!({"keyword":"computer science"}), 100);
    assert_eq!(super::super::cursor_value(&stamp, 1), Ok(None));
    stamp.cursor_state = Some(json!({"offset":0,"shard":3}));
    assert_eq!(
        super::super::cursor_value(&stamp, 1),
        Err(Failure::InvalidCursor)
    );
    stamp.parent_task_id = Some(1);
    assert_eq!(super::super::cursor_value(&stamp, 1), Ok(None));
    assert_eq!(
        super::super::cursor_value(&stamp, 2),
        Err(Failure::InvalidCursor)
    );
    stamp.cursor_state = Some(json!({"from":"2025-01-03T00:00:00Z"}));
    assert_eq!(super::super::cursor_value(&stamp, 1), Ok(None));
    stamp.cursor_state = Some(json!({"offset":3}));
    assert_eq!(
        super::super::cursor_value(&stamp, 1),
        Err(Failure::InvalidCursor)
    );
}
