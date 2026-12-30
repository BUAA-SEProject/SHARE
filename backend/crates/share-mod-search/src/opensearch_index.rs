//! 阶段 B：OpenSearch `SearchIndex`（PIT + `search_after`，对齐 ADR04 / verify-search-v2）。

use crate::cursor::CURSOR_TTL;
use crate::ports::SnapshotStats;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::{DataScope, ScholarId};
use share_storage::AppConfig;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, RwLock};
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
    pit_cache: RwLock<HashMap<String, CachedPit>>,
    pit_cache_ttl: Duration,
    works_refresh: Mutex<()>,
    scholars_refresh: Mutex<()>,
    page_cache: RwLock<HashMap<PageCacheKey, CachedPage>>,
    scholar_expansion_cache: RwLock<HashMap<ExpansionCacheKey, CachedExpansion>>,
}

type IndexPage = (
    String,
    u64,
    SnapshotStats,
    Vec<(Uuid, f64, Vec<Value>, Value)>,
    Option<Vec<Value>>,
    DateTime<Utc>,
);
type PageCacheKey = (String, String);
type ExpansionCacheKey = (u8, Vec<String>);

const BROWSE_TTL: Duration = Duration::from_secs(15);
const SEARCH_PAGE_CACHE_LIMIT: usize = 512;
const SCHOLAR_EXPANSION_CACHE_LIMIT: usize = 256;
const MAX_CHINESE_NAME_LOOKUP_TERMS: usize = 8;
const MAX_MATCHED_SCHOLARS_PER_LOOKUP: usize = 50;

#[derive(Debug, Clone, Default)]
struct WorksScholarExpansion {
    /// 每个 2-4 字中文词在 `share_scholars` 精确命中的公开学者 public_id。
    exact_by_term: HashMap<String, Vec<String>>,
    /// 保守版兜底：仅当整条查询是单个 2-4 字中文词且精确中文学者为空时，
    /// 按拼音变体在 `share_scholars` 命中的公开学者 public_id（低权重兜底）。
    fallback_pinyin_scholar_ids: Vec<String>,
}

fn is_han_char(c: char) -> bool {
    matches!(
        c,
        '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}'
    )
}

fn is_chinese_name_term(term: &str) -> bool {
    let count = term.chars().count();
    (2..=4).contains(&count) && term.chars().all(is_han_char)
}

struct CachedPage {
    created_at: Instant,
    last_used: Instant,
    slot: Arc<Mutex<Option<IndexPage>>>,
    ready: Option<IndexPage>,
}

struct CachedExpansion {
    created_at: Instant,
    last_used: Instant,
    expansion: WorksScholarExpansion,
}

fn scope_tag(scope: DataScope) -> u8 {
    match scope {
        DataScope::Real => 0,
        DataScope::Simulated => 1,
        DataScope::Mixed => 2,
    }
}

struct CachedPit {
    pit_id: String,
    created_at: Instant,
}

fn bulk_body(index: &str, docs: &[(Uuid, Option<Value>)]) -> String {
    use std::fmt::Write;
    let mut body = String::new();
    for (id, doc) in docs {
        let action = if doc.is_some() { "index" } else { "delete" };
        let header = json!({(action): {"_index":index, "_id":id}});
        writeln!(body, "{header}").unwrap();
        if let Some(doc) = doc {
            writeln!(body, "{doc}").unwrap();
        }
    }
    body
}

fn bulk_result(
    docs: &[(Uuid, Option<Value>)],
    response: &Value,
) -> Result<(bool, Vec<Uuid>), AppError> {
    let items = response["items"]
        .as_array()
        .filter(|items| items.len() == docs.len())
        .ok_or_else(|| search_backend_unavailable("批量写入回执数量不符"))?;
    let mut missing_fields = false;
    let mut failed = Vec::new();
    for ((id, doc), item) in docs.iter().zip(items) {
        let result = &item[if doc.is_some() { "index" } else { "delete" }];
        let status = result["status"].as_u64().unwrap_or_default();
        if (200..300).contains(&status)
            || (doc.is_none() && status == 404 && result["error"].is_null())
        {
            continue;
        }
        missing_fields |= result["error"]
            .to_string()
            .contains("strict_dynamic_mapping_exception");
        failed.push(*id);
    }
    Ok((missing_fields, failed))
}

const COMPOUND_SURNAMES: &[(&str, &str)] = &[
    ("欧阳", "ouyang"),
    ("司马", "sima"),
    ("上官", "shangguan"),
    ("诸葛", "zhuge"),
    ("皇甫", "huangfu"),
    ("尉迟", "yuchi"),
    ("慕容", "murong"),
    ("长孙", "zhangsun"),
    ("宇文", "yuwen"),
    ("司徒", "situ"),
    ("司空", "sikong"),
    ("端木", "duanmu"),
    ("公孙", "gongsun"),
    ("南宫", "nangong"),
    ("夏侯", "xiahou"),
    ("东方", "dongfang"),
    ("西门", "ximen"),
    ("独孤", "dugu"),
    ("令狐", "linghu"),
    ("闻人", "wenren"),
    ("申屠", "shentu"),
    ("公冶", "gongye"),
    ("澹台", "tantai"),
    ("宗政", "zongzheng"),
    ("濮阳", "puyang"),
    ("淳于", "chunyu"),
    ("太叔", "taishu"),
    ("轩辕", "xuanyuan"),
    ("闾丘", "lvqiu"),
    ("百里", "baili"),
];

fn polyphone_surname(c: char) -> Option<&'static str> {
    Some(match c {
        '单' => "shan",
        '解' => "xie",
        '区' => "ou",
        '查' => "zha",
        '仇' => "qiu",
        '曾' => "zeng",
        '沈' => "shen",
        '任' => "ren",
        '盖' => "ge",
        '朴' => "piao",
        '柏' => "bai",
        '乐' => "yue",
        '缪' => "miao",
        '翟' => "zhai",
        '覃' => "qin",
        '贾' => "jia",
        '石' => "shi",
        '盛' => "sheng",
        '种' => "chong",
        '冼' => "xian",
        '燕' => "yan",
        '折' => "she",
        '繁' => "po",
        '纪' => "ji",
        _ => return None,
    })
}

