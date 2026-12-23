//! OpenAlex 资助记录按项目入库。
use crate::{
    envelope::SourceRecord,
    openalex::{self, Page, field_entry, valid_id, year_filter},
    transport::{FetchError, Pacer},
};
use icu_properties::{CodePointMapData, props::Script};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use share_core::AppState;
use share_domain::{AchievementType, DataScope};
use std::collections::HashSet;

const ENDPOINT: &str = "https://api.openalex.org/awards";
const PAGE_SIZE: usize = openalex::MAX_WORKS_PAGE_SIZE;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AwardsQuery {
    pub keyword: Option<String>,
    pub institution_ids: Vec<String>,
    pub funder_id: Option<String>,
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    pub max_records: Option<usize>,
}

impl AwardsQuery {
    pub(crate) fn filter(&self) -> Result<String, FetchError> {
        if (self.institution_ids.is_empty()
            && self.funder_id.is_none()
            && openalex::keyword(&self.keyword).is_none())
            || self.institution_ids.iter().any(|s| !valid_id(s, 'I'))
            || self.funder_id.as_ref().is_some_and(|s| !valid_id(s, 'F'))
            || self.max_records.is_some_and(|n| !(1..=50_000).contains(&n))
        {
            return Err(FetchError::InvalidWindow);
        }
        let mut filters = Vec::new();
        if !self.institution_ids.is_empty() {
            filters.push(format!(
                "institution_awarded.id:{}",
                self.institution_ids.join("|")
            ));
        }
        if let Some(id) = &self.funder_id {
            filters.push(format!("funder.id:{id}"));
        }
        filters.extend(year_filter("start_year", self.year_from, self.year_to)?);
        Ok(filters.join(","))
    }

    pub fn url(&self, cursor: Option<&str>) -> Result<Url, FetchError> {
        self.page_url(cursor, PAGE_SIZE)
    }

    pub(crate) fn page_url(&self, cursor: Option<&str>, size: usize) -> Result<Url, FetchError> {
        Ok(openalex::query_url(
            ENDPOINT,
            &self.filter()?,
            openalex::keyword(&self.keyword),
            size,
            Some(cursor.unwrap_or("*")),
        ))
    }
}

pub struct OpenAlexAwards<'a> {
    key: &'a str,
    pub(crate) clock: Pacer,
}

impl<'a> OpenAlexAwards<'a> {
    pub fn new(
        state: &'a AppState,
        hosts: &[String],
        entries: &[String],
    ) -> Result<Self, FetchError> {
        if !hosts
            .iter()
            .any(|h| h.eq_ignore_ascii_case("api.openalex.org"))
            || !entries.iter().any(|e| e == ENDPOINT)
        {
            return Err(FetchError::Unregistered);
        }
        let key = state
            .config
            .openalex_api_key
            .as_deref()
            .filter(|k| !k.trim().is_empty())
            .ok_or(FetchError::Unconfigured)?;
        Ok(Self {
            key,
            clock: Pacer::default(),
        })
    }

    pub(crate) async fn count(&self, query: &AwardsQuery) -> Result<u64, FetchError> {
        openalex::count(
            ENDPOINT,
            &query.filter()?,
            openalex::keyword(&query.keyword),
            self.key,
        )
        .await
    }

    pub async fn read_page(
        &mut self,
        query: &AwardsQuery,
        cursor: Option<&str>,
    ) -> Result<Page, FetchError> {
        self.read_sized(query, cursor, PAGE_SIZE).await
    }

    pub(crate) async fn read_sized(
        &mut self,
        query: &AwardsQuery,
        cursor: Option<&str>,
        size: usize,
    ) -> Result<Page, FetchError> {
        let key = self.key;
        let bytes = self
            .clock
            .request(query.page_url(cursor, size)?, &mut async |url| {
                openalex::fetch(url, key).await
            })
            .await?;
        openalex::parse_results(&bytes, cursor.unwrap_or("*"), size, award_record)
    }
}

pub fn parse_page(bytes: &[u8], current: &str) -> Result<Page, FetchError> {
    openalex::parse_results(bytes, current, PAGE_SIZE, award_record)
}

