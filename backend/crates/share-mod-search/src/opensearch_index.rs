//! 阶段 B：OpenSearch `SearchIndex`（PIT + `search_after`，对齐 ADR04 / verify-search-v2）。

use async_trait::async_trait;
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::ScholarId;
use share_storage::AppConfig;
use uuid::Uuid;

use crate::cursor::SearchCursorPayload;
use crate::error::search_backend_unavailable;
use crate::ports::{
    AchievementSearchHits, IndexedAchievementHit, IndexedScholarHit, ScholarSearchHits, SearchIndex,
};
use crate::query::{SearchMode, SearchQuery, SearchSort};
use crate::text::{ParsedQueryText, try_canonicalize_doi};

pub struct OpenSearchIndex {
    base_url: String,
    works_index: String,
    scholars_index: String,
    client: reqwest::Client,
}

impl OpenSearchIndex {
    pub fn from_config(config: &AppConfig) -> Self {
        Self::new(
            &config.opensearch_url,
            &config.opensearch_works_index,
            &config.opensearch_scholars_index,
        )
    }

    pub fn new(
        base_url: impl Into<String>,
        works_index: impl Into<String>,
        scholars_index: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            works_index: works_index.into(),
            scholars_index: scholars_index.into(),
            client: reqwest::Client::new(),
        }
    }

    async fn open_pit(&self, index: &str) -> Result<String, AppError> {
        let url = format!("{}/{}/_pit?keep_alive=10m", self.base_url, index);
        let resp = self
            .client
            .post(&url)
            .send()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(search_backend_unavailable(format!(
                "opensearch PIT open failed: {body}"
            )));
        }
        let v: Value = resp
            .json()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        v.get("pit_id")
            .and_then(|x| x.as_str())
            .map(str::to_string)
            .ok_or_else(|| search_backend_unavailable("opensearch PIT response missing pit_id"))
    }

    async fn search_raw(&self, body: Value) -> Result<Value, AppError> {
        let url = format!("{}/_search", self.base_url);
        let resp = self
            .client
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(search_backend_unavailable(format!(
                "opensearch search failed: {text}"
            )));
        }
        resp.json()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))
    }

    fn works_query_and_sort(query: &SearchQuery, parsed: &ParsedQueryText) -> (Value, Value) {
        let mut filters = vec![
            json!({"term": {"data_scope": data_scope_str(query.data_scope)}}),
            json!({"term": {"publication_status": "published"}}),
        ];
        if let Some(y) = query.year_from {
            filters.push(json!({"range": {"statistical_year": {"gte": y}}}));
        }
        if let Some(y) = query.year_to {
            filters.push(json!({"range": {"statistical_year": {"lte": y}}}));
        }
        if !query.types.is_empty() {
            let types: Vec<&str> = query
                .types
                .iter()
                .map(|t| match t {
                    share_domain::AchievementType::Paper => "paper",
                    share_domain::AchievementType::Patent => "patent",
                    share_domain::AchievementType::Project => "project",
                    share_domain::AchievementType::Award => "award",
                })
                .collect();
            filters.push(json!({"terms": {"type": types}}));
        }
        if !query.topic_ids.is_empty() {
            filters.push(json!({"terms": {"topic_ids": query.topic_ids}}));
        }
        if !query.organization_ids.is_empty() {
            filters.push(json!({"terms": {"organization_ids": query.organization_ids}}));
        }

        let must = if let Some(doi) = &parsed.doi {
            let canon = try_canonicalize_doi(doi).unwrap_or_else(|| doi.to_ascii_lowercase());
            json!({"term": {"doi": {"value": canon, "boost": 100000.0}}})
        } else if parsed.is_browse() {
            json!({"match_all": {}})
        } else {
            let norm_q = parsed.normalized.clone();
            let all_terms_must: Vec<Value> = parsed
                .terms
                .iter()
                .map(|term| {
                    json!({
                        "multi_match": {
                            "query": term,
                            "fields": ["title^5", "keywords^3", "author_names^2", "venue^1"],
                            "operator": "and"
                        }
                    })
                })
                .collect();
            json!({
                "bool": {
                    "should": [
                        {"term": {"normalized_title": {"value": norm_q, "boost": 10000.0}}},
                        {"bool": {"must": all_terms_must}}
                    ],
                    "minimum_should_match": 1
                }
            })
        };

        let sort = match query.sort.unwrap_or(SearchSort::Relevance) {
            SearchSort::Time => json!([
                {"statistical_year": {"order": "desc", "missing": "_last"}},
                {"_score": {"order": "desc"}},
                {"public_id": {"order": "asc"}}
            ]),
            SearchSort::Relevance => json!([
                {"_score": {"order": "desc"}},
                {"statistical_year": {"order": "desc", "missing": "_last"}},
                {"public_id": {"order": "asc"}}
            ]),
        };

        (
            json!({"bool": { "filter": filters, "must": [must] }}),
            sort,
        )
    }

    fn scholars_query_and_sort(query: &SearchQuery, parsed: &ParsedQueryText) -> (Value, Value) {
        let mut filters = vec![
            json!({"term": {"data_scope": data_scope_str(query.data_scope)}}),
            json!({"term": {"publication_status": "published"}}),
        ];
        if !query.organization_ids.is_empty() || query.year_from.is_some() || query.year_to.is_some()
        {
            let mut nested_must = Vec::new();
            if !query.organization_ids.is_empty() {
                nested_must.push(json!({
                    "terms": {"confirmed_works.affiliation_org_id": query.organization_ids}
                }));
            }
            if let Some(y) = query.year_from {
                nested_must.push(json!({
                    "range": {"confirmed_works.statistical_year": {"gte": y}}
                }));
            }
            if let Some(y) = query.year_to {
                nested_must.push(json!({
                    "range": {"confirmed_works.statistical_year": {"lte": y}}
                }));
            }
            filters.push(json!({
                "nested": {
                    "path": "confirmed_works",
                    "query": {"bool": {"must": nested_must}}
                }
            }));
        }

        let must = if parsed.is_browse() {
            json!({"match_all": {}})
        } else if let Some(orcid) = parsed.terms.iter().find(|t| t.contains('-') && t.len() >= 19) {
            json!({"term": {"orcid": {"value": orcid, "boost": 100000.0}}})
        } else {
            let q = query.q.trim();
            json!({
                "bool": {
                    "should": [
                        {"term": {"normalized_name": {"value": q.to_ascii_lowercase(), "boost": 10000.0}}},
                        {"match": {"name": {"query": q, "operator": "and"}}},
                        {"match": {"aliases": {"query": q, "operator": "and"}}}
                    ],
                    "minimum_should_match": 1
                }
            })
        };

        (
            json!({"bool": { "filter": filters, "must": [must] }}),
            json!([
                {"_score": {"order": "desc"}},
                {"public_id": {"order": "asc"}}
            ]),
        )
    }

    async fn run_paged(
        &self,
        index: &str,
        query_body: Value,
        sort: Value,
        page_size: i32,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<(String, u64, Vec<(Uuid, f64, Vec<Value>, Value)>, Option<Vec<Value>>, chrono::DateTime<Utc>), AppError>
    {
        let expires_at = Utc::now() + Duration::minutes(10);
        let (pit_id, search_after) = if let Some(c) = cursor {
            (c.snapshot_id.clone(), Some(c.search_after.clone()))
        } else {
            (self.open_pit(index).await?, None)
        };

        let mut body = json!({
            "size": page_size,
            "track_total_hits": true,
            "query": query_body,
            "sort": sort,
            "pit": {"id": pit_id, "keep_alive": "10m"}
        });
        if let Some(sa) = search_after {
            body["search_after"] = Value::Array(sa);
        }

        let raw = self.search_raw(body).await?;
        let total = raw
            .pointer("/hits/total/value")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let hits = raw
            .pointer("/hits/hits")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut out = Vec::new();
        let mut next_after = None;
        for h in &hits {
            let id = h
                .pointer("/_source/public_id")
                .and_then(|v| v.as_str())
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| search_backend_unavailable("hit missing public_id"))?;
            let score = h.get("_score").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let sort_vals = h
                .get("sort")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let source = h.get("_source").cloned().unwrap_or(Value::Null);
            next_after = Some(sort_vals.clone());
            out.push((id, score, sort_vals, source));
        }

        let next = if hits.len() as i32 >= page_size {
            next_after
        } else {
            None
        };

        Ok((pit_id, total, out, next, expires_at))
    }

    fn achievement_summary(source: &Value) -> Value {
        json!({
            "id": source.get("public_id"),
            "type": source.get("type"),
            "title": source.get("title"),
            "statistical_year": source.get("statistical_year"),
            "authors_display": source.get("author_names").cloned().unwrap_or_else(|| json!([])),
            "confirmed_scholar_ids": source.get("scholar_ids").cloned().unwrap_or_else(|| json!([])),
            "organization_roles": source.get("organization_roles").cloned().unwrap_or_else(|| json!([])),
            "source_names": [],
            "data_scope": source.get("data_scope"),
            "missing_fields": []
        })
    }

    fn scholar_summary(source: &Value) -> Value {
        let mut reps = source
            .get("confirmed_works")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        reps.sort_by(|a, b| {
            let ya = a.get("statistical_year").and_then(|v| v.as_i64()).unwrap_or(0);
            let yb = b.get("statistical_year").and_then(|v| v.as_i64()).unwrap_or(0);
            yb.cmp(&ya)
        });
        reps.truncate(2);
        let rep_objs: Vec<Value> = reps
            .into_iter()
            .map(|w| {
                json!({
                    "id": w.get("achievement_id"),
                    "type": w.get("type"),
                    "title": "",
                    "statistical_year": w.get("statistical_year"),
                    "date_precision": "year",
                    "data_scope": source.get("data_scope"),
                    "type_details": {},
                    "identifiers": {},
                    "authors_display": [],
                    "confirmed_scholars": [],
                    "organization_relations": [],
                    "classifications": [],
                    "keywords": [],
                    "source_refs": [],
                    "updated_at": source.get("updated_at")
                })
            })
            .collect();
        json!({
            "id": source.get("public_id"),
            "name": source.get("name"),
            "source_affiliation_and_years": [],
            "representative_achievements": rep_objs,
            "claim_state": source.get("claim_state").cloned().unwrap_or_else(|| json!("unclaimed")),
            "portal_url": format!("/scholars/{}", source.get("public_id").and_then(|v| v.as_str()).unwrap_or("")),
            "missing_fields": []
        })
    }
}

