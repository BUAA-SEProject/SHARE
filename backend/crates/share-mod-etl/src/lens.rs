//! The Lens 专利检索。滚动请求只携带服务端返回的游标和字段清单。
use crate::{
    envelope::SourceRecord,
    normalize::iso_day,
    transport::{self, FetchError, MAX_PAGE_BYTES},
};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use share_domain::{AchievementType, DataScope};
use std::collections::HashSet;

const HOST: &str = "api.lens.org";
const ENDPOINT: &str = "https://api.lens.org/patent/search";
const PAGE_SIZE: usize = 100;
const INCLUDE: &[&str] = &[
    "lens_id",
    "jurisdiction",
    "doc_number",
    "kind",
    "date_published",
    "biblio.publication_reference",
    "biblio.application_reference",
    "biblio.application_number",
    "biblio.invention_title",
    "biblio.parties.applicants",
    "biblio.parties.inventors",
    "biblio.parties.owners_all",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LensQuery {
    pub keyword: Option<String>,
    #[serde(default)]
    pub applicants: Vec<String>,
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    #[serde(default = "granted")]
    pub granted_only: bool,
    #[serde(default)]
    pub jurisdictions: Vec<String>,
    pub max_records: Option<usize>,
}

fn granted() -> bool {
    true
}

fn jurisdiction(s: &str) -> bool {
    s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase())
}

impl LensQuery {
    pub(crate) fn validate(&self) -> Result<(), FetchError> {
        if (self.applicants.is_empty() && crate::openalex::keyword(&self.keyword).is_none())
            || self.applicants.len() > 30
            || self
                .applicants
                .iter()
                .any(|s| s.trim().is_empty() || s.contains('\0'))
            || self.jurisdictions.iter().any(|s| !jurisdiction(s))
            || self
                .max_records
                .is_some_and(|n| !(1..=100_000).contains(&n))
            || [self.year_from, self.year_to]
                .into_iter()
                .flatten()
                .any(|y| !(1000..=9999).contains(&y))
            || matches!((self.year_from,self.year_to),(Some(a),Some(b)) if a>b)
        {
            return Err(FetchError::InvalidWindow);
        }
        Ok(())
    }

    fn count_body(&self) -> Result<Value, FetchError> {
        let mut body = self.body(None)?;
        Ok(json!({"query":body["query"].take(),"size":0}))
    }

    pub fn body(&self, scroll_id: Option<&str>) -> Result<Value, FetchError> {
        self.validate()?;
        if let Some(id) = scroll_id {
            return Ok(json!({"scroll_id":id,"scroll":"2m","include":INCLUDE}));
        }
        let mut must = Vec::new();
        if self.granted_only {
            must.push(json!({"term":{"publication_type":"GRANTED_PATENT"}}));
        }
        let mut dates = Map::new();
        if let Some(y) = self.year_from {
            dates.insert("gte".into(), json!(format!("{y}-01-01")));
        }
        if let Some(y) = self.year_to {
            dates.insert("lte".into(), json!(format!("{y}-12-31")));
        }
        if !dates.is_empty() {
            must.push(json!({"range":{"date_published":dates}}));
        }
        if !self.jurisdictions.is_empty() {
            must.push(json!({"terms":{"jurisdiction":self.jurisdictions}}));
        }
        let should = self
            .applicants
            .iter()
            .map(|name| json!({"match_phrase":{"applicant.name":name.trim()}}))
            .collect::<Vec<_>>();
        if !should.is_empty() {
            must.push(json!({"bool":{"should":should,"minimum_should_match":1}}));
        }
        if let Some(term) = crate::openalex::keyword(&self.keyword) {
            must.push(json!({"multi_match":{"query":term,"fields":["title","abstract"]}}));
        }
        Ok(json!({"query":{"bool":{"must":must}},"size":PAGE_SIZE,"scroll":"2m","include":INCLUDE}))
    }
}

pub struct LensPatents {
    key: String,
}

pub struct Page {
    pub records: Vec<SourceRecord>,
    pub next_scroll_id: Option<String>,
    pub total_count: Option<u64>,
}