fn name_pinyin(q: &str) -> Option<Vec<String>> {
    use pinyin::ToPinyin;
    if !(2..=4).contains(&q.chars().count()) {
        return None;
    }
    let syllables = q
        .to_pinyin()
        .map(|p| p.map(|v| v.plain().replace('ü', "v")))
        .collect::<Option<Vec<_>>>()?;
    let (n, base_surname) = if syllables.len() > 2
        && let Some((_, py)) = COMPOUND_SURNAMES.iter().find(|(s, _)| q.starts_with(*s))
    {
        (2, (*py).to_owned())
    } else {
        let first = q.chars().next()?;
        let py = polyphone_surname(first)
            .map(str::to_owned)
            .unwrap_or_else(|| syllables[0].clone());
        (1, py)
    };
    let mut surnames = vec![base_surname.clone()];
    if base_surname.contains("lv") {
        surnames.push(base_surname.replace("lv", "lyu"));
        surnames.push(base_surname.replace("lv", "lu"));
    } else if base_surname.contains("nv") {
        surnames.push(base_surname.replace("nv", "nu"));
    }

    let raw_given = &syllables[n..];
    let mut given_sets = vec![raw_given.to_vec()];
    if raw_given
        .iter()
        .any(|s| s.contains("lv") || s.contains("nv"))
    {
        given_sets.push(
            raw_given
                .iter()
                .map(|s| s.replace("lv", "lu").replace("nv", "nu"))
                .collect(),
        );
        if raw_given.iter().any(|s| s.contains("lv")) {
            given_sets.push(raw_given.iter().map(|s| s.replace("lv", "lyu")).collect());
        }
    }

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut push = |v: String| {
        if out.len() < 24 && seen.insert(v.clone()) {
            out.push(v);
        }
    };

    for g_set in &given_sets {
        let g_concat = g_set.concat();
        for s in &surnames {
            push(format!("{g_concat} {s}"));
            push(format!("{s} {g_concat}"));
        }
    }
    for g_set in &given_sets {
        if g_set.len() == 2 {
            let g_hyphen = format!("{}-{}", g_set[0], g_set[1]);
            for s in &surnames {
                push(format!("{g_hyphen} {s}"));
                push(format!("{s} {g_hyphen}"));
            }
        }
    }
    for g_set in &given_sets {
        if g_set.len() == 2 {
            let g_space = format!("{} {}", g_set[0], g_set[1]);
            for s in &surnames {
                push(format!("{g_space} {s}"));
                push(format!("{s} {g_space}"));
            }
        }
    }
    for g_set in &given_sets {
        let g_concat = g_set.concat();
        for s in &surnames {
            push(format!("{g_concat}{s}"));
            push(format!("{s}{g_concat}"));
        }
    }
    Some(out)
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
        // 只复用连接池，索引名和地址仍取自各自的应用配置。
        static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .connect_timeout(Duration::from_secs(5))
                .pool_max_idle_per_host(128)
                .build()
                .expect("无法初始化 OpenSearch HTTP 客户端")
        });
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            works_index: works_index.into(),
            scholars_index: scholars_index.into(),
            client: CLIENT.clone(),
            pit_cache: RwLock::default(),
            works_refresh: Mutex::default(),
            scholars_refresh: Mutex::default(),
            page_cache: RwLock::default(),
            scholar_expansion_cache: RwLock::default(),
            pit_cache_ttl: Duration::from_secs(
                std::env::var("SHARE_SEARCH_PIT_CACHE_SECS")
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(10),
            ),
        }
    }

    fn pit_request(&self, index: &str) -> reqwest::RequestBuilder {
        self.client.post(format!(
            "{}/{}/_search/point_in_time?keep_alive=5m",
            self.base_url, index
        ))
    }

    async fn open_pit(&self, index: &str) -> Result<String, AppError> {
        let resp = self
            .pit_request(index)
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

    fn refresh_lock(&self, index: &str) -> &Mutex<()> {
        if index == self.works_index {
            &self.works_refresh
        } else {
            &self.scholars_refresh
        }
    }

    async fn first_page_pit(
        &self,
        index: &str,
        open: impl Future<Output = Result<String, AppError>>,
    ) -> Result<String, AppError> {
        if self.pit_cache_ttl.is_zero() {
            return open.await;
        }
        let fresh_id = |pit: &CachedPit| {
            (pit.created_at.elapsed() < self.pit_cache_ttl).then(|| pit.pit_id.clone())
        };
        if let Some(id) = self.pit_cache.read().await.get(index).and_then(fresh_id) {
            return Ok(id);
        }
        // 打开 PIT 期间只锁本索引，其他索引仍可读写快照。
        let _guard = self.refresh_lock(index).lock().await;
        if let Some(id) = self.pit_cache.read().await.get(index).and_then(fresh_id) {
            return Ok(id);
        }
        let pit_id = open.await?;
        self.pit_cache.write().await.insert(
            index.to_owned(),
            CachedPit {
                pit_id: pit_id.clone(),
                created_at: Instant::now(),
            },
        );
        Ok(pit_id)
    }

    fn page_cache_ttl(&self) -> Duration {
        self.pit_cache_ttl.min(BROWSE_TTL)
    }

    async fn get_ready_page(&self, key: &PageCacheKey) -> Option<IndexPage> {
        let ttl = self.page_cache_ttl();
        if ttl.is_zero() {
            return None;
        }
        let cache = self.page_cache.read().await;
        let entry = cache.get(key)?;
        if entry.created_at.elapsed() < ttl {
            entry.ready.clone()
        } else {
            None
        }
    }

    async fn page_slot(&self, key: PageCacheKey) -> Arc<Mutex<Option<IndexPage>>> {
        let ttl = self.page_cache_ttl();
        let now = Instant::now();
        let mut cache = self.page_cache.write().await;
        if let Some(entry) = cache.get_mut(&key) {
            if now.duration_since(entry.created_at) < ttl {
                entry.last_used = now;
                return entry.slot.clone();
            }
            cache.remove(&key);
        }
        if cache.len() >= SEARCH_PAGE_CACHE_LIMIT {
            cache.retain(|_, entry| now.duration_since(entry.created_at) < ttl);
            if cache.len() >= SEARCH_PAGE_CACHE_LIMIT
                && let Some(oldest) = cache
                    .iter()
                    .min_by_key(|(_, entry)| entry.last_used)
                    .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest);
            }
        }
        let slot = Arc::new(Mutex::new(None));
        cache.insert(
            key,
            CachedPage {
                created_at: now,
                last_used: now,
                slot: slot.clone(),
                ready: None,
            },
        );
        slot
    }

    async fn publish_ready_page(&self, key: &PageCacheKey, page: IndexPage) {
        let mut cache = self.page_cache.write().await;
        if let Some(entry) = cache.get_mut(key) {
            entry.ready = Some(page);
            entry.last_used = Instant::now();
        }
    }

    async fn evict_empty_page(&self, key: &PageCacheKey, slot: &Arc<Mutex<Option<IndexPage>>>) {
        let mut cache = self.page_cache.write().await;
        if let Some(entry) = cache.get(key)
            && Arc::ptr_eq(&entry.slot, slot)
            && entry.ready.is_none()
        {
            cache.remove(key);
        }
    }

    async fn invalidate_pit_cache(&self, index: &str) {
        let _guard = self.refresh_lock(index).lock().await;
        self.pit_cache.write().await.remove(index);
        self.page_cache
            .write()
            .await
            .retain(|(cached_index, _), _| cached_index != index);
        if index == self.scholars_index {
            self.scholar_expansion_cache.write().await.clear();
        }
    }

    async fn close_pit(&self, pit_id: &str) {
        let result = self
            .client
            .delete(format!("{}/_search/point_in_time", self.base_url))
            .json(&json!({"id": pit_id}))
            .send()
            .await;
        match result {
            Ok(response) => {
                let status = response.status();
                // 读完回执以复用连接。
                if response.bytes().await.is_err() || !status.is_success() {
                    eprintln!("警告：关闭 OpenSearch PIT 失败，HTTP {status}");
                }
            }
            Err(error) => eprintln!("警告：关闭 OpenSearch PIT 失败，{}", error.without_url()),
        }
    }

    async fn search_raw(&self, body: Value, has_cursor: bool) -> Result<Value, AppError> {
        let url = format!("{}/_search", self.base_url);
        let resp = self
            .client
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if has_cursor
                && (status == reqwest::StatusCode::NOT_FOUND
                    || (status == reqwest::StatusCode::BAD_REQUEST
                        && (text.contains("point_in_time")
                            || text.contains("search_context_missing")
                            || text.contains("pit_id"))))
            {
                return Err(AppError::Conflict {
                    code: "SEARCH_CURSOR_EXPIRED",
                    message: "检索快照已失效，请重新查询".into(),
                });
            }
            return Err(search_backend_unavailable(format!(
                "opensearch search failed: {text}"
            )));
        }
        resp.json()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))
    }

    async fn lookup_scholar_hits(&self, body: &Value) -> Option<Vec<Value>> {
        let url = format!("{}/{}/_search", self.base_url, self.scholars_index);
        let resp = match self.client.post(&url).json(body).send().await {
            Ok(resp) => resp,
            Err(err) => {
                eprintln!("警告：成果检索反查学者失败，{}", err.without_url());
                return None;
            }
        };
        if !resp.status().is_success() {
            let status = resp.status();
            let _ = resp.bytes().await;
            eprintln!("警告：成果检索反查学者失败，HTTP {status}");
            return None;
        }
        match resp.json::<Value>().await {
            Ok(raw) => raw.pointer("/hits/hits").and_then(Value::as_array).cloned(),
            Err(err) => {
                eprintln!("警告：解析学者反查响应失败，{err}");
                None
            }
        }
    }

    async fn resolve_works_scholar_expansion(
        &self,
        query: &SearchQuery,
        parsed: &ParsedQueryText,
    ) -> WorksScholarExpansion {
        if parsed.doi.is_some() || parsed.is_browse() {
            return WorksScholarExpansion::default();
        }
        let candidates: Vec<&str> = parsed
            .terms
            .iter()
            .map(String::as_str)
            .filter(|t| is_chinese_name_term(t))
            .take(MAX_CHINESE_NAME_LOOKUP_TERMS)
            .collect();
        if candidates.is_empty() {
            return WorksScholarExpansion::default();
        }

        let cache_ttl = self.page_cache_ttl();
        let cache_key = (!cache_ttl.is_zero()).then(|| {
            (
                scope_tag(query.data_scope),
                candidates.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
            )
        });
        if let Some(key) = &cache_key
            && let Some(hit) = self
                .scholar_expansion_cache
                .read()
                .await
                .get(key)
                .filter(|entry| entry.created_at.elapsed() < cache_ttl)
        {
            return hit.expansion.clone();
        }

        let single_candidate = candidates.len() == 1;
        let mut exact_body = json!({
            "size": MAX_MATCHED_SCHOLARS_PER_LOOKUP,
            "track_total_hits": false,
            "query": {
                "bool": {
                    "filter": [
                        scope_filter(query.data_scope),
                        {"term": {"publication_status": "published"}}
                    ],
                    "should": [
                        {"terms": {"normalized_name": candidates}},
                        {"terms": {"aliases_exact": candidates}}
                    ],
                    "minimum_should_match": 1
                }
            },
            "sort": [
                {"achievement_count": {"order": "desc", "missing": "_last", "unmapped_type": "integer"}},
                {"public_id": {"order": "asc"}}
            ]
        });
        if single_candidate {
            exact_body["_source"] = json!(false);
        } else {
            exact_body["_source"] = json!({"includes": ["normalized_name", "aliases_exact"]});
        }

        let mut expansion = WorksScholarExpansion::default();
        let Some(exact_hits) = self.lookup_scholar_hits(&exact_body).await else {
            return expansion;
        };

        let mut seen_by_term: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
        for hit in exact_hits {
            let Some(id) = hit
                .get("_id")
                .and_then(Value::as_str)
                .or_else(|| hit.pointer("/_source/public_id").and_then(Value::as_str))
            else {
                continue;
            };
            if single_candidate {
                let term = candidates[0];
                if seen_by_term
                    .entry(term.to_owned())
                    .or_default()
                    .insert(id.to_owned())
                {
                    expansion
                        .exact_by_term
                        .entry(term.to_owned())
                        .or_default()
                        .push(id.to_owned());
                }
                continue;
            }
            let norm_name = hit
                .pointer("/_source/normalized_name")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_lowercase());
            let aliases: Vec<String> = hit
                .pointer("/_source/aliases_exact")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_lowercase())
                .collect();
            for &candidate in &candidates {
                let matched = norm_name.as_deref() == Some(candidate)
                    || aliases.iter().any(|alias| alias == candidate);
                if matched
                    && seen_by_term
                        .entry(candidate.to_owned())
                        .or_default()
                        .insert(id.to_owned())
                {
                    expansion
                        .exact_by_term
                        .entry(candidate.to_owned())
                        .or_default()
                        .push(id.to_owned());
                }
            }
        }

        // 保守版拼音兜底：仅当整条查询是单个 2-4 字中文词且精确中文学者未命中时，
        // 按拼音变体反查尚未回填中文名的公开学者，并以低权重召回其成果。
        if parsed.terms.len() == 1
            && single_candidate
            && expansion.exact_by_term.is_empty()
            && let Some(variants) = name_pinyin(candidates[0])
        {
            let fallback_body = json!({
                "size": MAX_MATCHED_SCHOLARS_PER_LOOKUP,
                "track_total_hits": false,
                "_source": false,
                "query": {
                    "bool": {
                        "filter": [
                            scope_filter(query.data_scope),
                            {"term": {"publication_status": "published"}}
                        ],
                        "should": [
                            {"terms": {"normalized_name": variants}},
                            {"terms": {"aliases_exact": variants}}
                        ],
                        "minimum_should_match": 1
                    }
                },
                "sort": [
                    {"achievement_count": {"order": "desc", "missing": "_last", "unmapped_type": "integer"}},
                    {"public_id": {"order": "asc"}}
                ]
            });
            if let Some(hits) = self.lookup_scholar_hits(&fallback_body).await {
                let mut seen = std::collections::HashSet::new();
                for hit in hits {
                    if let Some(id) = hit
                        .get("_id")
                        .and_then(Value::as_str)
                        .or_else(|| hit.pointer("/_source/public_id").and_then(Value::as_str))
                        && seen.insert(id.to_owned())
                    {
                        expansion.fallback_pinyin_scholar_ids.push(id.to_owned());
                    }
                }
            }
        }

        if let Some(key) = cache_key {
            let now = Instant::now();
            let mut cache = self.scholar_expansion_cache.write().await;
            if cache.len() >= SCHOLAR_EXPANSION_CACHE_LIMIT {
                cache.retain(|_, entry| now.duration_since(entry.created_at) < cache_ttl);
                if cache.len() >= SCHOLAR_EXPANSION_CACHE_LIMIT
                    && let Some(oldest) = cache
                        .iter()
                        .min_by_key(|(_, entry)| entry.last_used)
                        .map(|(k, _)| k.clone())
                {
                    cache.remove(&oldest);
                }
            }
            cache.insert(
                key,
                CachedExpansion {
                    created_at: now,
                    last_used: now,
                    expansion: expansion.clone(),
                },
            );
        }

        expansion
    }

    fn works_query_and_sort(query: &SearchQuery, parsed: &ParsedQueryText) -> (Value, Value) {
        Self::works_query_and_sort_with_expansion(query, parsed, &WorksScholarExpansion::default())
    }

    fn works_query_and_sort_with_expansion(
        query: &SearchQuery,
        parsed: &ParsedQueryText,
        expansion: &WorksScholarExpansion,
    ) -> (Value, Value) {
        let mut filters = vec![
            scope_filter(query.data_scope),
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
        if let Some(role) = query.organization_role {
            let mut joint = vec![json!({"term": {"organization_roles.role": role}})];
            if !query.organization_ids.is_empty() {
                joint.push(json!({"terms": {"organization_roles.organization_id": query.organization_ids}}));
            }
            filters.push(json!({"nested": {"path": "organization_roles", "query": {"bool": {"filter": joint}}}}));
        } else if !query.organization_ids.is_empty() {
            filters.push(json!({"terms": {"organization_ids": query.organization_ids}}));
        }

        let must = if let Some(doi) = &parsed.doi {
            let canon = try_canonicalize_doi(doi).unwrap_or_else(|| doi.to_ascii_lowercase());
            json!({"bool":{"should":[
                {"term":{"doi":{"value":canon,"boost":100000.0}}},
                {"term":{"primary_identifier":{"value":canon,"boost":100000.0}}}
            ],"minimum_should_match":1}})
        } else if parsed.is_browse() {
            json!({"match_all": {}})
        } else {
            let norm_q = parsed.normalized.clone();
            let all_terms_must: Vec<Value> = parsed
                .terms
                .iter()
                .map(|term| {
                    if let Some(scholar_ids) = expansion.exact_by_term.get(term)
                        && !scholar_ids.is_empty()
                    {
                        // 已确认学者的中英文论文/专利按平等作者权重召回，避免中文署名专利压制英文署名论文；
                        // 同时保留非作者字段（标题/关键词等）更高相关性与精确题名/DOI 置顶层级。
                        json!({
                            "dis_max": {
                                "queries": [
                                    {
                                        "multi_match": {
                                            "query": term,
                                            "fields": ["title^5", "keywords^3", "venue^1", "primary_identifier.text^3"],
                                            "operator": "and"
                                        }
                                    },
                                    {
                                        "constant_score": {
                                            "filter": {
                                                "bool": {
                                                    "should": [
                                                        {"terms": {"scholar_ids": scholar_ids}},
                                                        {"match": {"author_names": {"query": term, "operator": "and"}}}
                                                    ],
                                                    "minimum_should_match": 1
                                                }
                                            },
                                            "boost": 20.0
                                        }
                                    }
                                ]
                            }
                        })
                    } else if parsed.terms.len() == 1
                        && !expansion.fallback_pinyin_scholar_ids.is_empty()
                    {
                        json!({
                            "dis_max": {
                                "queries": [
                                    {
                                        "multi_match": {
                                            "query": term,
                                            "fields": ["title^5", "keywords^3", "author_names^2", "venue^1", "primary_identifier.text^3"],
                                            "operator": "and"
                                        }
                                    },
                                    {
                                        "constant_score": {
                                            "filter": {"terms": {"scholar_ids": expansion.fallback_pinyin_scholar_ids}},
                                            "boost": 0.5
                                        }
                                    }
                                ]
                            }
                        })
                    } else {
                        json!({
                            "multi_match": {
                                "query": term,
                                "fields": ["title^5", "keywords^3", "author_names^2", "venue^1", "primary_identifier.text^3"],
                                "operator": "and"
                            }
                        })
                    }
                })
                .collect();
            json!({
                "bool": {
                    "should": [
                        {"constant_score":{"filter":{"term":{"primary_identifier":norm_q}}, "boost":100000.0}},
                        {"constant_score":{"filter":{"term":{"normalized_title":norm_q}}, "boost":10000.0}},
                        {"bool": {"must": all_terms_must}}
                    ],
                    "minimum_should_match": 1
                }
            })
        };

        let sort = match query.sort.unwrap_or(SearchSort::Relevance) {
            SearchSort::Time | SearchSort::YearDesc => json!([
                {"statistical_year": {"order": "desc", "missing": "_last"}},
                {"_score": {"order": "desc"}},
                {"public_id": {"order": "asc"}}
            ]),
            SearchSort::Relevance | SearchSort::AchievementCountDesc => json!([
                {"_score": {"order": "desc"}},
                {"statistical_year": {"order": "desc", "missing": "_last"}},
                {"public_id": {"order": "asc"}}
            ]),
        };

        (json!({"bool": { "filter": filters, "must": [must] }}), sort)
    }

    fn scholars_query_and_sort(query: &SearchQuery, parsed: &ParsedQueryText) -> (Value, Value) {
        let mut filters = vec![
            scope_filter(query.data_scope),
            json!({"term": {"publication_status": "published"}}),
        ];
        let mut nested_must = Vec::new();
        if !query.types.is_empty() {
            nested_must.push(json!({"terms": {"confirmed_works.type": query.types}}));
        }
        if !query.topic_ids.is_empty() {
            nested_must.push(json!({"terms": {"confirmed_works.topic_ids": query.topic_ids}}));
        }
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
        if !nested_must.is_empty() {
            filters.push(json!({
                "nested": {
                    "path": "confirmed_works",
                    "query": {"bool": {"must": nested_must}}
                }
            }));
        }

        let must = if parsed.is_browse() {
            json!({"match_all": {}})
        } else if let Some(orcid) = crate::rank::canonicalize_orcid(&parsed.normalized) {
            json!({"term": {"orcid": {"value": orcid, "boost": 100000.0}}})
        } else {
            let q = query.q.trim();
            let original = json!({"multi_match":{"query":q,"type":"cross_fields","operator":"and",
                "fields":["name^5","aliases^3","research_directions^2","affiliation_names"]}});
            let should = if let Some(variants) = name_pinyin(q) {
                // 精确姓名、别名的分值均高于其余子句的分值总和。
                let mut clauses = vec![
                    json!({"constant_score":{"filter":{"term":{"normalized_name":q}},"boost":10000.0}}),
                    json!({"constant_score":{"filter":{"term":{"aliases_exact":parsed.normalized}},"boost":100.0}}),
                    json!({"function_score":{"query":original,"functions":[{"weight":50.0}],"boost_mode":"min"}}),
                ];
                for variant in variants {
                    for field in ["normalized_name", "aliases_exact"] {
                        clauses.push(json!({"constant_score":{"filter":{"term":{(field):variant}},"boost":0.5}}));
                    }
                }
                clauses
            } else {
                vec![
                    json!({"term":{"normalized_name":{"value":q.to_ascii_lowercase(),"boost":10000.0}}}),
                    json!({"term":{"aliases_exact":{"value":parsed.normalized,"boost":100.0}}}),
                    original,
                ]
            };
            json!({"bool":{"should":should,"minimum_should_match":1}})
        };

        let year =
            json!({"latest_year":{"order":"desc","missing":"_last","unmapped_type":"short"}});
        let count = json!({"achievement_count":{"order":"desc","missing":"_last","unmapped_type":"integer"}});
        let id = json!({"public_id":{"order":"asc"}});
        let sort = match query.sort.unwrap_or(SearchSort::Relevance) {
            SearchSort::Time | SearchSort::YearDesc => json!([year, count, id]),
            SearchSort::AchievementCountDesc => json!([count, year, id]),
            SearchSort::Relevance => json!([{"_score":{"order":"desc"}}, id]),
        };
        (json!({"bool": { "filter": filters, "must": [must] }}), sort)
    }

    fn page_request(
        pit_id: &str,
        query_body: Value,
        sort: Value,
        page_size: i32,
        cursor: Option<&SearchCursorPayload>,
    ) -> (Value, Option<(u64, SnapshotStats)>) {
        let cached = cursor.and_then(|c| c.total.zip(c.stats));
        let mut body = json!({
            "size": page_size + 1,
            "track_total_hits": cached.is_none(),
            "query": query_body,
            "sort": sort,
            "pit": {"id": pit_id}
        });
        if cached.is_none() {
            body["aggs"] = json!({
                "simulated": {"filter": {"term": {"data_scope": "simulated"}}},
                "version": {"max": {"field": "source_version"}},
                "cutoff": {"max": {"field": "updated_at"}}
            });
        }
        if let Some(c) = cursor {
            body["search_after"] = Value::Array(c.search_after.clone());
        }
        (body, cached)
    }

    async fn run_paged(
        &self,
        index: &str,
        query_body: Value,
        sort: Value,
        query: &SearchQuery,
        cursor: Option<&SearchCursorPayload>,
    ) -> Result<IndexPage, AppError> {
        let page_size = query.page_size;
        let expires_at = cursor.map_or_else(|| Utc::now() + CURSOR_TTL, |c| c.expires_at);
        let pit_id = match cursor {
            Some(c) => c.snapshot_id.clone(),
            None => self.first_page_pit(index, self.open_pit(index)).await?,
        };
        let (mut body, cached) = Self::page_request(&pit_id, query_body, sort, page_size, cursor);
        let works = index == self.works_index;
        if works {
            body["_source"] = json!({"includes": [
                "public_id", "type", "title", "statistical_year", "author_names",
                "scholar_ids", "organization_roles", "source_names", "data_scope"
            ]});
        }
        // 仅缓存首页（cursor.is_none()），确保游标翻页始终即时校验 OpenSearch PIT 过期语义；
        // 请求体完整包含 PIT、查询、排序、过滤条件和分页大小，命中后仍由上层 service 逐页向 PostgreSQL 权威库实时核对可见性。
        let cache_key = (cursor.is_none() && !self.page_cache_ttl().is_zero())
            .then(|| serde_json::to_string(&body).ok().map(|req| (index.to_owned(), req)))
            .flatten();
        let inflight_slot = if let Some(key) = &cache_key {
            if let Some(hit) = self.get_ready_page(key).await {
                return Ok(hit);
            }
            let slot_arc = self.page_slot(key.clone()).await;
            let guard = slot_arc.clone().lock_owned().await;
            if let Some(hit) = guard.as_ref() {
                return Ok(hit.clone());
            }
            Some((key.clone(), slot_arc, guard))
        } else {
            None
        };

        let response = self.search_raw(body, cursor.is_some()).await;
        let page = response.and_then(|mut raw| {
            let (total, stats) = match cached {
                Some(snapshot) => snapshot,
                None => (
                    raw.pointer("/hits/total/value")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    snapshot_stats(&raw, expires_at - CURSOR_TTL)?,
                ),
            };
            let hits = raw["hits"]["hits"]
                .as_array_mut()
                .ok_or_else(|| search_backend_unavailable("缺少检索结果列表"))?;
            let mut out = Vec::with_capacity(hits.len());
            for h in hits {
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
                let summary = if works {
                    Self::achievement_summary(&h["_source"])
                } else {
                    Self::scholar_summary(&h["_source"], query)
                };
                out.push((id, score, sort_vals, summary));
            }

            let next = page_boundary(&mut out, page_size as usize).map(|hit| hit.2.clone());

            Ok((total, stats, out, next))
        });
        // 仅回收本次独占且不再用于翻页的快照。
        if self.pit_cache_ttl.is_zero()
            && cursor.is_none()
            && !matches!(page, Ok((_, _, _, Some(_))))
        {
            self.close_pit(&pit_id).await;
        }
        let (total, stats, out, next) = match page {
            Ok(parsed) => parsed,
            Err(err) => {
                if let Some((key, slot_arc, guard)) = inflight_slot {
                    drop(guard);
                    self.evict_empty_page(&key, &slot_arc).await;
                }
                return Err(err);
            }
        };
        let page = (pit_id, total, stats, out, next, expires_at);
        if let Some((key, _slot_arc, mut guard)) = inflight_slot {
            *guard = Some(page.clone());
            drop(guard);
            self.publish_ready_page(&key, page.clone()).await;
        }
        Ok(page)
    }

    fn achievement_summary(source: &Value) -> Value {
        let mut positions = std::collections::HashMap::new();
        let mut roles: Vec<&Value> = Vec::new();
        for item in source["organization_roles"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let key = (item["role"].as_str(), item["name"].as_str());
            let pos = *positions.entry(key).or_insert(roles.len());
            if pos == roles.len() {
                roles.push(item);
            } else if roles[pos]["organization_id"].is_null() && !item["organization_id"].is_null()
            {
                roles[pos] = item;
            }
        }
        json!({
            "id": source.get("public_id"),
            "type": source.get("type"),
            "title": source.get("title"),
            "statistical_year": source.get("statistical_year"),
            "authors_display": source.get("author_names").cloned().unwrap_or_else(|| json!([])),
            "confirmed_scholar_ids": source.get("scholar_ids").cloned().unwrap_or_else(|| json!([])),
            "organization_roles": roles,
            "source_names": source.get("source_names").cloned().unwrap_or_else(|| json!([])),
            "data_scope": source.get("data_scope"),
            "missing_fields": []
        })
    }

    fn scholar_summary(source: &Value, query: &SearchQuery) -> Value {
        // 投影按统计年降序、成果 ID 升序保存。机构必须是该学者本人的署名机构。
        let works = source["confirmed_works"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|w| {
                let year = w["statistical_year"].as_i64();
                query
                    .year_from
                    .is_none_or(|y| year.is_some_and(|v| v >= i64::from(y)))
                    && query
                        .year_to
                        .is_none_or(|y| year.is_some_and(|v| v <= i64::from(y)))
                    && (query.types.is_empty()
                        || query.types.iter().any(|ty| w["type"] == json!(ty)))
                    && (query.topic_ids.is_empty()
                        || query.topic_ids.iter().any(|id| {
                            w["topic_ids"]
                                .as_array()
                                .is_some_and(|topics| topics.contains(&json!(id)))
                        }))
                    && (query.organization_ids.is_empty()
                        || query.organization_ids.iter().any(|id| {
                            let org = &w["affiliation_org_id"];
                            org == &json!(id)
                                || org.as_array().is_some_and(|ids| ids.contains(&json!(id)))
                        }))
            });
        let reps: Vec<_> = works
            .take(2)
            .map(|w| {
                json!({
                    "id": w["achievement_id"], "type": w["type"],
                    "title": w["title"], "statistical_year": w["statistical_year"]
                })
            })
            .collect();
        json!({
            "id": source["public_id"],
            "name": source["name"],
            "aliases": source.get("aliases").cloned().unwrap_or_else(|| json!([])),
            "source_affiliation_and_years": source.get("source_affiliation_and_years").cloned().unwrap_or_else(|| json!([])),
            "representative_achievements": reps,
            "claim_state": source["claim_state"],
            "portal_url": format!("/scholars/{}", source["public_id"].as_str().unwrap_or("")),
            "missing_fields": []
        })
    }
}