fn data_scope_str(scope: share_domain::DataScope) -> &'static str {
    match scope {
        share_domain::DataScope::Real => "real",
        share_domain::DataScope::Simulated => "simulated",
        share_domain::DataScope::Mixed => "real",
    }
}

#[async_trait]
impl SearchIndex for OpenSearchIndex {
    async fn search_achievements(
        &self,
        query: &SearchQuery,
        parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<AchievementSearchHits, AppError> {
        if cursor.is_some_and(|c| c.mode != SearchMode::Achievement) {
            return Err(search_backend_unavailable("cursor mode mismatch"));
        }
        let (query_body, sort) = Self::works_query_and_sort(query, parsed);
        let (snapshot_id, total, hits, next, expires_at) = self
            .run_paged(
                &self.works_index,
                query_body,
                sort,
                query.page_size,
                cursor,
            )
            .await?;
        Ok(AchievementSearchHits {
            total,
            snapshot_id,
            hits: hits
                .into_iter()
                .map(|(id, bm25, sa, source)| IndexedAchievementHit {
                    public_id: id,
                    bm25,
                    search_after: sa,
                    summary: Self::achievement_summary(&source),
                })
                .collect(),
            next_search_after: next,
            expires_at,
        })
    }

    async fn search_scholars(
        &self,
        query: &SearchQuery,
        parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<ScholarSearchHits, AppError> {
        if cursor.is_some_and(|c| c.mode != SearchMode::Scholar) {
            return Err(search_backend_unavailable("cursor mode mismatch"));
        }
        let (query_body, sort) = Self::scholars_query_and_sort(query, parsed);
        let (snapshot_id, total, hits, next, expires_at) = self
            .run_paged(
                &self.scholars_index,
                query_body,
                sort,
                query.page_size,
                cursor,
            )
            .await?;
        Ok(ScholarSearchHits {
            total,
            snapshot_id,
            hits: hits
                .into_iter()
                .map(|(id, bm25, sa, source)| IndexedScholarHit {
                    public_id: id,
                    bm25,
                    search_after: sa,
                    summary: Self::scholar_summary(&source),
                })
                .collect(),
            next_search_after: next,
            expires_at,
        })
    }

    async fn list_scholar_achievements(
        &self,
        scholar_id: ScholarId,
        query: &SearchQuery,
        parsed: &ParsedQueryText,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<AchievementSearchHits, AppError> {
        let (mut query_body, sort) = Self::works_query_and_sort(query, parsed);
        if let Some(filter) = query_body
            .pointer_mut("/bool/filter")
            .and_then(|v| v.as_array_mut())
        {
            filter.push(json!({"term": {"scholar_ids": scholar_id.0.to_string()}}));
        }
        let (snapshot_id, total, hits, next, expires_at) = self
            .run_paged(
                &self.works_index,
                query_body,
                sort,
                query.page_size,
                cursor,
            )
            .await?;
        Ok(AchievementSearchHits {
            total,
            snapshot_id,
            hits: hits
                .into_iter()
                .map(|(id, bm25, sa, source)| IndexedAchievementHit {
                    public_id: id,
                    bm25,
                    search_after: sa,
                    summary: Self::achievement_summary(&source),
                })
                .collect(),
            next_search_after: next,
            expires_at,
        })
    }
}

impl OpenSearchIndex {
    /// 投影写入 / 删除（阶段 B 投影 tick 使用）。
    pub async fn index_work_doc(&self, doc: &Value) -> Result<(), AppError> {
        let id = doc
            .get("public_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| search_backend_unavailable("work doc missing public_id"))?;
        let url = format!("{}/{}/_doc/{}", self.base_url, self.works_index, id);
        let resp = self
            .client
            .put(&url)
            .json(doc)
            .send()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        if !resp.status().is_success() {
            let t = resp.text().await.unwrap_or_default();
            return Err(search_backend_unavailable(format!(
                "index work failed: {t}"
            )));
        }
        Ok(())
    }

    pub async fn delete_work_doc(&self, public_id: Uuid) -> Result<(), AppError> {
        let url = format!(
            "{}/{}/_doc/{}",
            self.base_url, self.works_index, public_id
        );
        let resp = self
            .client
            .delete(&url)
            .send()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        if resp.status().as_u16() == 404 {
            return Ok(());
        }
        if !resp.status().is_success() {
            let t = resp.text().await.unwrap_or_default();
            return Err(search_backend_unavailable(format!(
                "delete work failed: {t}"
            )));
        }
        Ok(())
    }

    pub async fn index_scholar_doc(&self, doc: &Value) -> Result<(), AppError> {
        let id = doc
            .get("public_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| search_backend_unavailable("scholar doc missing public_id"))?;
        let url = format!("{}/{}/_doc/{}", self.base_url, self.scholars_index, id);
        let resp = self
            .client
            .put(&url)
            .json(doc)
            .send()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        if !resp.status().is_success() {
            let t = resp.text().await.unwrap_or_default();
            return Err(search_backend_unavailable(format!(
                "index scholar failed: {t}"
            )));
        }
        Ok(())
    }

    pub async fn delete_scholar_doc(&self, public_id: Uuid) -> Result<(), AppError> {
        let url = format!(
            "{}/{}/_doc/{}",
            self.base_url, self.scholars_index, public_id
        );
        let resp = self
            .client
            .delete(&url)
            .send()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        if resp.status().as_u16() == 404 {
            return Ok(());
        }
        if !resp.status().is_success() {
            let t = resp.text().await.unwrap_or_default();
            return Err(search_backend_unavailable(format!(
                "delete scholar failed: {t}"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::SearchIndex;
    use crate::query::SearchQuery;
    use crate::text::{ParsedQueryText, parse_query_text};
    use share_domain::ScholarId;
    use share_storage::AppConfig;
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn sample_query(mode: &str, q: &str) -> SearchQuery {
        serde_json::from_value(json!({
            "mode": mode,
            "q": q,
            "page_size": 2,
            "data_scope": "real"
        }))
        .expect("sample SearchQuery")
    }

    fn rich_achievement_query() -> SearchQuery {
        serde_json::from_value(json!({
            "mode": "achievement",
            "q": "graph mining",
            "year_from": 2020,
            "year_to": 2024,
            "types": ["paper", "patent", "project", "award"],
            "topic_ids": ["11111111-1111-1111-1111-111111111111"],
            "organization_ids": ["22222222-2222-2222-2222-222222222222"],
            "sort": "time",
            "page_size": 10,
            "data_scope": "simulated"
        }))
        .expect("rich SearchQuery")
    }

    fn test_app_config(opensearch_url: &str) -> AppConfig {
        AppConfig {
            app_env: "test".into(),
            api_host: "127.0.0.1".into(),
            api_port: 0,
            app_secret: "test-app-secret-for-search-module-cov".into(),
            public_base_url: None,
            trust_proxy_headers: false,
            database_url: "postgres://unused:unused@127.0.0.1:1/share".into(),
            opensearch_url: opensearch_url.into(),
            opensearch_works_index: "share_works".into(),
            opensearch_scholars_index: "share_scholars".into(),
            s3_endpoint: None,
            s3_region: "us-east-1".into(),
            s3_access_key: None,
            s3_secret_key: None,
            s3_bucket_raw_sources: "share-raw-sources".into(),
            s3_bucket_claim_proofs: "share-claim-proofs".into(),
            smtp_host: None,
            smtp_port: None,
            smtp_from: None,
            smtp_tls_enabled: false,
            smtp_password: None,
            smtp_secret_configured: false,
            orcid_client_id: None,
            orcid_client_secret: None,
            orcid_configured: false,
            orcid_redirect_uri: None,
            orcid_env: None,
            openalex_api_key: None,
            openalex_configured: false,
            maintenance_mode: false,
        }
    }

    fn hit(id: Uuid, score: f64, sort: Vec<Value>) -> Value {
        json!({
            "_score": score,
            "sort": sort,
            "_source": {
                "public_id": id.to_string(),
                "type": "paper",
                "title": "Graph Mining",
                "statistical_year": 2024,
                "author_names": ["Ada"],
                "scholar_ids": [],
                "organization_roles": [],
                "data_scope": "real",
                "name": "Ada Lovelace",
                "claim_state": "unclaimed",
                "confirmed_works": [
                    {"achievement_id": id.to_string(), "type": "paper", "statistical_year": 2024},
                    {"achievement_id": Uuid::new_v4().to_string(), "type": "patent", "statistical_year": 2020},
                    {"achievement_id": Uuid::new_v4().to_string(), "type": "award", "statistical_year": 2019}
                ],
                "updated_at": "2024-01-01T00:00:00Z"
            }
        })
    }

    #[test]
    fn works_query_covers_filters_doi_browse_and_sorts() {
        let rich = rich_achievement_query();
        let parsed = parse_query_text(&rich.q);
        let (body, sort) = OpenSearchIndex::works_query_and_sort(&rich, &parsed);
        assert!(body.pointer("/bool/filter").unwrap().as_array().unwrap().len() >= 5);
        assert_eq!(sort[0]["statistical_year"]["order"], "desc");

        let doi_q = sample_query("achievement", "10.5555/example");
        let doi_parsed = parse_query_text(&doi_q.q);
        let (doi_body, rel_sort) = OpenSearchIndex::works_query_and_sort(&doi_q, &doi_parsed);
        assert!(doi_body.to_string().contains("doi"));
        assert_eq!(rel_sort[0]["_score"]["order"], "desc");

        let browse = sample_query("achievement", "   ");
        let browse_parsed = parse_query_text(&browse.q);
        let (browse_body, _) = OpenSearchIndex::works_query_and_sort(&browse, &browse_parsed);
        assert!(browse_body.to_string().contains("match_all"));

        assert_eq!(data_scope_str(share_domain::DataScope::Real), "real");
        assert_eq!(data_scope_str(share_domain::DataScope::Simulated), "simulated");
        assert_eq!(data_scope_str(share_domain::DataScope::Mixed), "real");
    }

    #[test]
    fn scholars_query_covers_nested_orcid_name_and_browse() {
        let nested: SearchQuery = serde_json::from_value(json!({
            "mode": "scholar",
            "q": "Alice",
            "organization_ids": ["22222222-2222-2222-2222-222222222222"],
            "year_from": 2018,
            "year_to": 2022,
            "page_size": 5,
            "data_scope": "mixed"
        }))
        .unwrap();
        let parsed = parse_query_text(&nested.q);
        let (body, _) = OpenSearchIndex::scholars_query_and_sort(&nested, &parsed);
        assert!(body.to_string().contains("confirmed_works"));

        // 切词会拆掉 ORCID 连字符；此处直接构造整段 term 以覆盖 orcid 分支。
        let orcid_q = sample_query("scholar", "0000-0002-1825-0097");
        let orcid_parsed = ParsedQueryText {
            raw: orcid_q.q.clone(),
            normalized: "0000-0002-1825-0097".into(),
            doi: None,
            terms: vec!["0000-0002-1825-0097".into()],
        };
        let (orcid_body, _) = OpenSearchIndex::scholars_query_and_sort(&orcid_q, &orcid_parsed);
        assert!(orcid_body.to_string().contains("orcid"));

        let browse = sample_query("scholar", "");
        let browse_parsed = parse_query_text(&browse.q);
        let (browse_body, _) = OpenSearchIndex::scholars_query_and_sort(&browse, &browse_parsed);
        assert!(browse_body.to_string().contains("match_all"));
    }

    #[test]
    fn summaries_truncate_representatives_and_map_fields() {
        let id = Uuid::new_v4();
        let source = hit(id, 1.0, vec![json!(1.0), json!(id.to_string())])["_source"].clone();
        let ach = OpenSearchIndex::achievement_summary(&source);
        assert_eq!(ach["title"], "Graph Mining");
        let sch = OpenSearchIndex::scholar_summary(&source);
        assert_eq!(
            sch["representative_achievements"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(sch["portal_url"].as_str().unwrap().contains(&id.to_string()));
    }

    #[test]
    fn from_config_trims_trailing_slash() {
        let cfg = test_app_config("http://127.0.0.1:9200/");
        let idx = OpenSearchIndex::from_config(&cfg);
        assert_eq!(idx.base_url, "http://127.0.0.1:9200");
        assert_eq!(idx.works_index, "share_works");
    }

    async fn mount_pit_and_search(server: &MockServer, hits: Vec<Value>, total: u64) {
        Mock::given(method("POST"))
            .and(path_regex(r".*/_pit"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"pit_id": "pit-abc"})))
            .mount(server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/_search"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "hits": {"total": {"value": total}, "hits": hits}
            })))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn search_achievements_first_page_and_cursor_page() {
        let server = MockServer::start().await;
        let id1 = Uuid::from_bytes([1; 16]);
        let id2 = Uuid::from_bytes([2; 16]);
        mount_pit_and_search(
            &server,
            vec![
                hit(id1, 9.0, vec![json!(9.0), json!(id1.to_string())]),
                hit(id2, 8.0, vec![json!(8.0), json!(id2.to_string())]),
            ],
            5,
        )
        .await;

        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        let q = sample_query("achievement", "graph");
        let parsed = parse_query_text(&q.q);
        let page = idx
            .search_achievements(&q, &parsed, None)
            .await
            .expect("first page");
        assert_eq!(page.total, 5);
        assert_eq!(page.snapshot_id, "pit-abc");
        assert_eq!(page.hits.len(), 2);
        assert!(page.next_search_after.is_some());

        // 翻页复用 PIT，不再 open_pit
        let cursor = SearchCursorPayload {
            mode: SearchMode::Achievement,
            snapshot_id: "pit-abc".into(),
            query_fingerprint: q.fingerprint(),
            expires_at: Utc::now() + Duration::minutes(5),
            search_after: vec![json!(8.0), json!(id2.to_string())],
        };
        let page2 = idx
            .search_achievements(&q, &parsed, Some(&cursor))
            .await
            .expect("cursor page");
        assert_eq!(page2.snapshot_id, "pit-abc");
    }

    #[tokio::test]
    async fn search_scholars_and_list_scholar_achievements() {
        let server = MockServer::start().await;
        let id = Uuid::from_bytes([3; 16]);
        mount_pit_and_search(
            &server,
            vec![hit(id, 1.0, vec![json!(1.0), json!(id.to_string())])],
            1,
        )
        .await;
        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        let q = sample_query("scholar", "Ada");
        let parsed = parse_query_text(&q.q);
        let page = idx.search_scholars(&q, &parsed, None).await.unwrap();
        assert_eq!(page.hits.len(), 1);
        assert!(page.next_search_after.is_none()); // size 2 but only 1 hit

        let aq = sample_query("achievement", "graph");
        let ap = parse_query_text(&aq.q);
        let listed = idx
            .list_scholar_achievements(ScholarId(id), &aq, &ap, None)
            .await
            .unwrap();
        assert_eq!(listed.total, 1);
    }

    #[tokio::test]
    async fn cursor_mode_mismatch_and_http_error_paths() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/_pit"))
            .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
            .mount(&server)
            .await;
        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        let q = sample_query("achievement", "x");
        let parsed = parse_query_text(&q.q);
        assert!(idx.search_achievements(&q, &parsed, None).await.is_err());

        let bad_cursor = SearchCursorPayload {
            mode: SearchMode::Scholar,
            snapshot_id: "x".into(),
            query_fingerprint: "y".into(),
            expires_at: Utc::now() + Duration::minutes(5),
            search_after: vec![],
        };
        assert!(
            idx.search_achievements(&q, &parsed, Some(&bad_cursor))
                .await
                .is_err()
        );
        assert!(
            idx.search_scholars(&sample_query("scholar", "x"), &parsed, Some(&SearchCursorPayload {
                mode: SearchMode::Achievement,
                snapshot_id: "x".into(),
                query_fingerprint: "y".into(),
                expires_at: Utc::now() + Duration::minutes(5),
                search_after: vec![],
            }))
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn pit_missing_id_and_search_raw_failure_and_bad_hit() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/_pit"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server)
            .await;
        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        let q = sample_query("achievement", "x");
        let parsed = parse_query_text(&q.q);
        assert!(idx.search_achievements(&q, &parsed, None).await.is_err());

        let server2 = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/_pit"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"pit_id": "p"})))
            .mount(&server2)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/_search"))
            .respond_with(ResponseTemplate::new(400).set_body_string("bad query"))
            .mount(&server2)
            .await;
        let idx2 = OpenSearchIndex::new(server2.uri(), "share_works", "share_scholars");
        assert!(idx2.search_achievements(&q, &parsed, None).await.is_err());

        let server3 = MockServer::start().await;
        mount_pit_and_search(
            &server3,
            vec![json!({"_score": 1.0, "sort": [], "_source": {}})],
            1,
        )
        .await;
        let idx3 = OpenSearchIndex::new(server3.uri(), "share_works", "share_scholars");
        assert!(idx3.search_achievements(&q, &parsed, None).await.is_err());
    }

    #[tokio::test]
    async fn index_and_delete_docs_cover_success_404_and_errors() {
        let server = MockServer::start().await;
        let id = Uuid::from_bytes([9; 16]);
        Mock::given(method("PUT"))
            .and(path_regex(r".*/_doc/.*"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({"result": "created"})))
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path_regex(r".*/_doc/.*"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        idx.index_work_doc(&json!({"public_id": id.to_string(), "title": "t"}))
            .await
            .unwrap();
        idx.index_scholar_doc(&json!({"public_id": id.to_string(), "name": "n"}))
            .await
            .unwrap();
        idx.delete_work_doc(id).await.unwrap();
        idx.delete_scholar_doc(id).await.unwrap();
        assert!(
            idx.index_work_doc(&json!({"title": "no-id"}))
                .await
                .is_err()
        );
        assert!(
            idx.index_scholar_doc(&json!({"name": "no-id"}))
                .await
                .is_err()
        );

        let server_err = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path_regex(r".*/_doc/.*"))
            .respond_with(ResponseTemplate::new(500).set_body_string("fail"))
            .mount(&server_err)
            .await;
        Mock::given(method("DELETE"))
            .and(path_regex(r".*/_doc/.*"))
            .respond_with(ResponseTemplate::new(500).set_body_string("fail"))
            .mount(&server_err)
            .await;
        let idx_err = OpenSearchIndex::new(server_err.uri(), "share_works", "share_scholars");
        assert!(
            idx_err
                .index_work_doc(&json!({"public_id": id.to_string()}))
                .await
                .is_err()
        );
        assert!(
            idx_err
                .index_scholar_doc(&json!({"public_id": id.to_string()}))
                .await
                .is_err()
        );
        assert!(idx_err.delete_work_doc(id).await.is_err());
        assert!(idx_err.delete_scholar_doc(id).await.is_err());
    }
}
