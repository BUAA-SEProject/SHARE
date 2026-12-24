use super::*;
use crate::envelope::parse_line;
use serde_json::json;

fn record(source: &str, fields: Value) -> SourceRecord {
    let row = json!({
        "kind": "paper", "source": source, "source_record_id": "W1",
        "title": "  Ｇraph   Mining　", "source_url": "https://example.org/W1",
        "source_fields": fields
    });
    parse_line(&serde_json::to_vec(&row).unwrap()).unwrap()
}

#[test]
fn crossref_without_authors_keeps_month_precision_and_never_invents_a_contributor() {
    let row = record(
        "crossref",
        json!({
            "type":"journal-article", "id": "10.1234/ABC",
            "date":{"date-parts":[[1967,1]]}, "authors":[]
        }),
    );
    let paper = clean_paper(&row, 2026).unwrap();
    assert!(paper.authors.is_empty());
    assert_eq!(paper.date, PublicationDate::Month(1967, 1));
    assert_eq!(paper.doi.as_deref(), Some("10.1234/abc"));
    assert_eq!(paper.normalized_title, "Graph Mining");
    assert_eq!(row.title, "  Ｇraph   Mining　");
}

#[test]
fn openalex_keeps_order_and_only_the_affiliations_of_each_byline() {
    let row = record(
        "openalex",
        json!({
            "type":"article", "publication_date":"2024-02-29", "publication_year":2024,
            "primary_location":{"source":{"display_name":"Journal of Graphs"}},
            "authorships":[
              {"author":{"id":"https://openalex.org/A1","display_name":"Li","orcid":"https://orcid.org/0000-0002-1825-0097"},
               "raw_author_name":"Li  M.", "institutions":[{"display_name":"University A","id":"https://openalex.org/I1","ror":"https://ror.org/abc"}]},
              {"author":{"id":null,"display_name":"Li  M."},"institutions":[]}
            ],
            "institutions":[{"display_name":"Other institution"}]
        }),
    );
    let paper = clean_paper(&row, 2026).unwrap();
    assert_eq!(
        paper.date,
        PublicationDate::Day(NaiveDate::from_ymd_opt(2024, 2, 29).unwrap())
    );
    assert_eq!(paper.venue.as_deref(), Some("Journal of Graphs"));
    assert_eq!(paper.authors.len(), 2);
    let (first, second) = (&paper.authors[0], &paper.authors[1]);
    assert_eq!((first.order, second.order), (1, 2));
    assert_eq!(first.raw_name, "Li  M.");
    assert_eq!(first.normalized_name, "li m.");
    assert_eq!(
        first.source_author_key.as_deref(),
        Some("https://openalex.org/A1")
    );
    assert_eq!(first.orcid.as_deref(), Some("0000-0002-1825-0097"));
    assert_eq!(first.institutions[0].name, "University A");
    assert_eq!(
        first.institutions[0].source_id.as_deref(),
        Some("https://openalex.org/I1")
    );
    assert_eq!(
        first.institutions[0].ror.as_deref(),
        Some("https://ror.org/abc")
    );
    assert_eq!(second.raw_name, first.raw_name);
    assert!(second.source_author_key.is_none() && second.institutions.is_empty());
}

#[test]
fn keyword_case_folding_preserves_raw_terms_and_excludes_topic_labels() {
    let row = record(
        "openalex",
        json!({
            "type":"article", "topics":[{"id":"T1","display_name":"Data science"}],
            "keywords":[{"display_name":" Ｇraph  Mining "},"graph MINING","", "Straße", "STRASSE"]
        }),
    );
    let paper = clean_paper(&row, 2026).unwrap();
    assert_eq!(paper.keywords, ["graph mining", "strasse"]);
    assert_eq!(paper.raw_keywords[0], " Ｇraph  Mining ");
    assert_eq!(paper.topics[0]["display_name"], "Data science");
    assert_eq!(paper.keyword_rule_version, "kw-v1");
    let row = record(
        "openalex",
        json!({"type":"article", "topics":["Data science"]}),
    );
    let paper = clean_paper(&row, 2026).unwrap();
    assert!(paper.keywords.is_empty());
    assert_eq!(paper.date, PublicationDate::Unknown);
}