fn page_boundary<T>(items: &mut Vec<T>, size: usize) -> Option<&T> {
    if items.len() <= size {
        return None;
    }
    items.truncate(size);
    items.last()
}

fn scope_filter(scope: DataScope) -> Value {
    match scope {
        DataScope::Mixed => json!({"terms": {"data_scope": ["real", "simulated"]}}),
        _ => json!({"term": {"data_scope": crate::response::data_scope_wire(scope)}}),
    }
}

fn snapshot_stats(raw: &Value, opened_at: DateTime<Utc>) -> Result<SnapshotStats, AppError> {
    let aggs = &raw["aggregations"];
    let simulated_count = aggs["simulated"]["doc_count"]
        .as_u64()
        .ok_or_else(|| search_backend_unavailable("检索结果缺少模拟数据计数"))?;
    Ok(SnapshotStats {
        simulated_count,
        data_version: aggs["version"]["value"].as_f64().unwrap_or_default() as i64,
        cutoff_at: aggs["cutoff"]["value"]
            .as_f64()
            .and_then(|ms| DateTime::from_timestamp_millis(ms as i64))
            .unwrap_or(opened_at),
    })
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
        let expansion = self.resolve_works_scholar_expansion(query, parsed).await;
        let (query_body, sort) =
            Self::works_query_and_sort_with_expansion(query, parsed, &expansion);
        let (snapshot_id, total, stats, hits, next, expires_at) = self
            .run_paged(&self.works_index, query_body, sort, query, cursor)
            .await?;
        Ok(AchievementSearchHits {
            total,
            stats,
            snapshot_id,
            hits: hits
                .into_iter()
                .map(|(id, bm25, sa, summary)| IndexedAchievementHit {
                    public_id: id,
                    bm25,
                    search_after: sa,
                    summary,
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
        let (snapshot_id, total, stats, hits, next, expires_at) = self
            .run_paged(&self.scholars_index, query_body, sort, query, cursor)
            .await?;
        Ok(ScholarSearchHits {
            total,
            stats,
            snapshot_id,
            hits: hits
                .into_iter()
                .map(|(id, bm25, sa, summary)| IndexedScholarHit {
                    public_id: id,
                    bm25,
                    search_after: sa,
                    summary,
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
        let (mut query_body, mut sort) = Self::works_query_and_sort(query, parsed);
        if !query.portal_order.is_empty() {
            // 在分页前按门户位置排序，未指定的成果按年份排列。
            let positions: serde_json::Map<_, _> = query
                .portal_order
                .iter()
                .enumerate()
                .map(|(i, id)| (id.to_string(), json!(i)))
                .collect();
            sort = json!([
                {"_script":{"type":"number", "order":"asc", "script":{
                    "lang":"painless", "params":{"positions":positions},
                    "source":"return params.positions.getOrDefault(doc['public_id'].value, params.positions.size());"
                }}},
                {"statistical_year":{"order":"desc","missing":"_last"}},
                {"public_id":{"order":"asc"}}
            ]);
        }
        if let Some(filter) = query_body
            .pointer_mut("/bool/filter")
            .and_then(|v| v.as_array_mut())
        {
            filter.push(json!({"term": {"scholar_ids": scholar_id.0.to_string()}}));
        }
        let (snapshot_id, total, stats, hits, next, expires_at) = self
            .run_paged(&self.works_index, query_body, sort, query, cursor)
            .await?;
        Ok(AchievementSearchHits {
            total,
            stats,
            snapshot_id,
            hits: hits
                .into_iter()
                .map(|(id, bm25, sa, summary)| IndexedAchievementHit {
                    public_id: id,
                    bm25,
                    search_after: sa,
                    summary,
                })
                .collect(),
            next_search_after: next,
            expires_at,
        })
    }
}

impl OpenSearchIndex {
    pub async fn index_work_doc(&self, doc: &Value) -> Result<(), AppError> {
        self.index_doc(&self.works_index, doc).await
    }

    pub async fn index_scholar_doc(&self, doc: &Value) -> Result<(), AppError> {
        self.index_doc(&self.scholars_index, doc).await
    }

    async fn index_doc(&self, index: &str, doc: &Value) -> Result<(), AppError> {
        let id = doc["public_id"]
            .as_str()
            .ok_or_else(|| search_backend_unavailable("索引文档缺少 public_id"))?;
        let url = format!("{}/{index}/_doc/{id}", self.base_url);
        let put = || self.client.put(&url).json(doc).send();
        let unavailable = |e: reqwest::Error| search_backend_unavailable(e.to_string());
        let resp = put().await.map_err(unavailable)?;
        if resp.status().is_success() {
            self.invalidate_pit_cache(index).await;
            return Ok(());
        }
        let status = resp.status();
        let error = resp.text().await.unwrap_or_default();
        // v2 索引使用严格映射。仅在缺字段时追加公开字段并重试本次写入。
        if status != reqwest::StatusCode::BAD_REQUEST
            || !error.contains("strict_dynamic_mapping_exception")
        {
            return Err(search_backend_unavailable(format!(
                "索引写入失败 {status} {error}"
            )));
        }
        self.extend_mapping(index).await?;
        put()
            .await
            .map_err(unavailable)?
            .error_for_status()
            .map_err(unavailable)?;
        self.invalidate_pit_cache(index).await;
        Ok(())
    }

    async fn extend_mapping(&self, index: &str) -> Result<(), AppError> {
        let unavailable = |e: reqwest::Error| search_backend_unavailable(e.to_string());
        let properties = if index == self.works_index {
            json!({
                "primary_identifier": {"type":"keyword", "normalizer":"share_lower",
                    "fields":{"text":{"type":"text", "analyzer":"share_cjk"}}},
                "source_names": {"type": "keyword", "index": false, "doc_values": false},
                "organization_roles": {"type": "nested", "properties": {
                    "name": {"type": "keyword", "index": false, "doc_values": false}
                }}
            })
        } else {
            json!({
                "research_directions": {"type":"text", "analyzer":"share_cjk"},
                "affiliation_names": {"type":"text", "analyzer":"share_cjk"},
                "latest_year": {"type":"short"},
                "achievement_count": {"type":"integer"},
                "source_affiliation_and_years": {"type": "keyword", "index": false, "doc_values": false},
                "confirmed_works": {"type": "nested", "properties": {
                    "title": {"type": "keyword", "index": false, "doc_values": false}
                }}
            })
        };
        self.client
            .put(format!("{}/{index}/_mapping", self.base_url))
            .json(&json!({"properties": properties}))
            .send()
            .await
            .map_err(unavailable)?
            .error_for_status()
            .map_err(unavailable)?;
        Ok(())
    }

    /// 同一批中逐项确认，单份文档失败只重试依赖它的投递。
    pub(crate) async fn bulk(
        &self,
        scholars: bool,
        docs: &[(Uuid, Option<Value>)],
    ) -> Result<Vec<Uuid>, AppError> {
        let index = if scholars {
            &self.scholars_index
        } else {
            &self.works_index
        };
        let body = bulk_body(index, docs);
        let (missing_fields, failed) = self.send_bulk(index, docs, body).await?;
        if !missing_fields {
            return Ok(failed);
        }
        self.extend_mapping(index).await?;
        let retry_body = bulk_body(index, docs);
        let (_, failed) = self.send_bulk(index, docs, retry_body).await?;
        Ok(failed)
    }

    async fn send_bulk(
        &self,
        index: &str,
        docs: &[(Uuid, Option<Value>)],
        body: String,
    ) -> Result<(bool, Vec<Uuid>), AppError> {
        let unavailable = |e: reqwest::Error| search_backend_unavailable(e.to_string());
        let response = self
            .client
            .post(format!("{}/_bulk", self.base_url))
            .header("Content-Type", "application/x-ndjson")
            .body(body)
            .send()
            .await
            .map_err(unavailable)?
            .error_for_status()
            .map_err(unavailable)?
            .json::<Value>()
            .await
            .map_err(unavailable)?;
        self.invalidate_pit_cache(index).await;
        bulk_result(docs, &response)
    }

    pub async fn delete_work_doc(&self, public_id: Uuid) -> Result<(), AppError> {
        let url = format!("{}/{}/_doc/{}", self.base_url, self.works_index, public_id);
        let resp = self
            .client
            .delete(&url)
            .send()
            .await
            .map_err(|e| search_backend_unavailable(e.to_string()))?;
        if resp.status().is_success() || resp.status().as_u16() == 404 {
            self.invalidate_pit_cache(&self.works_index).await;
            return Ok(());
        }
        let t = resp.text().await.unwrap_or_default();
        Err(search_backend_unavailable(format!(
            "delete work failed: {t}"
        )))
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
        if resp.status().is_success() || resp.status().as_u16() == 404 {
            self.invalidate_pit_cache(&self.scholars_index).await;
            return Ok(());
        }
        let t = resp.text().await.unwrap_or_default();
        Err(search_backend_unavailable(format!(
            "delete scholar failed: {t}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::SearchIndex;
    use crate::query::SearchQuery;
    use crate::text::parse_query_text;
    use chrono::Duration;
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
                    {"achievement_id": id.to_string(), "title":"论文标题","type": "paper", "statistical_year": 2024},
                    {"achievement_id": Uuid::new_v4().to_string(), "type": "patent", "statistical_year": 2020},
                    {"achievement_id": Uuid::new_v4().to_string(), "type": "award", "statistical_year": 2019}
                ],
                "updated_at": "2024-01-01T00:00:00Z"
            }
        })
    }

    #[test]
    fn pit_request_targets_opensearch_218() {
        let index = OpenSearchIndex::new("http://localhost:9200", "share_works", "share_scholars");
        let request = index.pit_request(&index.works_index).build().unwrap();
        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(request.url().path(), "/share_works/_search/point_in_time");
        assert_eq!(request.url().query(), Some("keep_alive=5m"));
    }

    #[test]
    fn mixed_counts_and_version_cover_the_snapshot() {
        use crate::response::{SearchPageParts, search_page_response};
        let mut query = sample_query("scholar", "");
        query.data_scope = DataScope::Mixed;
        let now = Utc::now();
        let raw = json!({"aggregations": {"simulated":{"doc_count":3},
            "version":{"value":12.0}, "cutoff":{"value":1704067200000.0}}});
        let stats = snapshot_stats(&raw, now).unwrap();
        let response = search_page_response(SearchPageParts {
            results: vec![],
            total: 9,
            stats,
            page_size: 2,
            snapshot_id: "test",
            expires_at: now + CURSOR_TTL,
            next_cursor: None,
            query: &query,
            visibility_adjusted: false,
            removed_in_page: 0,
            generated_at: now,
        });
        assert_eq!(response["data_scope"], "mixed");
        assert_eq!(response["real_count"], 6);
        assert_eq!(response["simulated_count"], 3);
        assert_eq!(response["data_version"], 12);
        assert_eq!(response["cutoff_at"], "2024-01-01T00:00:00+00:00");
    }

    #[test]
    fn bulk_checks_each_item_and_keeps_delete_idempotent() {
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        let docs = [
            (ids[0], Some(json!({"name":"甲"}))),
            (ids[1], None),
            (ids[2], None),
        ];
        let body = bulk_body("scholars", &docs);
        assert!(body.ends_with('\n'));
        let lines: Vec<Value> = body
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0]["index"]["_id"], json!(ids[0]));
        assert_eq!(lines[1]["name"], "甲");
        assert_eq!(lines[2]["delete"]["_id"], json!(ids[1]));
        let response = json!({"items":[
            {"index":{"status":400,"error":{"type":"strict_dynamic_mapping_exception"}}},
            {"delete":{"status":404,"result":"not_found"}},
            {"delete":{"status":429}}]});
        assert_eq!(
            bulk_result(&docs, &response).unwrap(),
            (true, vec![ids[0], ids[2]])
        );
        assert!(bulk_result(&docs, &json!({"items":[]})).is_err());
    }

    #[test]
    fn only_extra_hit_advances_cursor() {
        let mut hits = vec![1, 2, 3];
        assert_eq!(page_boundary(&mut hits, 2), Some(&2));
        assert_eq!(hits, [1, 2]);
        assert_eq!(page_boundary(&mut hits, 2), None);
    }

    #[test]
    fn chinese_names_recall_both_pinyin_orders() {
        for (name, first, last) in [
            ("谭火彬", "huobin tan", "tan huobin"),
            ("欧阳明高", "minggao ouyang", "ouyang minggao"),
            ("贾经冬", "jingdong jia", "jia jingdong"),
        ] {
            let q = sample_query("scholar", name);
            let (body, _) = OpenSearchIndex::scholars_query_and_sort(&q, &parse_query_text(name));
            let clauses = body["bool"]["must"][0]["bool"]["should"]
                .as_array()
                .unwrap();
            let score = |c: &Value| c["constant_score"]["boost"].as_f64().unwrap();
            assert!(score(&clauses[0]) > score(&clauses[1]));
            assert!(
                score(&clauses[1])
                    > clauses[2]["function_score"]["functions"][0]["weight"]
                        .as_f64()
                        .unwrap()
                        + clauses[3..].iter().map(score).sum::<f64>()
            );
            for variant in [first, last] {
                for value in [variant.to_owned(), variant.replace(' ', "")] {
                    assert!(
                        clauses
                            .iter()
                            .any(|c| c["constant_score"]["filter"]["term"]["normalized_name"]
                                == value)
                    );
                }
            }
        }
        let q = sample_query("scholar", "Huobin Tan");
        let (body, _) = OpenSearchIndex::scholars_query_and_sort(&q, &parse_query_text(&q.q));
        assert_eq!(
            body["bool"]["must"][0]["bool"]["should"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn name_pinyin_handles_polyphones_umlauts_hyphens_and_non_chinese() {
        let lv = name_pinyin("吕金虎").expect("吕金虎");
        assert!(lv.len() <= 24);
        for expected in ["jinhu lv", "jinhu lyu", "jinhu lu", "jin-hu lu", "lu jinhu"] {
            assert!(
                lv.iter().any(|v| v == expected),
                "missing {expected} in {lv:?}"
            );
        }

        let lv_jun = name_pinyin("吕军").expect("吕军");
        for expected in ["jun lv", "jun lyu", "jun lu", "lu jun"] {
            assert!(lv_jun.iter().any(|v| v == expected), "missing {expected}");
        }

        let lvqiu = name_pinyin("闾丘露薇").expect("闾丘露薇");
        for expected in ["luwei lvqiu", "luwei lyuqiu", "luwei luqiu", "lu-wei luqiu"] {
            assert!(lvqiu.iter().any(|v| v == expected), "missing {expected}");
        }

        let given_umlaut = name_pinyin("王玉女").expect("王玉女");
        for expected in ["yunv wang", "yunu wang", "yu-nu wang", "wang yunu"] {
            assert!(
                given_umlaut.iter().any(|v| v == expected),
                "missing {expected}"
            );
        }

        let given_lv = name_pinyin("陈绿军").expect("陈绿军");
        for expected in ["lvjun chen", "lujun chen", "lyujun chen", "lu-jun chen"] {
            assert!(given_lv.iter().any(|v| v == expected), "missing {expected}");
        }

        let huang = name_pinyin("黄晓军").expect("黄晓军");
        for expected in [
            "xiaojun huang",
            "xiao-jun huang",
            "xiao jun huang",
            "huang xiaojun",
            "huang xiao-jun",
        ] {
            assert!(
                huang.iter().any(|v| v == expected),
                "missing {expected} in {huang:?}"
            );
        }

        let zeng = name_pinyin("曾国藩").expect("曾国藩");
        assert!(zeng.iter().any(|v| v == "guofan zeng"));
        assert!(zeng.iter().any(|v| v == "guo-fan zeng"));
        assert!(zeng.iter().all(|v| !v.contains("ceng")));

        for (han, expected) in [
            ("沈括", "kuo shen"),
            ("任正非", "zhengfei ren"),
            ("单田芳", "tianfang shan"),
            ("欧阳修", "xiu ouyang"),
            ("查良镛", "liangyong zha"),
            ("盖叫天", "jiaotian ge"),
            ("朴槿惠", "jinhui piao"),
            ("柏杨", "yang bai"),
            ("乐毅", "yi yue"),
            ("缪荃孙", "quansun miao"),
            ("翟志刚", "zhigang zhai"),
            ("覃怀", "huai qin"),
            ("石涛", "tao shi"),
            ("盛宣怀", "xuanhuai sheng"),
            ("种师道", "shidao chong"),
            ("冼星海", "xinghai xian"),
            ("燕青", "qing yan"),
            ("折太君", "taijun she"),
            ("繁钦", "qin po"),
            ("纪昀", "yun ji"),
            ("解缙", "jin xie"),
            ("区适子", "shizi ou"),
            ("仇英", "ying qiu"),
            ("澹台灭明", "mieming tantai"),
        ] {
            let py = name_pinyin(han).unwrap_or_else(|| panic!("{han} should produce pinyin"));
            assert!(
                py.iter().any(|v| v == expected),
                "{han} expected {expected}, got {py:?}"
            );
        }

        for non_cn in [
            "",
            "吕",
            "欧阳明高名",
            "Ada Lovelace",
            "吕A",
            "黄 晓军",
            "123",
        ] {
            assert_eq!(name_pinyin(non_cn), None, "{non_cn} should return None");
        }
    }

    #[test]
    fn identifier_and_scholar_fields_are_searchable() {
        let q = sample_query("achievement", "CN-123");
        let (body, _) = OpenSearchIndex::works_query_and_sort(&q, &parse_query_text(&q.q));
        let text = body.to_string();
        assert!(text.contains("primary_identifier.text"));
        assert!(text.contains("cn-123"));

        for (sort, field) in [
            ("year_desc", "latest_year"),
            ("achievement_count_desc", "achievement_count"),
        ] {
            let q: SearchQuery =
                serde_json::from_value(json!({"mode":"scholar","q":"计算机","sort":sort})).unwrap();
            let (body, order) =
                OpenSearchIndex::scholars_query_and_sort(&q, &parse_query_text(&q.q));
            for key in ["research_directions", "affiliation_names", "aliases"] {
                assert!(body.to_string().contains(key));
            }
            assert_eq!(order[0][field]["order"], "desc");
        }
    }

    #[test]
    fn works_query_covers_filters_doi_browse_and_sorts() {
        let rich = rich_achievement_query();
        let parsed = parse_query_text(&rich.q);
        let (body, sort) = OpenSearchIndex::works_query_and_sort(&rich, &parsed);
        assert!(
            body.pointer("/bool/filter")
                .unwrap()
                .as_array()
                .unwrap()
                .len()
                >= 5
        );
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

        assert_eq!(scope_filter(DataScope::Real)["term"]["data_scope"], "real");
        assert_eq!(
            scope_filter(DataScope::Simulated)["term"]["data_scope"],
            "simulated"
        );
        let mut mixed = sample_query("achievement", "");
        mixed.data_scope = share_domain::DataScope::Mixed;
        mixed.organization_role = Some(crate::query::OrganizationRole::CompletingOrganization);
        mixed.organization_ids = rich.organization_ids;
        mixed.types = vec![share_domain::AchievementType::Award];
        let (body, _) = OpenSearchIndex::works_query_and_sort(&mixed, &browse_parsed);
        assert_eq!(
            body["bool"]["filter"][0]["terms"]["data_scope"],
            json!(["real", "simulated"])
        );
        let filters = body["bool"]["filter"].as_array().unwrap();
        let nested = &filters.last().unwrap()["nested"];
        assert_eq!(nested["path"], "organization_roles");
        let joint = &nested["query"]["bool"]["filter"];
        assert_eq!(
            joint[0]["term"]["organization_roles.role"],
            "completing_organization"
        );
        assert_eq!(
            joint[1]["terms"]["organization_roles.organization_id"],
            json!(mixed.organization_ids)
        );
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
        assert_eq!(
            body["bool"]["filter"][0]["terms"]["data_scope"],
            json!(["real", "simulated"])
        );

        let orcid_q = sample_query("scholar", "0000-0002-1825-009X");
        let orcid_parsed = parse_query_text(&orcid_q.q);
        assert_eq!(orcid_parsed.terms, ["0000-0002-1825-009x"]);
        let (orcid_body, _) = OpenSearchIndex::scholars_query_and_sort(&orcid_q, &orcid_parsed);
        assert_eq!(
            orcid_body["bool"]["must"][0]["term"]["orcid"]["value"],
            "0000-0002-1825-009x"
        );

        let browse = sample_query("scholar", "");
        let browse_parsed = parse_query_text(&browse.q);
        let (browse_body, _) = OpenSearchIndex::scholars_query_and_sort(&browse, &browse_parsed);
        assert!(browse_body.to_string().contains("match_all"));
    }

    #[test]
    fn organization_names_are_unique_per_role() {
        let source = json!({"organization_roles":[
            {"role":"host","name":"北京航空航天大学"},
            {"role":"host","name":"北京航空航天大学","organization_id":Uuid::new_v4()},
            {"role":"implementer","name":"北京航空航天大学"}
        ]});
        let summary = OpenSearchIndex::achievement_summary(&source);
        assert_eq!(
            summary["organization_roles"],
            json!([
                source["organization_roles"][1],
                source["organization_roles"][2]
            ])
        );
    }

    #[test]
    fn summaries_truncate_representatives_and_map_fields() {
        let id = Uuid::new_v4();
        let source = hit(id, 1.0, vec![json!(1.0), json!(id.to_string())])["_source"].clone();
        let ach = OpenSearchIndex::achievement_summary(&source);
        assert_eq!(ach["title"], "Graph Mining");
        let sch = OpenSearchIndex::scholar_summary(&source, &sample_query("scholar", ""));
        assert_eq!(
            sch["representative_achievements"].as_array().unwrap().len(),
            2
        );
        assert_eq!(sch["representative_achievements"][0]["title"], "论文标题");
        assert!(
            sch["portal_url"]
                .as_str()
                .unwrap()
                .contains(&id.to_string())
        );
    }

    #[test]
    fn representatives_use_matching_works_beyond_the_first_twenty() {
        let org = Uuid::new_v4();
        let topic = Uuid::new_v4();
        let mut works =
            vec![json!({"type":"paper","statistical_year":2025,"affiliation_org_id":org}); 20];
        works.push(
            json!({"achievement_id":Uuid::new_v4(),"title":"符合筛选条件","statistical_year":2023,
                          "type":"paper","affiliation_org_id":org,"topic_ids":[topic]}),
        );
        let query = serde_json::from_value(json!({"mode":"scholar","topic_ids":[topic],
            "organization_ids":[org],"year_to":2024,"types":["paper"]}))
        .unwrap();
        let summary = OpenSearchIndex::scholar_summary(
            &json!({"confirmed_works":works,"aliases":["郭雷"]}),
            &query,
        );
        assert_eq!(summary["aliases"], json!(["郭雷"]));
        assert_eq!(
            summary["representative_achievements"][0]["title"],
            "符合筛选条件"
        );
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
            .and(path_regex(
                r"^/share_(works|scholars)/_search/point_in_time$",
            ))
            .and(wiremock::matchers::query_param("keep_alive", "5m"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"pit_id": "pit-abc"})))
            .mount(server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"^/_search$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "aggregations": {"simulated": {"doc_count": 0}, "version": {"value": 12.0}, "cutoff": {"value": 1704067200000.0}},
                "hits": {"total": {"value": total}, "hits": hits}
            })))
            .mount(server)
            .await;
    }

    #[test]
    fn paging_skips_aggregations_only_with_complete_snapshot() {
        let request = |cursor: Option<&SearchCursorPayload>| {
            OpenSearchIndex::page_request("pit", json!({}), json!([]), 2, cursor)
        };
        let now = Utc::now();
        let stats = SnapshotStats {
            simulated_count: 2,
            data_version: 12,
            cutoff_at: now,
        };
        let mut cursor =
            SearchCursorPayload::new_first_page(SearchMode::Achievement, "pit", "q", now);
        cursor.search_after = vec![json!(7)];
        for (total, snapshot) in [(None, None), (Some(5), None), (None, Some(stats))] {
            cursor.total = total;
            cursor.stats = snapshot;
            let (body, cached) = request(Some(&cursor));
            assert!(cached.is_none());
            assert_eq!(body["track_total_hits"], true);
            assert!(body["aggs"].is_object());
        }
        cursor.total = Some(5);
        cursor.stats = Some(stats);
        let (body, cached) = request(Some(&cursor));
        assert_eq!(cached, Some((5, stats)));
        assert_eq!(body["track_total_hits"], false);
        assert!(body.get("aggs").is_none());
        assert_eq!(body["search_after"], json!([7]));
        let (first, _) = request(None);
        assert_eq!(first["track_total_hits"], true);
        assert!(first["aggs"].is_object());
        assert!(first.get("search_after").is_none());
    }

    #[tokio::test]
    async fn concurrent_first_pages_rotate_once_per_index() {
        use std::sync::Arc;

        let mut index = OpenSearchIndex::new("http://localhost", "works", "scholars");
        index.pit_cache_ttl = std::time::Duration::from_secs(10);
        let index = Arc::new(index);
        index.pit_cache.write().await.insert(
            "works".into(),
            CachedPit {
                pit_id: "old".into(),
                created_at: Instant::now() - index.pit_cache_ttl,
            },
        );
        let mut tasks = tokio::task::JoinSet::new();
        for n in 0..200 {
            let index = index.clone();
            tasks.spawn(async move {
                index
                    .first_page_pit("works", async {
                        tokio::task::yield_now().await;
                        Ok(n.to_string())
                    })
                    .await
                    .unwrap()
            });
        }
        let id = tasks.join_next().await.unwrap().unwrap();
        assert_ne!(id, "old");
        while let Some(result) = tasks.join_next().await {
            assert_eq!(result.unwrap(), id);
        }
        let other = index
            .first_page_pit("scholars", async { Ok("other".into()) })
            .await
            .unwrap();
        assert_eq!(other, "other");
        index.invalidate_pit_cache("works").await;
        let cache = index.pit_cache.read().await;
        assert!(!cache.contains_key("works"));
        assert!(cache.contains_key("scholars"));
    }

    #[tokio::test]
    async fn scholar_pit_can_open_while_works_pit_is_pending() {
        let index = OpenSearchIndex::new("http://localhost", "works", "scholars");
        let works = index.first_page_pit("works", std::future::pending());
        tokio::select! {
            biased;
            _ = works => unreachable!(),
            result = index.first_page_pit("scholars", async { Ok("other".into()) }) => {
                assert_eq!(result.unwrap(), "other");
            }
            _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => panic!("学者索引被成果索引阻塞"),
        }
    }

    #[tokio::test]
    async fn empty_browse_reuses_only_the_same_pit_and_page_size() {
        let server = MockServer::start().await;
        mount_pit_and_search(&server, vec![hit(Uuid::new_v4(), 1.0, vec![json!(1)])], 1).await;
        let mut index = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        index.pit_cache_ttl = std::time::Duration::from_secs(30);
        let mut query = sample_query("achievement", "");
        let parsed = parse_query_text("");
        for size in [2, 2, 3] {
            query.page_size = size;
            index
                .search_achievements(&query, &parsed, None)
                .await
                .unwrap();
        }
        index.invalidate_pit_cache("share_works").await;
        index
            .first_page_pit("share_works", async { Ok("next".into()) })
            .await
            .unwrap();
        let rotated = index
            .search_achievements(&query, &parsed, None)
            .await
            .unwrap();
        assert_eq!(rotated.snapshot_id, "next");
        for entry in index.page_cache.write().await.values_mut() {
            entry.created_at -= BROWSE_TTL;
        }
        index
            .search_achievements(&query, &parsed, None)
            .await
            .unwrap();
        let requests = server.received_requests().await.unwrap();
        let searches: Vec<_> = requests
            .iter()
            .filter(|r| r.url.path() == "/_search")
            .collect();
        assert_eq!(searches.len(), 4);
        let body = searches[0].body_json::<Value>().unwrap();
        let fields = body["_source"]["includes"].as_array().unwrap();
        assert!(fields.contains(&json!("organization_roles")));
        assert!(!fields.contains(&json!("keywords")));
    }

    #[tokio::test]
    async fn keyword_search_reuses_same_pit_with_singleflight_and_isolates_distinct_queries() {
        let server = MockServer::start().await;
        mount_pit_and_search(&server, vec![hit(Uuid::new_v4(), 5.0, vec![json!(5.0)])], 1).await;
        let mut index = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        index.pit_cache_ttl = std::time::Duration::from_secs(15);
        let index = Arc::new(index);

        let q1 = sample_query("achievement", "deep learning");
        let p1 = parse_query_text("deep learning");
        // 16 并发相同关键词命中 singleflight，应仅向 OpenSearch 发送 1 次 _search 请求。
        let mut tasks = Vec::new();
        for _ in 0..16 {
            let idx = index.clone();
            let q = q1.clone();
            let p = p1.clone();
            tasks.push(tokio::spawn(async move {
                idx.search_achievements(&q, &p, None).await.unwrap()
            }));
        }
        for t in tasks {
            assert_eq!(t.await.unwrap().total, 1);
        }

        // 不同关键词不得串页，必须发新的 _search 请求。
        let q2 = sample_query("achievement", "quantum");
        let p2 = parse_query_text("quantum");
        index.search_achievements(&q2, &p2, None).await.unwrap();

        // 失效 PIT 缓存后应同时清空页面缓存，同关键词重新查 OpenSearch。
        index.invalidate_pit_cache("share_works").await;
        index.search_achievements(&q1, &p1, None).await.unwrap();

        let requests = server.received_requests().await.unwrap();
        let searches: Vec<_> = requests
            .iter()
            .filter(|r| r.url.path() == "/_search")
            .collect();
        assert_eq!(searches.len(), 3);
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
                hit(Uuid::new_v4(), 7.0, vec![json!(7.0)]),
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
        assert_eq!(page.next_search_after, Some(vec![json!(8.0), json!(id2)]));
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 2);
        let first = requests[1].body_json::<Value>().unwrap();
        assert_eq!(first["size"], 3);
        assert_eq!(first["track_total_hits"], true);
        assert!(first["aggs"].is_object());

        // 后续页只返回命中列表，统计量来自同一个快照的游标。
        server.reset().await;
        Mock::given(method("POST"))
            .and(path_regex(r"^/_search$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"hits":{"hits":[]}})))
            .mount(&server)
            .await;
        let cursor = SearchCursorPayload {
            mode: SearchMode::Achievement,
            snapshot_id: page.snapshot_id,
            query_fingerprint: q.fingerprint(),
            expires_at: page.expires_at,
            search_after: page.next_search_after.unwrap(),
            total: Some(page.total),
            stats: Some(page.stats),
        };
        let page2 = idx
            .search_achievements(&q, &parsed, Some(&cursor))
            .await
            .expect("cursor page");
        assert_eq!(page2.snapshot_id, "pit-abc");
        assert_eq!(page2.expires_at, cursor.expires_at);
        assert_eq!(page2.total, page.total);
        assert_eq!(page2.stats, page.stats);
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        let second = requests[0].body_json::<Value>().unwrap();
        assert_eq!(second["track_total_hits"], false);
        assert!(second.get("aggs").is_none());
        assert_eq!(second["search_after"], json!(cursor.search_after));

        server.reset().await;
        Mock::given(method("POST"))
            .and(path_regex(r"^/_search$"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        assert!(matches!(
            idx.search_achievements(&q, &parsed, Some(&cursor)).await,
            Err(AppError::Conflict {
                code: "SEARCH_CURSOR_EXPIRED",
                ..
            })
        ));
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
        let mut idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        idx.pit_cache_ttl = std::time::Duration::ZERO;
        Mock::given(method("DELETE"))
            .and(path_regex(r"^/_search/point_in_time$"))
            .and(wiremock::matchers::body_json(json!({"id":"pit-abc"})))
            .respond_with(ResponseTemplate::new(503))
            .expect(2)
            .mount(&server)
            .await;
        let mut q = sample_query("scholar", "Ada");
        q.page_size = 1;
        let parsed = parse_query_text(&q.q);
        let page = idx.search_scholars(&q, &parsed, None).await.unwrap();
        assert_eq!(page.hits.len(), 1);
        assert!(page.next_search_after.is_none());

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
            .and(path_regex(
                r"^/share_(works|scholars)/_search/point_in_time$",
            ))
            .and(wiremock::matchers::query_param("keep_alive", "5m"))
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
            total: None,
            stats: None,
        };
        assert!(
            idx.search_achievements(&q, &parsed, Some(&bad_cursor))
                .await
                .is_err()
        );
        assert!(
            idx.search_scholars(
                &sample_query("scholar", "x"),
                &parsed,
                Some(&SearchCursorPayload {
                    mode: SearchMode::Achievement,
                    snapshot_id: "x".into(),
                    query_fingerprint: "y".into(),
                    expires_at: Utc::now() + Duration::minutes(5),
                    search_after: vec![],
                    total: None,
                    stats: None,
                })
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn pit_missing_id_and_search_raw_failure_and_bad_hit() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(
                r"^/share_(works|scholars)/_search/point_in_time$",
            ))
            .and(wiremock::matchers::query_param("keep_alive", "5m"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server)
            .await;
        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        let q = sample_query("achievement", "x");
        let parsed = parse_query_text(&q.q);
        assert!(idx.search_achievements(&q, &parsed, None).await.is_err());

        let server2 = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(
                r"^/share_(works|scholars)/_search/point_in_time$",
            ))
            .and(wiremock::matchers::query_param("keep_alive", "5m"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"pit_id": "p"})))
            .mount(&server2)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"^/_search$"))
            .respond_with(ResponseTemplate::new(400).set_body_string("bad query"))
            .mount(&server2)
            .await;
        Mock::given(method("DELETE"))
            .and(path_regex(r"^/_search/point_in_time$"))
            .and(wiremock::matchers::body_json(json!({"id":"p"})))
            .respond_with(ResponseTemplate::new(200))
            .expect(1)
            .mount(&server2)
            .await;
        let mut idx2 = OpenSearchIndex::new(server2.uri(), "share_works", "share_scholars");
        idx2.pit_cache_ttl = std::time::Duration::ZERO;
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
    async fn strict_mapping_adds_missing_fields_then_retries() {
        use wiremock::matchers::{body_partial_json, path};
        let server = MockServer::start().await;
        let index = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        for (name, expected) in [
            ("share_works", json!({"source_names":{"type":"keyword"}})),
            (
                "share_scholars",
                json!({"confirmed_works":{"type":"nested","properties":{
                "title":{"type":"keyword","index":false,"doc_values":false}}}}),
            ),
        ] {
            let id = Uuid::new_v4();
            let endpoint = format!("/{name}/_doc/{id}");
            Mock::given(method("PUT"))
                .and(path(endpoint.clone()))
                .respond_with(
                    ResponseTemplate::new(400).set_body_json(
                        json!({"error":{"type":"strict_dynamic_mapping_exception"}}),
                    ),
                )
                .up_to_n_times(1)
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(method("PUT"))
                .and(path(format!("/{name}/_mapping")))
                .and(body_partial_json(json!({"properties":expected})))
                .respond_with(ResponseTemplate::new(200))
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(method("PUT"))
                .and(path(endpoint))
                .respond_with(ResponseTemplate::new(201))
                .expect(1)
                .mount(&server)
                .await;
            index
                .index_doc(name, &json!({"public_id": id}))
                .await
                .unwrap();
        }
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
        let mut idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        idx.pit_cache_ttl = std::time::Duration::from_secs(10);
        mount_pit_and_search(&server, vec![], 0).await;
        let q = sample_query("achievement", "graph");
        let parsed = parse_query_text(&q.q);
        idx.search_achievements(&q, &parsed, None).await.unwrap();
        assert!(idx.pit_cache.read().await.contains_key("share_works"));
        assert_eq!(server.received_requests().await.unwrap().len(), 2);
        idx.index_work_doc(&json!({"public_id": id.to_string(), "title": "t"}))
            .await
            .unwrap();
        assert!(!idx.pit_cache.read().await.contains_key("share_works"));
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

    #[test]
    fn works_query_chinese_name_expansion_balances_exact_and_fallback() {
        let scholar_id = Uuid::from_bytes([0x11; 16]).to_string();
        let q = sample_query("achievement", "李景虹");
        let parsed = parse_query_text(&q.q);
        let exact = WorksScholarExpansion {
            exact_by_term: HashMap::from([("李景虹".to_owned(), vec![scholar_id.clone()])]),
            fallback_pinyin_scholar_ids: vec![],
        };
        let (body, _) = OpenSearchIndex::works_query_and_sort_with_expansion(&q, &parsed, &exact);
        let should = body["bool"]["must"][0]["bool"]["should"]
            .as_array()
            .unwrap();
        assert_eq!(should[0]["constant_score"]["boost"], 100000.0);
        assert_eq!(should[1]["constant_score"]["boost"], 10000.0);
        let term_clause = &should[2]["bool"]["must"][0]["dis_max"]["queries"];
        assert_eq!(
            term_clause[0]["multi_match"]["fields"],
            json!([
                "title^5",
                "keywords^3",
                "venue^1",
                "primary_identifier.text^3"
            ])
        );
        assert_eq!(term_clause[1]["constant_score"]["boost"], 20.0);
        let author_should = term_clause[1]["constant_score"]["filter"]["bool"]["should"]
            .as_array()
            .unwrap();
        assert_eq!(
            author_should[0]["terms"]["scholar_ids"],
            json!([scholar_id])
        );
        assert_eq!(
            author_should[1]["match"]["author_names"]["query"],
            json!("李景虹")
        );

        // 复合查询（中文人名 + 主题词）：仅人名词扩展 scholar_ids，主题词保持原 multi_match
        let combo_q = sample_query("achievement", "王定胜 CO2");
        let combo_parsed = parse_query_text(&combo_q.q);
        let combo_exp = WorksScholarExpansion {
            exact_by_term: HashMap::from([("王定胜".to_owned(), vec![scholar_id.clone()])]),
            fallback_pinyin_scholar_ids: vec![],
        };
        let (combo_body, _) = OpenSearchIndex::works_query_and_sort_with_expansion(
            &combo_q,
            &combo_parsed,
            &combo_exp,
        );
        let combo_must = combo_body["bool"]["must"][0]["bool"]["should"][2]["bool"]["must"]
            .as_array()
            .unwrap();
        assert_eq!(combo_must.len(), 2);
        assert!(combo_must[0].get("dis_max").is_some());
        assert_eq!(combo_must[1]["multi_match"]["query"], "co2");

        // 保守版拼音兜底：仅单词且无精确中文学者时以低权重 0.5 召回
        let fallback_id = Uuid::from_bytes([0x22; 16]).to_string();
        let fb = WorksScholarExpansion {
            exact_by_term: HashMap::new(),
            fallback_pinyin_scholar_ids: vec![fallback_id.clone()],
        };
        let (fb_body, _) = OpenSearchIndex::works_query_and_sort_with_expansion(&q, &parsed, &fb);
        let fb_queries = fb_body["bool"]["must"][0]["bool"]["should"][2]["bool"]["must"][0]
            ["dis_max"]["queries"]
            .as_array()
            .unwrap();
        assert_eq!(
            fb_queries[0]["multi_match"]["fields"],
            json!([
                "title^5",
                "keywords^3",
                "author_names^2",
                "venue^1",
                "primary_identifier.text^3"
            ])
        );
        assert_eq!(fb_queries[1]["constant_score"]["boost"], 0.5);
        assert_eq!(
            fb_queries[1]["constant_score"]["filter"]["terms"]["scholar_ids"],
            json!([fallback_id])
        );
    }

    #[tokio::test]
    async fn search_achievements_expands_exact_chinese_scholar_without_pinyin_fallback() {
        use wiremock::matchers::path;

        let server = MockServer::start().await;
        let scholar_id = Uuid::from_bytes([0x31; 16]);
        let work_id = Uuid::from_bytes([0x32; 16]);

        Mock::given(method("POST"))
            .and(path("/share_scholars/_search"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "hits": {
                    "hits": [
                        {"_id": scholar_id.to_string()}
                    ]
                }
            })))
            .expect(1)
            .mount(&server)
            .await;
        mount_pit_and_search(
            &server,
            vec![hit(
                work_id,
                20.0,
                vec![json!(20.0), json!(work_id.to_string())],
            )],
            1,
        )
        .await;

        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        let q = sample_query("achievement", "王定胜");
        let parsed = parse_query_text(&q.q);
        let page = idx.search_achievements(&q, &parsed, None).await.unwrap();
        assert_eq!(page.total, 1);

        let requests = server.received_requests().await.unwrap();
        let scholar_reqs: Vec<_> = requests
            .iter()
            .filter(|r| r.url.path() == "/share_scholars/_search")
            .collect();
        assert_eq!(scholar_reqs.len(), 1);
        let lookup_body = scholar_reqs[0].body_json::<Value>().unwrap();
        assert_eq!(lookup_body["_source"], json!(false));
        assert_eq!(
            lookup_body["query"]["bool"]["should"][0]["terms"]["normalized_name"],
            json!(["王定胜"])
        );

        let works_req = requests
            .iter()
            .find(|r| r.url.path() == "/_search")
            .unwrap()
            .body_json::<Value>()
            .unwrap();
        assert!(works_req.to_string().contains(&scholar_id.to_string()));
    }

    #[tokio::test]
    async fn search_achievements_falls_back_to_pinyin_only_when_exact_chinese_misses() {
        use wiremock::matchers::{body_string_contains, path};

        let server = MockServer::start().await;
        let pinyin_scholar_id = Uuid::from_bytes([0x41; 16]);
        let work_id = Uuid::from_bytes([0x42; 16]);

        Mock::given(method("POST"))
            .and(path("/share_scholars/_search"))
            .and(body_string_contains("张三丰"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"hits": {"hits": []}})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/share_scholars/_search"))
            .and(body_string_contains("sanfeng zhang"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "hits": {
                    "hits": [
                        {"_id": pinyin_scholar_id.to_string()}
                    ]
                }
            })))
            .expect(1)
            .mount(&server)
            .await;
        mount_pit_and_search(
            &server,
            vec![hit(
                work_id,
                0.5,
                vec![json!(0.5), json!(work_id.to_string())],
            )],
            1,
        )
        .await;

        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        let q = sample_query("achievement", "张三丰");
        let parsed = parse_query_text(&q.q);
        let page = idx.search_achievements(&q, &parsed, None).await.unwrap();
        assert_eq!(page.total, 1);

        let works_req = server
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .find(|r| r.url.path() == "/_search")
            .unwrap()
            .body_json::<Value>()
            .unwrap();
        let dis_max = &works_req["query"]["bool"]["must"][0]["bool"]["should"][2]["bool"]["must"]
            [0]["dis_max"]["queries"];
        assert_eq!(dis_max[1]["constant_score"]["boost"], 0.5);
        assert_eq!(
            dis_max[1]["constant_score"]["filter"]["terms"]["scholar_ids"],
            json!([pinyin_scholar_id.to_string()])
        );
    }

    #[tokio::test]
    async fn search_achievements_multi_term_and_lookup_failure_degrade_gracefully() {
        use wiremock::matchers::path;

        // 多词查询（两个中文词）：只给命中的人名扩展，不触发拼音兜底
        let server = MockServer::start().await;
        let scholar_id = Uuid::from_bytes([0x51; 16]);
        let work_id = Uuid::from_bytes([0x52; 16]);
        Mock::given(method("POST"))
            .and(path("/share_scholars/_search"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "hits": {
                    "hits": [
                        {
                            "_id": scholar_id.to_string(),
                            "_source": {
                                "normalized_name": "王定胜",
                                "aliases_exact": ["Dingsheng Wang"]
                            }
                        }
                    ]
                }
            })))
            .expect(1)
            .mount(&server)
            .await;
        mount_pit_and_search(
            &server,
            vec![hit(
                work_id,
                25.0,
                vec![json!(25.0), json!(work_id.to_string())],
            )],
            1,
        )
        .await;

        let idx = OpenSearchIndex::new(server.uri(), "share_works", "share_scholars");
        let q = sample_query("achievement", "王定胜 催化");
        let parsed = parse_query_text(&q.q);
        idx.search_achievements(&q, &parsed, None).await.unwrap();
        let works_req = server
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .find(|r| r.url.path() == "/_search")
            .unwrap()
            .body_json::<Value>()
            .unwrap();
        let musts = works_req["query"]["bool"]["must"][0]["bool"]["should"][2]["bool"]["must"]
            .as_array()
            .unwrap();
        assert_eq!(musts.len(), 2);
        assert!(musts[0].to_string().contains(&scholar_id.to_string()));
        assert_eq!(musts[1]["multi_match"]["query"], "催化");

        // 反查失败（HTTP 500）时优雅降级，主检索仍正常返回
        let server_fail = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/share_scholars/_search"))
            .respond_with(ResponseTemplate::new(500).set_body_string("lookup error"))
            .expect(1)
            .mount(&server_fail)
            .await;
        mount_pit_and_search(&server_fail, vec![], 0).await;
        let idx_fail = OpenSearchIndex::new(server_fail.uri(), "share_works", "share_scholars");
        let q_single = sample_query("achievement", "李景虹");
        let parsed_single = parse_query_text(&q_single.q);
        let page = idx_fail
            .search_achievements(&q_single, &parsed_single, None)
            .await
            .unwrap();
        assert_eq!(page.total, 0);
    }
}