fn investigator(person: &Value) -> Option<String> {
    let family = text(&person["family_name"]).unwrap_or_default();
    let given = text(&person["given_name"]).unwrap_or_default();
    let scripts = CodePointMapData::<Script>::new();
    let cjk = family.chars().chain(given.chars()).any(|ch| {
        matches!(
            scripts.get(ch),
            Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul
        )
    });
    let name = if cjk {
        format!("{family}{given}")
    } else {
        format!("{given} {family}").trim().to_owned()
    };
    (!name.is_empty()).then_some(name)
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn amount(value: &Value) -> Option<String> {
    // 从 JSON 的十进制原文取到分，再按第三位小数四舍五入，避免浮点运算丢失分位。
    let raw = value.as_number()?.as_str();
    if raw.starts_with('-') {
        return None;
    }
    let (mantissa, exponent) = match raw.split_once(['e', 'E']) {
        Some((base, power)) => (base, power.parse::<i32>().ok()?),
        None => (raw, 0),
    };
    let (whole, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let places = (whole.len() as i32 + 2).checked_add(exponent)?;
    if places < 0 {
        return Some("0.00".into());
    }
    if places > 18 {
        return None;
    }
    let mut digits = whole
        .bytes()
        .chain(frac.bytes())
        .chain(std::iter::repeat(b'0'));
    let mut cents = digits
        .by_ref()
        .take(places as usize)
        .fold(0u64, |n, b| n * 10 + u64::from(b - b'0'));
    cents += u64::from(digits.next()? >= b'5');
    if cents >= 1_000_000_000_000_000_000 {
        return None;
    }
    if frac.is_empty() && exponent == 0 {
        return Some(whole.into());
    }
    Some(format!("{}.{:02}", cents / 100, cents % 100))
}

fn award_record(raw: Map<String, Value>) -> Result<SourceRecord, FetchError> {
    let raw = Value::Object(raw);
    let id = text(&raw["id"]).ok_or(FetchError::InvalidResponse)?;
    let suffix = id
        .strip_prefix("https://openalex.org/")
        .filter(|s| valid_id(s, 'G') && id.len() <= 320)
        .ok_or(FetchError::InvalidResponse)?;
    let title = match &raw["display_name"] {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => return Err(FetchError::InvalidResponse),
    };
    let funder = match text(&raw["funder"]["display_name"]) {
        Some("National Natural Science Foundation of China") => "国家自然科学基金委员会",
        Some("National Social Science Fund of China") => "全国哲学社会科学工作办公室",
        Some(name) => name,
        None => "OpenAlex Funder",
    };
    let mut fields = Map::new();
    fields.insert("id".into(), json!(id));
    fields.insert("display_name".into(), json!(title));
    fields.insert("funder".into(), json!(funder));
    fields.insert(
        "approval_number".into(),
        json!(text(&raw["funder_award_id"]).unwrap_or(suffix)),
    );
    if let Some(scheme) = text(&raw["funder_scheme"]) {
        fields.insert("program".into(), json!(scheme));
    }
    for (date, year) in [("start_date", "start_year"), ("end_date", "end_year")] {
        if let Some(day) = crate::normalize::iso_day(&raw[date]) {
            fields.insert(date.into(), json!(day));
        } else if let Some(y @ 1000..=9999) = raw[year].as_i64() {
            fields.insert(year.into(), json!(y));
        }
    }
    if let Some(unit) = raw["currency"]
        .as_str()
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
        && let Some(total) = amount(&raw["amount"])
    {
        fields.insert("amount".into(), json!(total));
        fields.insert("currency".into(), json!(unit));
    }

    let lead = &raw["lead_investigator"];
    let co = &raw["co_lead_investigator"];
    let persons = std::iter::once(lead)
        .chain(std::iter::once(co))
        .chain(items(co))
        .filter_map(investigator)
        .collect::<Vec<_>>();
    fields.insert("persons".into(), json!(persons));
    let institutions = &lead["institutions"];
    let awarded = &raw["institution_awarded"];
    let hosts = || std::iter::once(awarded).chain(items(awarded));
    if let Some((inst, name)) = hosts().find_map(|i| Some((i, text(&i["display_name"])?))) {
        fields.insert("host_organization".into(), json!(name));
        if let Some(id) = text(&inst["id"]) {
            fields.insert("host_organization_id".into(), json!(id));
        }
    } else if let Some(name) = text(&lead["affiliation"]["name"])
        .or_else(|| items(institutions).find_map(|i| text(&i["display_name"])))
    {
        fields.insert("organization".into(), json!(name));
    }
    let mut seen = HashSet::new();
    let orgs = hosts()
        .chain(items(institutions))
        .chain(items(&raw["recipients"]))
        .filter_map(|inst| {
            let name = text(&inst["display_name"])?;
            let id = text(&inst["id"])?;
            seen.insert(id).then(|| json!({"id":id,"name":name}))
        })
        .collect();
    fields.insert("implementer_organizations".into(), Value::Array(orgs));

    let mut codes = HashSet::new();
    let topics = std::iter::once(&raw["primary_topic"])
        .chain(items(&raw["topics"]))
        .filter_map(field_entry)
        .filter(|v| codes.insert(v["source_code"].clone()))
        .collect();
    fields.insert("topics".into(), Value::Array(topics));
    Ok(SourceRecord {
        source: "openalex_awards".into(),
        source_record_id: id.into(),
        source_url: Some(id.into()),
        kind: AchievementType::Project,
        title,
        data_scope: DataScope::Real,
        source_fields: fields,
        fields: Map::new(),
    })
}

fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{SourceDate, clean_project};

    #[test]
    fn decimal_amount_preserves_cents() {
        for (raw, expected) in [
            ("9999999999999999.99", "9999999999999999.99"),
            ("1.005", "1.01"),
            ("42", "42"),
        ] {
            assert_eq!(
                amount(&serde_json::from_str(raw).unwrap()).as_deref(),
                Some(expected)
            );
        }
        for bad in [
            json!(-1),
            json!("12"),
            json!(null),
            json!(10000000000000000u64),
        ] {
            assert!(amount(&bad).is_none());
        }
    }

    #[test]
    fn keyword_and_year_do_not_require_a_funder() {
        let q: AwardsQuery =
            serde_json::from_value(json!({"keyword":"能源","year_from":2023,"year_to":2025}))
                .unwrap();
        let url = q.url(None).unwrap();
        assert!(url.query_pairs().any(|(k, v)| k == "search" && v == "能源"));
        assert!(
            url.query_pairs()
                .any(|(k, v)| k == "filter" && v == "start_year:2023-2025")
        );
    }

    #[test]
    fn institution_funder_and_year_filters() {
        let mut query = AwardsQuery {
            institution_ids: vec!["I1".into(), "I2".into()],
            funder_id: Some("F3".into()),
            ..Default::default()
        };
        for (from, to, range) in [
            (Some(2022), Some(2026), "2022-2026"),
            (Some(2024), Some(2024), "2024"),
            (Some(2023), None, ">=2023"),
            (None, Some(2023), "<=2023"),
        ] {
            query.year_from = from;
            query.year_to = to;
            let url = query.url(None).unwrap();
            assert_eq!(url.path(), "/awards");
            let params = url
                .query_pairs()
                .into_owned()
                .collect::<std::collections::HashMap<_, _>>();
            assert_eq!(
                params["filter"],
                format!("institution_awarded.id:I1|I2,funder.id:F3,start_year:{range}")
            );
            assert_eq!(params["cursor"], "*");
            assert_eq!(params["per_page"], "200");
        }
    }

    #[test]
    fn funded_institution_precedes_investigator_affiliation() {
        let raw = json!({"id":"https://openalex.org/G1","display_name":"项目",
            "institution_awarded":{"display_name":"甲大学","id":"https://openalex.org/I1"},
            "lead_investigator":{"affiliation":{"name":"乙大学"}}});
        let row = award_record(raw.as_object().unwrap().clone()).unwrap();
        assert_eq!(row.source_fields["host_organization"], "甲大学");
        assert_eq!(
            row.source_fields["host_organization_id"],
            "https://openalex.org/I1"
        );
        assert_eq!(
            clean_project(&row, 2026).unwrap().host.as_deref(),
            Some("甲大学")
        );
        assert_eq!(
            row.source_fields["implementer_organizations"],
            json!([{"name":"甲大学","id":"https://openalex.org/I1"}])
        );
    }

    #[test]
    fn clean_award_with_people_organizations_and_fields() {
        let inst = json!({"id":"https://openalex.org/I1","display_name":"甲大学"});
        let topic =
            json!({"field":{"id":"https://openalex.org/fields/17","display_name":"计算机科学"}});
        let raw = json!({"id":"https://openalex.org/G4385088244","display_name":"测试项目",
            "funder":{"display_name":"National Natural Science Foundation of China"},
            "funder_award_id":" ","funder_scheme":" 专项 ","start_date":"2023-01-01","start_year":2022,"end_year":2027,
            "amount":1234.56,"currency":"CNY",
            "lead_investigator":{"given_name":" 明 ","family_name":"李","institutions":[inst]},
            "co_lead_investigator":{"given_name":" Alice ","family_name":"Lee"},
            "recipients":[inst,{"id":"I2","display_name":"乙大学"}],"primary_topic":topic,"topics":[topic]});
        let bytes =
            serde_json::to_vec(&json!({"meta":{"next_cursor":"abc"},"results":[raw]})).unwrap();
        let page = parse_page(&bytes, "*").unwrap();
        assert_eq!(page.next_cursor.as_deref(), Some("abc"));
        let row = &page.records[0];
        let project = clean_project(row, 2026).unwrap();
        assert!(!project.needs_review);
        assert_eq!(project.approval_number, "G4385088244");
        assert_eq!(project.funder, "国家自然科学基金委员会");
        assert_eq!(project.investigators, ["李明", "Alice Lee"]);
        assert_eq!(project.amount.unwrap().cents, 123456);
        assert_eq!(project.host.as_deref(), Some("甲大学"));
        assert_eq!(project.end, SourceDate::Year(2027));
        assert!(!row.source_fields.contains_key("start_year"));
        assert_eq!(
            row.source_fields["implementer_organizations"],
            json!([{"id":"https://openalex.org/I1","name":"甲大学"},{"id":"I2","name":"乙大学"}])
        );
        assert_eq!(
            row.source_fields["topics"],
            json!([{"source_system":"openalex-field","source_version":"v1","source_code":"17","display_name":"计算机科学"}])
        );
    }
}