#[test]
fn doi_normalization_rejects_bad_strong_keys_without_erasing_source_evidence() {
    for (value, expected) in [
        ("  ＤＯＩ： 10.1234/Mixed ", Some("10.1234/mixed")),
        ("HTTPS://DOI.ORG/10.55555/X.Y", Some("10.55555/x.y")),
        ("10.123/X", None),
        ("10.1234/", None),
        ("10.1234/X Y", None),
        ("10.12x4/X", None),
        ("abc/1", None),
    ] {
        let row = record("openalex", json!({"type":"article", "doi":value}));
        assert_eq!(clean_paper(&row, 2026).unwrap().doi.as_deref(), expected);
        assert_eq!(row.source_fields["doi"], value);
    }
}

#[test]
fn date_precision_and_review_keep_invalid_and_future_dates_distinct_from_missing() {
    for (fields, expected) in [
        (json!({"year":2020}), PublicationDate::Year(2020)),
        (
            json!({"publication_date":"2022-02-29"}),
            PublicationDate::NeedsReview,
        ),
        (
            json!({"publication_date":"2024-02-29","publication_year":2023}),
            PublicationDate::NeedsReview,
        ),
        (json!({"year":2027}), PublicationDate::NeedsReview),
        (json!({"year":0}), PublicationDate::NeedsReview),
        (json!({"year":null}), PublicationDate::Unknown),
    ] {
        let mut row = record("openalex", fields);
        row.source_fields.insert("type".into(), json!("article"));
        assert_eq!(clean_paper(&row, 2026).unwrap().date, expected);
    }
}

#[test]
fn arxiv_keeps_preprint_identity_and_ordered_names_without_source_ids() {
    let mut row = record(
        "arxiv",
        json!({"published":"2026-10-22T17:23:39Z","authors":["同名","同名"]}),
    );
    row.source_record_id = "http://arxiv.org/abs/2610.12345v12".into();
    let paper = clean_paper(&row, 2026).unwrap();
    assert_eq!(paper.source_record_key, "http://arxiv.org/abs/2610.12345");
    assert_eq!(paper.source_version.as_deref(), Some("v12"));
    assert_eq!(paper.paper_kind, "preprint");
    assert_eq!(paper.authors.len(), 2);
    assert!(paper.authors.iter().all(|a| a.source_author_key.is_none()));
    assert_eq!(
        paper.date,
        PublicationDate::Day(NaiveDate::from_ymd_opt(2026, 10, 22).unwrap())
    );
}

#[test]
fn full_venue_and_affiliation_survive_before_database_projection() {
    let row = record(
        "openalex",
        json!({"type":"article","venue":"刊".repeat(500),
        "authors":[{"name":"Li","id":"键".repeat(300),"institutions":["所".repeat(300)]}]}),
    );
    let p = clean_paper(&row, 2026).unwrap();
    assert_eq!(p.venue.as_ref().unwrap().chars().count(), 500);
    assert_eq!(p.authors[0].institutions[0].name.chars().count(), 300);
    assert_eq!(
        p.authors[0]
            .source_author_key
            .as_ref()
            .unwrap()
            .chars()
            .count(),
        300
    );
}

#[test]
fn unsupported_type_and_malformed_or_oversize_fields_are_not_published() {
    use PaperError::*;
    for (fields, error) in [
        (json!({"type":"reference-entry"}), UnsupportedType),
        (json!({"type":"article","authors":123}), InvalidAuthor),
        (
            json!({"type":"article","authors":[{"name":"A","id":"键".repeat(301)}]}),
            InvalidAuthor,
        ),
        (
            json!({"type":"article","keywords":["x".repeat(101)]}),
            InvalidKeyword,
        ),
        (
            json!({"type":"article","keywords":(0..51).map(|i|i.to_string()).collect::<Vec<_>>()}),
            InvalidKeyword,
        ),
        (
            json!({"type":"article","venue":"x".repeat(501)}),
            InvalidVenue,
        ),
        (
            json!({"type":"article","authors":["x".repeat(201)]}),
            InvalidAuthor,
        ),
        (
            json!({"type":"article","authors":[{"name":"Li","institutions":["x".repeat(301)]}]}),
            InvalidInstitution,
        ),
    ] {
        let row = record("openalex", fields);
        assert_eq!(clean_paper(&row, 2026).unwrap_err(), error);
    }
    let mut row = record("openalex", json!({"type":"article"}));
    row.title = " 　".into();
    assert_eq!(clean_paper(&row, 2026).unwrap_err(), InvalidTitle);
}