impl LensPatents {
    pub fn new(hosts: &[String], entries: &[String]) -> Result<Self, FetchError> {
        if !hosts.iter().any(|h| h.eq_ignore_ascii_case(HOST))
            || !entries.iter().any(|e| e == ENDPOINT)
        {
            return Err(FetchError::Unregistered);
        }
        let key = std::env::var("LENS_API_KEY")
            .ok()
            .filter(|k| !k.trim().is_empty())
            .ok_or(FetchError::Unconfigured)?;
        Ok(Self { key })
    }

    async fn post(&self, body: Value) -> Result<Vec<u8>, FetchError> {
        let bytes = serde_json::to_vec(&body).map_err(|_| FetchError::InvalidWindow)?;
        transport::post_json(HOST, Url::parse(ENDPOINT).unwrap(), self.key.trim(), bytes).await
    }

    pub(crate) async fn count(&self, query: &LensQuery) -> Result<u64, FetchError> {
        let bytes = self.post(query.count_body()?).await?;
        let response: Value =
            serde_json::from_slice(&bytes).map_err(|_| FetchError::InvalidResponse)?;
        response["total"]
            .as_u64()
            .ok_or(FetchError::InvalidResponse)
    }

    pub async fn read_page(
        &self,
        query: &LensQuery,
        scroll_id: Option<&str>,
    ) -> Result<Page, FetchError> {
        let response = self.post(query.body(scroll_id)?).await;
        scroll_response(response, query.granted_only, scroll_id.is_some())
    }
}

fn scroll_response(
    response: Result<Vec<u8>, FetchError>,
    granted_only: bool,
    continuing: bool,
) -> Result<Page, FetchError> {
    match response {
        Err(FetchError::Rejected(400 | 404)) if continuing => Err(FetchError::CursorExpired),
        Err(FetchError::Rejected(204)) => Ok(Page {
            records: vec![],
            next_scroll_id: None,
            total_count: None,
        }),
        result => parse_page(&result?, granted_only),
    }
}

#[derive(Deserialize)]
struct Response {
    data: Vec<Value>,
    scroll_id: Option<String>,
    #[serde(default)]
    total: Value,
}

pub fn parse_page(bytes: &[u8], granted_only: bool) -> Result<Page, FetchError> {
    if bytes.len() > MAX_PAGE_BYTES {
        return Err(FetchError::InvalidResponse);
    }
    let Response {
        data,
        scroll_id,
        total,
    } = serde_json::from_slice(bytes).map_err(|_| FetchError::InvalidResponse)?;
    if data.len() > PAGE_SIZE {
        return Err(FetchError::InvalidResponse);
    }
    let next_scroll_id = if data.is_empty() { None } else { scroll_id };
    let records = data
        .iter()
        .map(|item| patent_record(item, granted_only))
        .collect::<Result<_, _>>()?;
    Ok(Page {
        records,
        next_scroll_id,
        total_count: total.as_u64(),
    })
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn cn_application(s: &str) -> Option<String> {
    let compact = s.trim_start_matches("CN").replace('.', "");
    let digits = compact.get(..12)?;
    if !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let check = match &compact.as_bytes()[12..] {
        [] => {
            let sum = digits
                .bytes()
                .zip([2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5])
                .map(|(d, w)| u32::from(d - b'0') * w)
                .sum::<u32>();
            b"0123456789X"[(sum % 11) as usize]
        }
        [c @ (b'0'..=b'9' | b'X')] => *c,
        _ => return None,
    };
    Some(format!("{digits}.{}", char::from(check)))
}

fn application(office: &str, biblio: &Value) -> Option<String> {
    let reference = text(&biblio["application_reference"]["doc_number"]);
    let number = text(&biblio["application_number"]);
    match office {
        "CN" => reference.and_then(cn_application).or_else(|| {
            let digits = number?
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == 'X')
                .collect::<String>();
            cn_application(&digits)
        }),
        "US" => number.or(reference).map(str::to_owned),
        _ => reference.or(number).map(str::to_owned),
    }
}

fn names(list: &Value) -> Vec<&str> {
    let mut seen = HashSet::new();
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| text(&p["extracted_name"]["value"]))
        .filter(|name| seen.insert(*name))
        .collect()
}

