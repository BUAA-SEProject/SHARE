use super::*;
use crate::transport::{public_ip, response_status};
use serde_json::json;
use std::collections::VecDeque;
use std::time::Duration;
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn retry_after_also_defers_a_busy_service_and_uses_the_same_cursor() {
    let mut clock = Pacer::default();
    let start = Instant::now();
    let mut calls = 0;
    let mut send = async |url: Url| {
        assert!(url.query_pairs().any(|(k, v)| k == "cursor" && v == "C+/="));
        calls += 1;
        if calls == 1 {
            response_status(503, None, Some("17"))?;
        }
        Ok(page(1, None))
    };
    clock
        .read(Window::PublicationYear(2024), Some("C+/="), &mut send)
        .await
        .unwrap();
    assert_eq!(calls, 2);
    assert!(start.elapsed() >= Duration::from_secs(17));
}

fn page(id: u32, next: Option<&str>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "meta":{"next_cursor":next, "per_page":100, "count":2},
        "results":[{"id":format!("https://openalex.org/W{id}"),"title":"Test",
           "type":"article","publication_year":2023,"authorships":[],
           "keywords":[{"display_name":"Graph"}],"topics":[{"display_name":"AI"}]}],
        "group_by":[]
    }))
    .unwrap()
}

#[test]
fn archive_first_page_preserves_work_and_person_evidence() {
    let bytes = include_bytes!(
        "../../../../docs/dev/evidence/data-source-tests/2026-10-24/round1/openalex/page1.json"
    );
    let p = parse_page(bytes, "*").unwrap();
    assert!(p.next_cursor.is_some());
    assert_eq!(p.records.len(), 5);
    let mut total = 0;
    for record in p.records {
        assert_eq!(
            record.source_url.as_deref(),
            Some(record.source_record_id.as_str())
        );
        assert_eq!(record.source_fields["id"], record.source_record_id);
        let paper = crate::paper::clean_paper(&record, 2026).unwrap();
        total += paper.authors.len();
        assert_eq!(
            paper.topics.len(),
            record.source_fields["topics"].as_array().unwrap().len()
        );
    }
    assert_eq!(total, 8);
}

#[tokio::test(start_paused = true)]
async fn two_pages_preserve_opaque_cursor_filter_and_spacing() {
    let start = Instant::now();
    let mut clock = Pacer::default();
    let window = Window::PublicationYear(2024);
    let mut replies = VecDeque::from([page(1, Some("x+/=&")), page(2, None)]);
    let mut requests = Vec::new();
    let mut send = async |url: Url| {
        requests.push(
            url.query_pairs()
                .into_owned()
                .collect::<std::collections::HashMap<_, _>>(),
        );
        Ok(replies.pop_front().unwrap())
    };
    check_two_pages(&mut clock, window, &mut send)
        .await
        .unwrap();
    assert_eq!(requests[0]["cursor"], "*");
    assert_eq!(requests[1]["cursor"], "x+/=&");
    assert_eq!(requests[1]["filter"], "publication_year:2024");
    assert_eq!(requests[0]["per_page"], "100");
    assert!(start.elapsed() >= Duration::from_secs(1));
    let url = page_url(
        Window::UpdatedSince(chrono::NaiveDate::from_ymd_opt(2025, 2, 1).unwrap()),
        None,
    )
    .unwrap();
    assert!(
        url.query_pairs()
            .any(|(k, v)| k == "filter" && v == "from_updated_date:2025-02-01")
    );
    let r = parse_page(&page(1, None), "*").unwrap();
    assert!(r.next_cursor.is_none());
    assert!(
        crate::paper::clean_paper(&r.records[0], 2026)
            .unwrap()
            .authors
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn one_page_or_a_repeated_page_does_not_prove_paging() {
    for next in [None, Some("A")] {
        let mut clock = Pacer::default();
        let mut n = 0;
        let mut send = async |_: Url| {
            n += 1;
            Ok(page(1, if n == 1 { next } else { None }))
        };
        assert_eq!(
            check_two_pages(&mut clock, Window::PublicationYear(2025), &mut send).await,
            Err(FetchError::PagingUnverified)
        );
    }
}

#[test]
fn validation_pages_and_invalid_structures_never_count_as_success() {
    for json in [
        json!({"meta":{"next_cursor":"*"},"results":[]}),
        json!({"meta":{"next_cursor":"stuck"},"results":[]}),
        json!({"meta":{},"results":[]}),
        json!({"meta":{"next_cursor":null},"results":[{}]}),
        json!({"meta":{"next_cursor":null},"results":[],"extra":true}),
        json!({"meta":{"next_cursor":null},"results":[{"id":"https://localhost/W1"}]}),
        json!({"meta":{"next_cursor":null},"results":vec![json!({});101]}),
    ] {
        assert!(parse_page(&serde_json::to_vec(&json).unwrap(), "*").is_err());
    }
    assert!(parse_page(&page(1, Some("same")), "same").is_err());
    assert!(parse_page(br#"{"meta":{"next_cursor":null},"results":[]}"#, "*").is_ok());
    for (n, content) in [
        (202, "application/json"),
        (200, "text/html"),
        (302, "text/html"),
        (401, "application/json"),
        (403, "application/json"),
    ] {
        assert!(response_status(n, Some(content), None).is_err());
    }
    assert!(response_status(200, Some("application/json; charset=utf-8"), None).is_ok());
}

#[tokio::test(start_paused = true)]
async fn retry_budget_is_bounded_and_obeys_server_backoff() {
    let mut clock = Pacer::default();
    let start = Instant::now();
    let mut times = vec![];
    let mut send = async |_: Url| {
        times.push(start.elapsed());
        if times.len() == 2 {
            response_status(429, None, Some("11"))?;
        }
        response_status(503, None, None)?;
        Ok(Vec::new())
    };
    let window = Window::PublicationYear(2023);
    let result = clock.read(window, None, &mut send).await;
    assert!(matches!(result, Err(FetchError::Transient)));
    assert_eq!(times.len(), 4);
    for i in 1..4 {
        assert!(times[i] - times[i - 1] >= Duration::from_secs([0, 2, 11, 8][i]));
    }
    for n in [401, 403, 429, 202, 400, 200] {
        let mut count = 0;
        let mut send = async |_: Url| {
            count += 1;
            response_status(n, Some("application/json"), Some("901"))?;
            Ok(b"<html>".to_vec())
        };
        let result = clock.read(window, None, &mut send).await;
        assert!(result.is_err());
        if n == 429 {
            assert_eq!(
                result.err(),
                Some(FetchError::RateLimited(Duration::from_secs(901)))
            );
        }
        assert_eq!(count, 1);
    }
}

#[test]
fn only_registered_https_works_and_public_addresses_are_eligible() {
    assert!(registered(&[HOST.into()], &[ENDPOINT.into()]));
    assert!(!registered(&[], &[ENDPOINT.into()]));
    for bad in [
        "http://api.openalex.org/works",
        "https://other.example.org/works",
        "https://api.openalex.org/works2",
    ] {
        assert!(!registered(&[HOST.into()], &[bad.into()]));
    }
    for s in [
        "127.0.0.1",
        "10.1.2.3",
        "169.254.169.254",
        "::1",
        "::ffff:127.0.0.1",
        "fd00::1",
        "fe80::1",
        "100.64.1.1",
    ] {
        assert!(!public_ip(s.parse().unwrap()));
    }
    assert!(public_ip("1.1.1.1".parse().unwrap()));
    assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
}