#[test]
fn offline_signatures_keep_only_explicit_identity_and_affiliation_evidence() {
    let mut row = record(
        "europepmc",
        json!({
            "pubYear":"2026", "journalInfo":{"journal":{"title":"Quarterly"}}
        }),
    );
    row.fields.insert(
        "authors".into(),
        json!([{
            "fullName":"Author One",
            "authorId":{"type":"ORCID","value":"0000-0002-1825-0097"},
            "authorAffiliationDetailsList":{"authorAffiliation":[
                {"affiliation":"Department A"},
                {"affiliation":"Author, contact@example.org"}
            ]}
        }]),
    );
    let paper = clean_paper(&row, 2026).unwrap();
    assert_eq!(paper.date, PublicationDate::Year(2026));
    assert_eq!(paper.venue.as_deref(), Some("Quarterly"));
    let author = &paper.authors[0];
    assert_eq!(author.orcid.as_deref(), Some("0000-0002-1825-0097"));
    assert!(author.source_author_key.is_none());
    assert_eq!(author.institutions.len(), 1);
    assert_eq!(author.institutions[0].name, "Department A");

    let row = record(
        "crossref",
        json!({"type":"proceedings-article","authors":[
            {"given":"Alex","family":"Li","affiliation":[{"name":"Institute B"}]}
        ]}),
    );
    let paper = clean_paper(&row, 2026).unwrap();
    assert_eq!(paper.paper_kind, "conference-paper");
    assert_eq!(paper.authors[0].raw_name, "Alex Li");
    assert_eq!(paper.authors[0].institutions[0].name, "Institute B");
}

#[test]
fn archived_openalex_uses_flattened_byline_and_does_not_infer_identity_from_names() {
    let row = record(
        "openalex",
        json!({
            "type":"article", "authors":[{"name":"Name Only","id":null,
            "orcid":null,"institutions":["School A"]}], "year":2022
        }),
    );
    let paper = clean_paper(&row, 2026).unwrap();
    assert_eq!(paper.authors[0].raw_name, "Name Only");
    assert!(paper.authors[0].source_author_key.is_none());
    assert_eq!(paper.authors[0].institutions[0].name, "School A");
    assert_eq!(paper.date, PublicationDate::Year(2022));
}

#[test]
fn orcid_strict_format_and_invalid_byline() {
    for raw in [
        "0000-0002-1825-009X",
        "  HtTp://Orcid.Org/ 0000-0002-1825-009x ",
        "HTTPS://ORCID.ORG/0000-0002-1825-009X",
    ] {
        assert_eq!(normalize_orcid(raw).as_deref(), Some("0000-0002-1825-009X"));
    }
    for raw in [
        "",
        "0000000218250097",
        "0000-0002-1825-009",
        "0000-0002-1825-00977",
        "0000_0002-1825-0097",
        "000X-0002-1825-0097",
        "0000-0002-1825-009Y",
        "https://other.org/0000-0002-1825-0097",
        "0000-0002-1825-009７",
    ] {
        assert_eq!(normalize_orcid(raw), None);
    }
    let row = record(
        "openalex",
        json!({"type":"article","authorships":[
            {"author":{"display_name":"Li","orcid":"invalid"}}
        ]}),
    );
    assert_eq!(clean_paper(&row, 2026).unwrap().authors[0].orcid, None);
}

#[test]
fn archive_reads_collector_payload_and_flat_record() {
    let fields = json!({"type":"article","authorships":[{"author":{
        "display_name":"Li","orcid":"https://orcid.org/0000-0002-1825-009x"
    }}]});
    let mut row = record("openalex", fields.clone());
    row.data_scope = share_domain::DataScope::Simulated;
    let source =
        crate::source::PreparedSource::from_record(&row, "v1", "test", chrono::Utc::now()).unwrap();
    let bytes = source.private_bytes();
    let stored = crate::source::parse_archive_record(&bytes).unwrap();
    assert_eq!(stored.data_scope, row.data_scope);
    let flat = serde_json::to_vec(&json!({
        "kind":"paper","source":"openalex","source_record_id":"W1","title":"Paper",
        "source_url":"https://example.org/W1","source_fields":fields
    }))
    .unwrap();
    for rec in [stored, crate::source::parse_archive_record(&flat).unwrap()] {
        let paper = clean_paper(&rec, 2026).unwrap();
        assert_eq!(
            paper.authors[0].orcid.as_deref(),
            Some("0000-0002-1825-009X")
        );
    }
}