fn patent_record(item: &Value, granted_only: bool) -> Result<SourceRecord, FetchError> {
    let id = text(&item["lens_id"]).ok_or(FetchError::InvalidResponse)?;
    let url = format!("https://www.lens.org/lens/patent/{id}");
    let biblio = &item["biblio"];
    let reference = &biblio["publication_reference"];
    let titles = biblio["invention_title"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let title = titles
        .iter()
        .filter(|t| t["lang"] == "zh")
        .chain(titles)
        .find_map(|t| text(&t["text"]))
        .unwrap_or_default();
    let office = text(&item["jurisdiction"])
        .or_else(|| text(&reference["jurisdiction"]))
        .map(str::to_ascii_uppercase)
        .filter(|s| jurisdiction(s))
        .ok_or(FetchError::InvalidResponse)?;
    let doc = text(&item["doc_number"])
        .or_else(|| text(&reference["doc_number"]))
        .ok_or(FetchError::InvalidResponse)?;
    let kind = text(&item["kind"])
        .or_else(|| text(&reference["kind"]))
        .ok_or(FetchError::InvalidResponse)?;
    let publication_number = format!("{office}{doc}{kind}");
    let kind = crate::patent::lens_kind(&office, kind);
    let is_grant = granted_only
        || matches!(
            (office.as_str(), kind),
            ("CN", "B" | "U" | "S") | ("US", "B1" | "B2")
        );
    let parties = &biblio["parties"];
    let organizations = |role: &str| {
        names(&parties[role])
            .into_iter()
            .map(|name| json!({"name":name,"id":name}))
            .collect::<Vec<_>>()
    };
    let mut fields = Map::new();
    fields.insert("office".into(), json!(office));
    fields.insert(
        "application_number".into(),
        json!(application(&office, biblio)),
    );
    fields.insert("publication_number".into(), json!(publication_number));
    fields.insert("kind_code".into(), json!(kind));
    fields.insert("inventors".into(), json!(names(&parties["inventors"])));
    fields.insert(
        "applicant_organizations".into(),
        Value::Array(organizations("applicants")),
    );
    fields.insert(
        "rightsholder_organizations".into(),
        Value::Array(organizations("owners_all")),
    );
    if let Some(day) = iso_day(&biblio["application_reference"]["date"]) {
        fields.insert("application_date".into(), json!(day));
    }
    fields.insert("is_grant".into(), json!(is_grant));
    if is_grant {
        fields.insert("grant_evidence_url".into(), json!(url));
    }
    if let Some(day) = iso_day(&item["date_published"]).or_else(|| iso_day(&reference["date"])) {
        fields.insert("published_on".into(), json!(day));
        if is_grant {
            fields.insert("grant_date".into(), json!(day));
            fields.insert("granted_on_precision".into(), json!("day"));
        }
    }
    Ok(SourceRecord {
        source: "lens_patents".into(),
        source_record_id: id.into(),
        source_url: Some(url),
        kind: AchievementType::Patent,
        title: title.into(),
        data_scope: DataScope::Real,
        source_fields: fields,
        fields: Map::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patent::clean_patent;

    #[test]
    fn keyword_count_uses_the_same_query_without_scroll() {
        let q: LensQuery =
            serde_json::from_value(json!({"keyword":" 光谱 ","granted_only":false})).unwrap();
        let count = q.count_body().unwrap();
        assert_eq!(
            count,
            json!({"size":0,"query":{"bool":{"must":[
                {"multi_match":{"fields":["title","abstract"],"query":"光谱"}}
            ]}}})
        );
        assert_eq!(count["query"], q.body(None).unwrap()["query"]);
    }

    #[test]
    fn phrases_and_scroll() {
        let query: LensQuery = serde_json::from_value(json!({
            "applicants":["甲大学","Example University"],
            "year_from":2022,"year_to":2026,"jurisdictions":["CN","US"]
        }))
        .unwrap();
        let body = query.body(None).unwrap();
        assert_eq!(body["size"], 100);
        assert_eq!(
            body["query"]["bool"]["must"],
            json!([
                {"term":{"publication_type":"GRANTED_PATENT"}},
                {"range":{"date_published":{"gte":"2022-01-01","lte":"2026-12-31"}}},
                {"terms":{"jurisdiction":["CN","US"]}},
                {"bool":{"should":[{"match_phrase":{"applicant.name":"甲大学"}},{"match_phrase":{"applicant.name":"Example University"}}],"minimum_should_match":1}}
            ])
        );
        assert_eq!(
            query.body(Some("a+/=")).unwrap(),
            json!({"scroll_id":"a+/=","scroll":"2m","include":INCLUDE})
        );
        let end = parse_page(br#"{"data":[],"scroll_id":"old"}"#, true).unwrap();
        assert!(end.records.is_empty() && end.next_scroll_id.is_none());
    }

    #[test]
    fn no_content_ends_scroll_but_expiry_is_an_error() {
        let response = |status| transport::response_status(status, None, None).map(|_| Vec::new());
        for status in [400, 404] {
            assert!(matches!(
                scroll_response(response(status), true, true),
                Err(FetchError::CursorExpired)
            ));
            assert!(matches!(
                scroll_response(response(status), true, false),
                Err(FetchError::Rejected(_))
            ));
        }
        let end = scroll_response(response(204), true, true).unwrap();
        assert!(end.records.is_empty() && end.next_scroll_id.is_none());
        assert!(matches!(
            scroll_response(response(410), true, true),
            Err(FetchError::Rejected(410))
        ));
    }

    #[test]
    fn cnipa_archive_numbers() {
        // 归档 normalized-records.jsonl 中的中国申请号，含校验位 X 和 0。
        for full in ["201310232042.3", "201310633348.X", "201310269469.0"] {
            assert_eq!(cn_application(&full[..12]).as_deref(), Some(full));
            assert_eq!(
                cn_application(&full.replace('.', "")).as_deref(),
                Some(full)
            );
        }
    }

    #[test]
    fn cn_and_us_grants_can_publish() {
        for (office, kind, number, expected) in [
            ("CN", "B2", "201310633348", "201310633348.X"),
            ("US", "B1", "123", "16123456"),
        ] {
            let inventor = json!({"extracted_name":{"value":" 甲 "}});
            let item = json!({"lens_id":"123-456","doc_number":"9876543","kind":kind,
                "biblio":{"publication_reference":{"jurisdiction":office,"date":"2024-02-01"},
                "application_reference":{"doc_number":number,"date":"2013-01-01"},"application_number":"16/123,456",
                "invention_title":[{"lang":"en","text":"Title"},{"lang":"zh","text":"专利"}],
                "parties":{"inventors":[inventor,inventor],"applicants":[{"extracted_name":{"value":" 甲大学 "}}]}}});
            let bytes = serde_json::to_vec(&json!({"data":[item],"scroll_id":"abc+/="})).unwrap();
            let page = parse_page(&bytes, true).unwrap();
            assert_eq!(page.next_scroll_id.as_deref(), Some("abc+/="));
            let row = &page.records[0];
            assert_eq!(row.title, "专利");
            assert_eq!(
                row.source_fields["publication_number"],
                format!("{office}9876543{kind}")
            );
            let code = if office == "CN" { "B" } else { kind };
            assert_eq!(row.source_fields["kind_code"], code);
            let orgs = json!([{"id":"甲大学","name":"甲大学"}]);
            assert_eq!(row.source_fields["applicant_organizations"], orgs);
            assert_eq!(row.source_fields["rightsholder_organizations"], json!([]));
            let mut owned = item.clone();
            owned["biblio"]["parties"]["owners_all"] =
                json!([{"extracted_name":{"value":"乙大学"}}]);
            assert_eq!(
                patent_record(&owned, true).unwrap().source_fields["rightsholder_organizations"],
                json!([{"id":"乙大学","name":"乙大学"}])
            );
            let patent = clean_patent(row, 2026).unwrap();
            assert_eq!(patent.application_number, expected);
            assert_eq!(
                patent.version.publication_number,
                format!("{office}9876543{code}")
            );
            assert_eq!(patent.inventors, ["甲"]);
            assert!(patent.can_publish());
        }
    }
}
