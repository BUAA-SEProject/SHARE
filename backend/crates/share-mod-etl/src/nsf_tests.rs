use super::*;
use serde_json::json;
use std::collections::HashSet;

const PAGE1: &[u8] = include_bytes!(
    "../../../../docs/dev/evidence/data-source-tests/2026-10-24/round1/nsf/page1.json"
);
const PAGE2: &[u8] = include_bytes!(
    "../../../../docs/dev/evidence/data-source-tests/2026-10-24/round1/nsf/page2.json"
);

#[test]
fn archived_awards_are_projects_with_one_based_offsets_and_raw_funding() {
    let mut ids = HashSet::new();
    for (bytes, offset, next) in [(PAGE1, 1, 6), (PAGE2, 6, 11)] {
        let page = parse_page(bytes, offset, 5).unwrap();
        assert_eq!(page.records.len(), 5);
        assert_eq!(page.next_offset, Some(next));
        for record in page.records {
            assert_eq!(record.kind, AchievementType::Project);
            assert_eq!(record.data_scope, DataScope::Real);
            assert_eq!(record.source, "nsf");
            assert_eq!(record.source_fields["id"], record.source_record_id);
            assert!(record.source_fields["fundsObligated"].is_array());
            assert!(!record.title.trim().is_empty());
            assert!(ids.insert(record.source_record_id));
        }
    }
    assert_eq!(ids.len(), 10);
}

fn response(offset: u32, total: u32, awards: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"response":{
        "award":awards,
        "metadata":{"offset":offset, "totalCount":total, "rpp":5}
    }}))
    .unwrap()
}

#[test]
fn malformed_or_stale_pages_cannot_skip_records_or_claim_end_of_stream() {
    let one = json!([{"id":"001","title":"Demo"}]);
    for bytes in [
        response(1, 6, one.clone()),
        response(1, 3, json!([])),
        response(1, 0, one.clone()),
        response(6, 6, one.clone()),
        response(1, 1, json!([{"id":"01&x=1","title":"X"}])),
        response(1, 1, json!([{"id":15,"title":"X"}])),
        response(1, 1, json!([{"id":"001"}])),
        response(1, 1, json!([{"id":"001","title":"X","fundsObligated":1}])),
        br#"{"response":{"award":[],"metadata":{"offset":1,"rpp":5,"totalCount":0,"extra":true}}}"#
            .to_vec(),
        br#"{"response":{"award":[],"metadata":{"offset":1,"rpp":5,"totalCount":0}},"extra":1}"#
            .to_vec(),
        br#"<html>"#.to_vec(),
    ] {
        assert_eq!(
            parse_page(&bytes, 1, 5).err(),
            Some(FetchError::InvalidResponse)
        );
    }
    assert!(parse_page(PAGE1, 1, 6).is_err());
    assert!(parse_page(&response(6, 2, json!([])), 6, 5).is_err());
    let final_page = parse_page(&response(6, 6, one), 6, 5).unwrap();
    assert_eq!(final_page.next_offset, None);
    assert_eq!(final_page.records[0].source_record_id, "001");
    let empty = parse_page(&response(1, 0, json!([])), 1, 5).unwrap();
    assert!(empty.records.is_empty() && empty.next_offset.is_none());
}

#[test]
fn changed_vendor_field_types_do_not_silently_drop_funding_or_dates() {
    for extra in [
        json!({"fundsObligated":[42]}),
        json!({"startDate": {"raw":"changed"}}),
        json!({"fundsObligatedAmt":[100]}),
        json!({"awardeeName":false}),
    ] {
        let mut record = json!({"id":"002","title":"Demo"});
        record
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let bytes = response(1, 1, json!([record]));
        assert_eq!(
            parse_page(&bytes, 1, 5).err(),
            Some(FetchError::InvalidResponse)
        );
    }
}

#[test]
fn nsf_requires_exact_registration_and_a_nonempty_query() {
    let hosts = [HOST.to_owned()];
    let entries = [ENDPOINT.to_owned()];
    assert!(matches!(
        Nsf::new(&[], &entries, "software", 5),
        Err(FetchError::Unregistered)
    ));
    for entry in [
        "https://api.nsf.gov/services/v1/awards.jsonx",
        "http://api.nsf.gov/services/v1/awards.json",
        "https://example.org/services/v1/awards.json",
    ] {
        assert!(matches!(
            Nsf::new(&hosts, &[entry.into()], "software", 5),
            Err(FetchError::Unregistered)
        ));
    }
    for (query, rpp) in [(" ", 5), ("software", 0), ("x", 1001)] {
        assert!(matches!(
            Nsf::new(&hosts, &entries, query, rpp),
            Err(FetchError::InvalidWindow)
        ));
    }
}

#[tokio::test(start_paused = true)]
async fn nsf_retries_the_same_page_without_exposing_a_key_and_paces_following_pages() {
    use std::time::Duration;
    use tokio::time::Instant;
    let mut source = Nsf::new(&[HOST.into()], &[ENDPOINT.into()], "A+B & data", 5).unwrap();
    let mut calls = vec![];
    let start = Instant::now();
    let mut send = async |url: Url| {
        assert_eq!(url.host_str(), Some("api.nsf.gov"));
        assert_eq!(url.path(), "/services/v1/awards.json");
        let params = url
            .query_pairs()
            .into_owned()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(params["rpp"], "5");
        assert_eq!(params["keyword"], "A+B & data");
        assert!(
            params["printFields"]
                .split(',')
                .any(|f| f == "fundsObligated")
        );
        assert!(params["printFields"].split(',').any(|f| f == "agency"));
        assert!(!params.contains_key("api_key"));
        calls.push((params["offset"].clone(), start.elapsed()));
        match calls.len() {
            1 => Err(FetchError::RateLimited(Duration::from_secs(9))),
            2 => Ok(PAGE1.to_vec()),
            _ => Ok(PAGE2.to_vec()),
        }
    };
    assert_eq!(
        source.read_with(0, &mut send).await.err(),
        Some(FetchError::InvalidWindow)
    );
    let first = source.read_with(1, &mut send).await.unwrap();
    let second = source
        .read_with(first.next_offset.unwrap(), &mut send)
        .await
        .unwrap();
    assert_eq!(second.next_offset, Some(11));
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, "1");
    assert_eq!(calls[1].0, "1");
    assert_eq!(calls[2].0, "6");
    assert!(calls[1].1 >= Duration::from_secs(9));
    assert!(calls[2].1 - calls[1].1 >= Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn nsf_stops_on_broken_page_without_transport_retries() {
    let mut source = Nsf::new(&[HOST.into()], &[ENDPOINT.into()], "x", 5).unwrap();
    let mut calls = 0;
    let result = source
        .read_with(6, &mut async |_| {
            calls += 1;
            Ok(PAGE1.to_vec())
        })
        .await;
    assert_eq!(result.err(), Some(FetchError::InvalidResponse));
    assert_eq!(calls, 1);
}
