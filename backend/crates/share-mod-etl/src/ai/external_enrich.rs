//! 免费三源外部权威学者姓名富化（OpenAlex `/authors` 批量、Wikidata SPARQL 批量、ORCID Public API v3.0 `/person`）。
use super::{
    han_backfill::{
        is_expandable_canonical_latin, promote_initial_to_full_latin_tx, promote_scholar_name_tx,
    },
    name_key::{self, NameKeyKind},
};
use crate::scholar_tx::{Result, db, invalid};
use reqwest::{Client, StatusCode, Url, header, redirect};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};
use tokio::sync::{Mutex, Semaphore};

const USER_AGENT: &str = "SHARE-Academic-Enricher/1.0 (https://share.ubaa.top)";
const OPENALEX_AUTHORS_URL: &str = "https://api.openalex.org/authors";
const WIKIDATA_SPARQL_URL: &str = "https://query.wikidata.org/sparql";
const ORCID_API_BASE: &str = "https://pub.orcid.org/v3.0";

const OPENALEX_BATCH_SIZE: usize = 50;
const WIKIDATA_BATCH_SIZE: usize = 100;
/// 严格低于 ORCID 匿名公共 API 持续速率上限（~8 req/s），避免长程批量任务触发 IP 级 429。
const ORCID_PACER_INTERVAL_MS: u64 = 160;
const ORCID_RATE_LIMIT_CIRCUIT_BREAKER: usize = 5;
const PROGRESS_INTERVAL: usize = 200;
const SAMPLE_CAP: usize = 30;
const MAX_RETRY_AFTER_SECS: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrichSource {
    OpenAlex,
    Wikidata,
    Orcid,
}

impl EnrichSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAlex => "openalex",
            Self::Wikidata => "wikidata",
            Self::Orcid => "orcid",
        }
    }

    fn parse_one(token: &str) -> Result<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "openalex" => Ok(Self::OpenAlex),
            "wikidata" => Ok(Self::Wikidata),
            "orcid" => Ok(Self::Orcid),
            other => Err(invalid(&format!(
                "未知外部富化来源 `{other}`，仅支持 openalex,orcid,wikidata"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrichOptions {
    pub apply: bool,
    pub org_ids: Vec<i64>,
    pub min_works: i64,
    pub limit: Option<usize>,
    pub sources: Vec<EnrichSource>,
    pub initial_only: bool,
    pub concurrency: usize,
    pub force: bool,
    /// 后台常驻增量模式：优先按最新入库学者（`s.id DESC`）快速扫描、对 `status='error'` 启用 24 小时退避、
    /// 静默终端进度输出并在批次间响应 `SIGTERM` 停机信号。
    pub newest_first: bool,
}

impl Default for EnrichOptions {
    fn default() -> Self {
        Self {
            apply: false,
            org_ids: Vec::new(),
            min_works: 3,
            limit: None,
            sources: vec![
                EnrichSource::OpenAlex,
                EnrichSource::Wikidata,
                EnrichSource::Orcid,
            ],
            initial_only: false,
            concurrency: 6,
            force: false,
            newest_first: false,
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct SourceEnrichStats {
    pub candidates_scanned: usize,
    pub promoted_han: usize,
    pub expanded_initial_latin: usize,
    pub no_match: usize,
    pub ambiguous: usize,
    pub errors: usize,
    pub buckets_enqueued: u64,
}

#[derive(Debug, Default, Serialize)]
pub struct EnrichSummary {
    pub apply: bool,
    pub org_ids: Vec<i64>,
    pub min_works: i64,
    pub limit: Option<usize>,
    pub initial_only: bool,
    pub concurrency: usize,
    pub force: bool,
    pub sources: Vec<EnrichSource>,
    pub total_promoted_han: usize,
    pub total_expanded_initial_latin: usize,
    pub total_buckets_enqueued: u64,
    pub openalex: SourceEnrichStats,
    pub wikidata: SourceEnrichStats,
    pub orcid: SourceEnrichStats,
    pub sample_promotions: Vec<String>,
    pub sample_latin_expansions: Vec<String>,
    pub sample_ambiguous: Vec<String>,
}

pub fn parse_enrich_args(args: impl IntoIterator<Item = String>) -> Result<EnrichOptions> {
    let mut opts = EnrichOptions::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let mut take_val = |flag: &str, inline: Option<&str>| -> Result<String> {
            if let Some(v) = inline {
                return Ok(v.to_owned());
            }
            iter.next()
                .ok_or_else(|| invalid(&format!("{flag} 缺少参数值")))
        };
        if arg == "--apply" {
            opts.apply = true;
        } else if arg == "--initial-only" {
            opts.initial_only = true;
        } else if arg == "--force" {
            opts.force = true;
        } else if arg == "--org-ids" || arg.starts_with("--org-ids=") {
            let val = take_val("--org-ids", arg.strip_prefix("--org-ids="))?;
            let mut ids = Vec::new();
            for part in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let id = part
                    .parse::<i64>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| invalid("`--org-ids` 须为正整数逗号列表，如 1,2,3"))?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            if ids.is_empty() {
                return Err(invalid("`--org-ids` 不能为空"));
            }
            opts.org_ids = ids;
        } else if arg == "--min-works" || arg.starts_with("--min-works=") {
            let val = take_val("--min-works", arg.strip_prefix("--min-works="))?;
            opts.min_works = val
                .trim()
                .parse::<i64>()
                .ok()
                .filter(|&n| n >= 0)
                .ok_or_else(|| invalid("`--min-works` 须为非负整数"))?;
        } else if arg == "--limit" || arg.starts_with("--limit=") {
            let val = take_val("--limit", arg.strip_prefix("--limit="))?;
            let n = val
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| invalid("`--limit` 须为正整数"))?;
            opts.limit = Some(n);
        } else if arg == "--sources" || arg.starts_with("--sources=") {
            let val = take_val("--sources", arg.strip_prefix("--sources="))?;
            let mut parsed = Vec::new();
            for token in val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let src = EnrichSource::parse_one(token)?;
                if !parsed.contains(&src) {
                    parsed.push(src);
                }
            }
            if parsed.is_empty() {
                return Err(invalid("`--sources` 不能为空"));
            }
            opts.sources = parsed;
        } else if arg == "--concurrency" || arg.starts_with("--concurrency=") {
            let val = take_val("--concurrency", arg.strip_prefix("--concurrency="))?;
            let c = val
                .trim()
                .parse::<usize>()
                .map_err(|_| invalid("`--concurrency` 须为 1..=16 的整数"))?;
            if c == 0 {
                return Err(invalid("`--concurrency` 不能为 0"));
            }
            opts.concurrency = c.clamp(1, 16);
        } else {
            return Err(invalid(&format!("`--enrich-external-names` 不支持参数 `{arg}`")));
        }
    }
    opts.concurrency = opts.concurrency.clamp(1, 16);
    Ok(opts)
}

pub(crate) fn normalize_openalex_short_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let short = trimmed
        .strip_prefix("https://openalex.org/")
        .or_else(|| trimmed.strip_prefix("http://openalex.org/"))
        .unwrap_or(trimmed)
        .trim();
    let digits = short.strip_prefix('A').or_else(|| short.strip_prefix('a'))?;
    (!digits.is_empty() && digits.len() <= 24 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("A{digits}"))
}

fn parse_retry_after(value: Option<&header::HeaderValue>) -> Option<Duration> {
    let text = value?.to_str().ok()?.trim();
    if let Ok(secs) = text.parse::<u64>() {
        return Some(Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS)));
    }
    httpdate::parse_http_date(text).ok().map(|at| {
        at.duration_since(SystemTime::now())
            .unwrap_or_default()
            .min(Duration::from_secs(MAX_RETRY_AFTER_SECS))
    })
}

fn build_http_client() -> Result<Client> {
    Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .pool_max_idle_per_host(16)
        .redirect(redirect::Policy::limited(4))
        .build()
        .map_err(|_| share_core::AppError::Internal("初始化外部富化 HTTP 客户端失败".into()))
}

#[derive(Debug)]
enum HttpOutcome {
    Json(Value),
    NotFound(u16),
    Failed(String),
}

async fn send_with_retry(
    build_req: impl Fn() -> reqwest::RequestBuilder,
) -> HttpOutcome {
    for attempt in 0..=3u32 {
        match build_req().send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    return match resp.bytes().await {
                        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                            Ok(val) => HttpOutcome::Json(val),
                            Err(_) => HttpOutcome::Failed("invalid_json_response".into()),
                        },
                        Err(err) => {
                            let clean = err.without_url();
                            HttpOutcome::Failed(format!("body_read_error: {clean}"))
                        }
                    };
                }
                // ORCID 对已停用/锁定档案返回 409 Conflict，与 404/410 一样属于永久无公开记录而非瞬时网络错。
                if matches!(
                    status,
                    StatusCode::NOT_FOUND | StatusCode::GONE | StatusCode::CONFLICT
                ) {
                    return HttpOutcome::NotFound(status.as_u16());
                }
                let retryable = status == StatusCode::TOO_MANY_REQUESTS
                    || status == StatusCode::REQUEST_TIMEOUT
                    || status.is_server_error();
                if retryable && attempt < 3 {
                    let header_wait = parse_retry_after(resp.headers().get(header::RETRY_AFTER));
                    let backoff = Duration::from_millis(600 * (1u64 << attempt));
                    tokio::time::sleep(header_wait.unwrap_or(backoff).max(backoff)).await;
                    continue;
                }
                return HttpOutcome::Failed(format!("http_status_{}", status.as_u16()));
            }
            Err(err) => {
                if attempt < 3 && (err.is_timeout() || err.is_connect() || err.is_request()) {
                    tokio::time::sleep(Duration::from_millis(600 * (1u64 << attempt))).await;
                    continue;
                }
                let clean = err.without_url();
                return HttpOutcome::Failed(format!("transport_error: {clean}"));
            }
        }
    }
    HttpOutcome::Failed("max_retries_exceeded".into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenAlexAuthorEntry {
    pub short_id: String,
    pub source_url: String,
    pub orcid: Option<String>,
    pub names: Vec<String>,
}

pub(crate) fn parse_openalex_authors_json(
    root: &Value,
) -> std::result::Result<HashMap<String, OpenAlexAuthorEntry>, &'static str> {
    let results = root
        .get("results")
        .and_then(Value::as_array)
        .ok_or("malformed_openalex_json_missing_results")?;
    let mut out = HashMap::with_capacity(results.len());
    for item in results {
        let Some(raw_id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(short_id) = normalize_openalex_short_id(raw_id) else {
            continue;
        };
        let mut names = Vec::new();
        if let Some(dn) = item
            .get("display_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            names.push(dn.to_owned());
        }
        if let Some(alts) = item
            .get("display_name_alternatives")
            .and_then(Value::as_array)
        {
            for alt in alts.iter().filter_map(Value::as_str) {
                let trimmed = alt.trim();
                if !trimmed.is_empty() && !names.iter().any(|n| n == trimmed) {
                    names.push(trimmed.to_owned());
                }
            }
        }
        let orcid = item
            .get("orcid")
            .and_then(Value::as_str)
            .and_then(crate::paper::normalize_orcid);
        let source_url = format!("https://openalex.org/{short_id}");
        out.insert(
            short_id.clone(),
            OpenAlexAuthorEntry {
                short_id,
                source_url,
                orcid,
                names,
            },
        );
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HanDecision {
    Promoted {
        han_simplified: String,
        variants: Vec<String>,
        source_url: String,
    },
    NoMatch,
    Ambiguous {
        reason: &'static str,
    },
}

fn contains_any_han_signal<'a>(
    current_name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> bool {
    candidates.into_iter().any(|raw| {
        name_key::extracted_han_name_for_latin(raw, current_name).is_some()
            || name_key::extracted_han_name(raw).is_some()
    })
}

/// 综合带来源 URL 的外部候选名列表 `(candidate_name, source_url)` 与学者库内已有别名/已确认中文署名，
/// 判定是否产生唯一且零冲突的简体中文名，并精确记录实际提供该中文名的记录 `source_url`。
pub(crate) fn evaluate_sourced_han_candidates(
    scholar_name: &str,
    scholar_aliases: &[String],
    confirmed_han_names: &[String],
    sourced_external_names: &[(String, String)],
    fallback_source_url: &str,
) -> HanDecision {
    let cur = scholar_name.trim();
    if !contains_any_han_signal(cur, sourced_external_names.iter().map(|(n, _)| n.as_str())) {
        return HanDecision::NoMatch;
    }
    let Some((ext_han, _)) = name_key::unique_han_name(
        cur,
        sourced_external_names.iter().map(|(n, _)| n.as_str()),
    ) else {
        return HanDecision::Ambiguous {
            reason: "external_han_conflict_or_incompatible",
        };
    };
    if !name_key::pure_han_compatible(cur, &ext_han) {
        return HanDecision::Ambiguous {
            reason: "external_han_incompatible_with_primary",
        };
    }
    let all_iter = sourced_external_names
        .iter()
        .map(|(n, _)| n.as_str())
        .chain(scholar_aliases.iter().map(String::as_str))
        .chain(confirmed_han_names.iter().map(String::as_str))
        .chain(std::iter::once(cur));
    let Some((verified_han, variants)) = name_key::unique_han_name(cur, all_iter) else {
        return HanDecision::Ambiguous {
            reason: "conflicts_with_existing_db_names",
        };
    };
    if verified_han != ext_han {
        return HanDecision::Ambiguous {
            reason: "simplified_han_mismatch",
        };
    }
    let winning_url = sourced_external_names
        .iter()
        .find(|(raw, _)| {
            name_key::extracted_han_name_for_latin(raw, cur)
                .is_some_and(|h| name_key::to_simplified_han(&h) == verified_han)
        })
        .map(|(_, u)| u.as_str())
        .unwrap_or(fallback_source_url);
    HanDecision::Promoted {
        han_simplified: verified_han,
        variants,
        source_url: winning_url.to_owned(),
    }
}

pub(crate) fn evaluate_han_candidates(
    scholar_name: &str,
    scholar_aliases: &[String],
    confirmed_han_names: &[String],
    external_names: &[String],
    source_url: &str,
) -> HanDecision {
    let sourced: Vec<(String, String)> = external_names
        .iter()
        .map(|n| (n.clone(), source_url.to_owned()))
        .collect();
    evaluate_sourced_han_candidates(
        scholar_name,
        scholar_aliases,
        confirmed_han_names,
        &sourced,
        source_url,
    )
}

/// 聚合单个学者的全部活跃 OpenAlex 档案：
/// 1) 校验库内学者 ORCID 与所有命中的 OpenAlex 档案 ORCID 无跨人冲突；
/// 2) 聚合全部候选名并精确定位实际提供匹配中文名的 OpenAlex 档案 `source_url`。
pub(crate) fn evaluate_openalex_scholar(
    scholar_name: &str,
    scholar_aliases: &[String],
    confirmed_han_names: &[String],
    scholar_orcid: Option<&str>,
    openalex_ids: &[String],
    parsed: &HashMap<String, OpenAlexAuthorEntry>,
) -> (HanDecision, Vec<String>, String) {
    let norm_scholar_orcid = scholar_orcid.and_then(crate::paper::normalize_orcid);
    let mut seen_oa_orcid: Option<String> = None;
    let mut multi_oa_orcid_conflict = false;
    let mut skipped_db_orcid_conflict = false;
    let mut compatible_entries = 0usize;
    let mut sourced_names: Vec<(String, String)> = Vec::new();
    let mut distinct_names: Vec<String> = Vec::new();
    let mut first_matched_url: Option<String> = None;

    for aid in openalex_ids {
        let Some(entry) = parsed.get(aid) else {
            continue;
        };
        if let Some(db_orcid) = norm_scholar_orcid.as_deref() {
            // 多 ORCID 合并后的学者名下可能挂有多个 OpenAlex 映射；忽略 ORCID 与主档案不一致的次要/污染映射，
            // 仅采信与库内主 ORCID 一致或无 ORCID 标注的档案，避免误杀合法主档案。
            if let Some(oa_orcid) = entry.orcid.as_deref()
                && db_orcid != oa_orcid
            {
                skipped_db_orcid_conflict = true;
                continue;
            }
        } else if let Some(oa_orcid) = entry.orcid.as_deref() {
            if let Some(prev_orcid) = seen_oa_orcid.as_deref() {
                if prev_orcid != oa_orcid {
                    multi_oa_orcid_conflict = true;
                }
            } else {
                seen_oa_orcid = Some(oa_orcid.to_owned());
            }
        }
        compatible_entries += 1;
        if first_matched_url.is_none() {
            first_matched_url = Some(entry.source_url.clone());
        }
        for n in &entry.names {
            sourced_names.push((n.clone(), entry.source_url.clone()));
            if !distinct_names.contains(n) {
                distinct_names.push(n.clone());
            }
        }
    }

    let fallback_url = first_matched_url.unwrap_or_else(|| {
        openalex_ids
            .first()
            .map(|id| format!("https://openalex.org/{id}"))
            .unwrap_or_default()
    });
    if compatible_entries == 0 && skipped_db_orcid_conflict {
        return (
            HanDecision::Ambiguous {
                reason: "openalex_orcid_conflicts_with_scholar",
            },
            distinct_names,
            fallback_url,
        );
    }
    if multi_oa_orcid_conflict {
        return (
            HanDecision::Ambiguous {
                reason: "multiple_openalex_profiles_orcid_conflict",
            },
            distinct_names,
            fallback_url,
        );
    }
    let decision = evaluate_sourced_han_candidates(
        scholar_name,
        scholar_aliases,
        confirmed_han_names,
        &sourced_names,
        &fallback_url,
    );
    let effective_url = match &decision {
        HanDecision::Promoted { source_url, .. } => source_url.clone(),
        _ => fallback_url,
    };
    (decision, distinct_names, effective_url)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WikidataLabelHit {
    pub item_url: String,
    pub lang: String,
    pub lang_rank: u8,
    pub label: String,
}

#[derive(Debug, Default)]
pub(crate) struct WikidataBatchHits {
    pub by_orcid: HashMap<String, Vec<WikidataLabelHit>>,
    pub by_openalex: HashMap<String, Vec<WikidataLabelHit>>,
}

fn wikidata_lang_rank(lang: &str) -> Option<u8> {
    match lang.trim().to_ascii_lowercase().as_str() {
        "zh-cn" => Some(0),
        "zh-hans" => Some(1),
        "zh" => Some(2),
        "zh-tw" => Some(3),
        "zh-hk" => Some(4),
        _ => None,
    }
}

fn normalize_wikidata_entity_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("http://www.wikidata.org/entity/") {
        format!("https://www.wikidata.org/entity/{rest}")
    } else {
        trimmed.to_owned()
    }
}

pub(crate) fn build_wikidata_sparql_query(orcids: &[String], openalex_ids: &[String]) -> Option<String> {
    let clean_orcids: Vec<String> = orcids
        .iter()
        .filter_map(|o| crate::paper::normalize_orcid(o))
        .collect();
    let clean_oas: Vec<String> = openalex_ids
        .iter()
        .filter_map(|a| normalize_openalex_short_id(a))
        .collect();
    if clean_orcids.is_empty() && clean_oas.is_empty() {
        return None;
    }
    let orcid_clause = (!clean_orcids.is_empty()).then(|| {
        let vals = clean_orcids
            .iter()
            .map(|o| format!("\"{o}\""))
            .collect::<Vec<_>>()
            .join(" ");
        format!("{{ VALUES ?orcid {{ {vals} }} ?item wdt:P496 ?orcid . }}")
    });
    let oa_clause = (!clean_oas.is_empty()).then(|| {
        let vals = clean_oas
            .iter()
            .map(|a| format!("\"{a}\""))
            .collect::<Vec<_>>()
            .join(" ");
        format!("{{ VALUES ?oa {{ {vals} }} ?item wdt:P10283 ?oa . }}")
    });
    let matcher = match (orcid_clause, oa_clause) {
        (Some(a), Some(b)) => format!("{a} UNION {b}"),
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    };
    Some(format!(
        "SELECT ?item ?orcid ?oa ?lang ?label WHERE {{ {matcher} ?item rdfs:label ?label . BIND(LANG(?label) AS ?lang) FILTER(?lang IN (\"zh-cn\", \"zh-hans\", \"zh\", \"zh-tw\", \"zh-hk\")) }}"
    ))
}

pub(crate) fn parse_wikidata_sparql_json(
    root: &Value,
) -> std::result::Result<WikidataBatchHits, &'static str> {
    let bindings = root
        .pointer("/results/bindings")
        .and_then(Value::as_array)
        .ok_or("malformed_wikidata_json_missing_bindings")?;
    let mut out = WikidataBatchHits::default();
    for b in bindings {
        let Some(item_raw) = b.pointer("/item/value").and_then(Value::as_str) else {
            continue;
        };
        let Some(label) = b
            .pointer("/label/value")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let lang = b
            .pointer("/lang/value")
            .or_else(|| b.pointer("/label/xml:lang"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(lang_rank) = wikidata_lang_rank(lang) else {
            continue;
        };
        let hit = WikidataLabelHit {
            item_url: normalize_wikidata_entity_url(item_raw),
            lang: lang.to_ascii_lowercase(),
            lang_rank,
            label: label.to_owned(),
        };
        if let Some(orcid) = b
            .pointer("/orcid/value")
            .and_then(Value::as_str)
            .and_then(crate::paper::normalize_orcid)
        {
            out.by_orcid.entry(orcid).or_default().push(hit.clone());
        }
        if let Some(oa) = b
            .pointer("/oa/value")
            .and_then(Value::as_str)
            .and_then(normalize_openalex_short_id)
        {
            out.by_openalex.entry(oa).or_default().push(hit);
        }
    }
    for hits in out.by_orcid.values_mut().chain(out.by_openalex.values_mut()) {
        hits.sort_by(|a, b| {
            (a.lang_rank, &a.item_url, &a.label).cmp(&(b.lang_rank, &b.item_url, &b.label))
        });
        hits.dedup_by(|a, b| a.item_url == b.item_url && a.lang == b.lang && a.label == b.label);
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct OrcidPersonExtract {
    pub credit_name: Option<String>,
    pub given_names: Option<String>,
    pub family_name: Option<String>,
    pub other_names: Vec<String>,
    pub researcher_urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OrcidDecision {
    PromotedHan {
        han_simplified: String,
        variants: Vec<String>,
        source_url: String,
    },
    ExpandedInitialLatin {
        expanded_latin: String,
        source_url: String,
    },
    NoMatch,
    Ambiguous {
        reason: &'static str,
    },
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}')
}

pub(crate) fn parse_orcid_person_json(root: &Value) -> OrcidPersonExtract {
    let read_str = |ptr: &str| -> Option<String> {
        root.pointer(ptr)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let credit_name = read_str("/name/credit-name/value");
    let given_names = read_str("/name/given-names/value");
    let family_name = read_str("/name/family-name/value");

    let mut other_names = Vec::new();
    if let Some(arr) = root
        .pointer("/other-names/other-name")
        .and_then(Value::as_array)
    {
        for entry in arr {
            if let Some(content) = entry
                .get("content")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if content.contains([';', '；', '、', '/'])
                    && name_key::extracted_han_name(content).is_none()
                {
                    for piece in content
                        .split([';', '；', '、', '/'])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        if !other_names.iter().any(|x| x == piece) {
                            other_names.push(piece.to_owned());
                        }
                    }
                } else if !other_names.iter().any(|x| x == content) {
                    other_names.push(content.to_owned());
                }
            }
        }
    }

    let mut researcher_urls = Vec::new();
    if let Some(arr) = root
        .pointer("/researcher-urls/researcher-url")
        .and_then(Value::as_array)
    {
        for entry in arr {
            if let Some(u) = entry
                .pointer("/url/value")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                && researcher_urls.len() < 32
                && !researcher_urls.iter().any(|x| x == u)
            {
                researcher_urls.push(u.to_owned());
            }
        }
    }

    OrcidPersonExtract {
        credit_name,
        given_names,
        family_name,
        other_names,
        researcher_urls,
    }
}

/// 从 ORCID `/person` 结构化姓名构造候选姓名串，避免把单拆分的双字名（如 `given-names="晓锋"`）
/// 误作独立两字全名送入 `unique_han_name` 触发伪冲突。
pub(crate) fn collect_orcid_candidate_names(
    scholar_name: &str,
    extract: &OrcidPersonExtract,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_unique = |s: String| {
        let t = s.trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_owned());
        }
    };

    if let Some(credit) = &extract.credit_name {
        push_unique(credit.clone());
    }
    match (&extract.given_names, &extract.family_name) {
        (Some(given), Some(family)) => {
            let g = given.trim();
            let f = family.trim();
            let g_pure_han = !g.is_empty() && g.chars().all(is_cjk);
            let f_pure_han = !f.is_empty() && f.chars().all(is_cjk);
            if g_pure_han && f_pure_han {
                let direct = format!("{f}{g}");
                let spaced = format!("{f} {g}");
                // 若用户在 ORCID 误将中文姓/名框填反（如 family="伟"、given="全"），
                // 优先通过 spaced 汉字姓氏规则纠偏为 "全伟"，避免直接拼接出倒序 "伟全"。
                if let Some(resolved) =
                    name_key::extracted_han_name_for_latin(&spaced, scholar_name)
                    && resolved != direct
                {
                    push_unique(resolved);
                } else {
                    push_unique(direct);
                }
            } else {
                push_unique(format!("{g} {f}"));
                if g.chars().any(is_cjk) && f.chars().any(is_cjk) {
                    push_unique(format!("{f}{g}"));
                }
            }
        }
        (Some(only), None) | (None, Some(only)) => {
            push_unique(only.clone());
        }
        (None, None) => {}
    }
    for other in &extract.other_names {
        push_unique(other.clone());
    }
    out
}

pub(crate) fn evaluate_orcid_person(
    scholar_name: &str,
    scholar_aliases: &[String],
    confirmed_han_names: &[String],
    orcid: &str,
    extract: &OrcidPersonExtract,
) -> OrcidDecision {
    let source_url = format!("https://orcid.org/{orcid}");
    let all_names = collect_orcid_candidate_names(scholar_name, extract);

    match evaluate_han_candidates(
        scholar_name,
        scholar_aliases,
        confirmed_han_names,
        &all_names,
        &source_url,
    ) {
        HanDecision::Promoted {
            han_simplified,
            variants,
            source_url,
        } => {
            return OrcidDecision::PromotedHan {
                han_simplified,
                variants,
                source_url,
            };
        }
        HanDecision::Ambiguous { reason } => {
            return OrcidDecision::Ambiguous { reason };
        }
        HanDecision::NoMatch => {}
    }

    // Priority 2: 无汉字且当前主名为 Initial（如 `Y. Ban`）时，尝试用 ORCID given+family 或 credit-name 展开全名。
    let cur = scholar_name.trim();
    if name_key::parse_name(cur).kind != NameKeyKind::Initial {
        return OrcidDecision::NoMatch;
    }

    let given_family = extract
        .given_names
        .as_ref()
        .zip(extract.family_name.as_ref())
        .map(|(g, f)| name_key::clean_raw_name(&format!("{} {}", g.trim(), f.trim())))
        .filter(|s| is_expandable_canonical_latin(s));
    let credit_latin = extract
        .credit_name
        .as_ref()
        .map(|c| name_key::clean_raw_name(c))
        .filter(|s| is_expandable_canonical_latin(s));

    if let (Some(gf), Some(cl)) = (&given_family, &credit_latin)
        && !name_key::names_orcid_compatible(gf, cl)
    {
        return OrcidDecision::Ambiguous {
            reason: "orcid_given_family_conflicts_with_credit_name",
        };
    }

    let Some(candidate) = given_family.or(credit_latin) else {
        return OrcidDecision::NoMatch;
    };

    if !name_key::names_orcid_compatible(cur, &candidate)
        || !name_key::scholar_credit_name_compatible(cur, scholar_aliases, &candidate)
    {
        return OrcidDecision::Ambiguous {
            reason: "orcid_full_latin_incompatible_with_scholar",
        };
    }
    if confirmed_han_names
        .iter()
        .any(|h| name_key::names_hard_conflict(h, &candidate))
    {
        return OrcidDecision::Ambiguous {
            reason: "orcid_full_latin_conflicts_with_confirmed_han",
        };
    }

    OrcidDecision::ExpandedInitialLatin {
        expanded_latin: candidate,
        source_url,
    }
}

#[derive(Debug, Clone)]
struct CandidateScholar {
    id: i64,
    name: String,
    aliases: Vec<String>,
    orcid: Option<String>,
    openalex_ids: Vec<String>,
    confirmed_han_names: Vec<String>,
}

async fn query_candidate_ids(
    pool: &PgPool,
    opts: &EnrichOptions,
    source: EnrichSource,
    excluded_ids: &[i64],
) -> Result<Vec<i64>> {
    let source_requirement = match source {
        EnrichSource::OpenAlex => {
            "EXISTS (
                SELECT 1 FROM scholar_source_mappings sm
                WHERE sm.scholar_id = s.id
                  AND sm.status = 'active'
                  AND sm.external_author_key LIKE 'https://openalex.org/A%'
            )"
        }
        EnrichSource::Wikidata => {
            "(s.orcid IS NOT NULL OR EXISTS (
                SELECT 1 FROM scholar_source_mappings sm
                WHERE sm.scholar_id = s.id
                  AND sm.status = 'active'
                  AND sm.external_author_key LIKE 'https://openalex.org/A%'
            ))"
        }
        EnrichSource::Orcid => "s.orcid IS NOT NULL",
    };

    let initial_clause = if opts.initial_only {
        "AND EXISTS (
            SELECT 1 FROM scholar_name_keys snk
            WHERE snk.scholar_id = s.id AND snk.key_kind = 'initial'
        )"
    } else {
        ""
    };

    let state_clause = if opts.force {
        ""
    } else if opts.newest_first {
        "AND NOT EXISTS (
            SELECT 1 FROM scholar_external_enrich_state es
            WHERE es.scholar_id = s.id
              AND es.source_kind = $1
              AND (es.status <> 'error' OR es.fetched_at > now() - interval '24 hours')
        )"
    } else {
        "AND NOT EXISTS (
            SELECT 1 FROM scholar_external_enrich_state es
            WHERE es.scholar_id = s.id
              AND es.source_kind = $1
              AND es.status <> 'error'
        )"
    };

    let limit_clause = match opts.limit {
        Some(n) => format!("LIMIT {n}"),
        None => String::new(),
    };

    let ids: Vec<i64> = if opts.newest_first && opts.org_ids.is_empty() && opts.min_works <= 1 {
        let works_clause = if opts.min_works == 1 {
            "AND EXISTS (
                SELECT 1 FROM contributions c
                WHERE c.scholar_id = s.id AND c.status = 'confirmed'
            )"
        } else {
            ""
        };
        let sql = format!(
            "SELECT s.id
            FROM scholars s
            WHERE s.data_scope = 'real'
              AND s.publication_status IN ('published', 'candidate')
              AND NOT (s.id = ANY($2))
              AND NOT (s.name ~ ('^[' || chr(19968) || '-' || chr(40959) || ']{{2,6}}$'))
              AND {source_requirement}
              {initial_clause}
              {state_clause}
              {works_clause}
              AND NOT EXISTS (SELECT 1 FROM ownership_bindings ob WHERE ob.scholar_id = s.id AND ob.status = 'active')
              AND NOT EXISTS (SELECT 1 FROM ownership_disputes od WHERE od.scholar_id = s.id AND od.status = 'open')
              AND NOT EXISTS (SELECT 1 FROM claim_applications ca
                              WHERE ca.scholar_id = s.id
                                AND ca.claim_status IN ('submitted', 'verifying', 'needs_supplement', 'pending_review'))
            ORDER BY s.id DESC
            {limit_clause}"
        );
        sqlx::query_scalar(&sql)
            .bind(source.as_str())
            .bind(excluded_ids)
            .fetch_all(pool)
            .await
            .map_err(db)?
    } else if !opts.org_ids.is_empty() {
        let sql = format!(
            "WITH eligible_works AS MATERIALIZED (
                SELECT m.scholar_id, MAX(m.work_count)::bigint AS work_count
                FROM scholar_org_memberships m
                WHERE m.organization_id = ANY($3)
                GROUP BY m.scholar_id
                HAVING MAX(m.work_count) >= $4
            )
            SELECT s.id
            FROM eligible_works ew
            JOIN scholars s ON s.id = ew.scholar_id
            WHERE s.data_scope = 'real'
              AND s.publication_status IN ('published', 'candidate')
              AND NOT (s.id = ANY($2))
              AND NOT (s.name ~ ('^[' || chr(19968) || '-' || chr(40959) || ']{{2,6}}$'))
              AND {source_requirement}
              {initial_clause}
              {state_clause}
              AND NOT EXISTS (SELECT 1 FROM ownership_bindings ob WHERE ob.scholar_id = s.id AND ob.status = 'active')
              AND NOT EXISTS (SELECT 1 FROM ownership_disputes od WHERE od.scholar_id = s.id AND od.status = 'open')
              AND NOT EXISTS (SELECT 1 FROM claim_applications ca
                              WHERE ca.scholar_id = s.id
                                AND ca.claim_status IN ('submitted', 'verifying', 'needs_supplement', 'pending_review'))
            ORDER BY ew.work_count DESC, s.id ASC
            {limit_clause}"
        );
        sqlx::query_scalar(&sql)
            .bind(source.as_str())
            .bind(excluded_ids)
            .bind(&opts.org_ids)
            .bind(opts.min_works)
            .fetch_all(pool)
            .await
            .map_err(db)?
    } else if opts.min_works > 0 {
        let sql = format!(
            "WITH eligible_works AS MATERIALIZED (
                SELECT c.scholar_id, count(*)::bigint AS work_count
                FROM contributions c
                WHERE c.status = 'confirmed' AND c.scholar_id IS NOT NULL
                GROUP BY c.scholar_id
                HAVING count(*) >= $3
            )
            SELECT s.id
            FROM eligible_works ew
            JOIN scholars s ON s.id = ew.scholar_id
            WHERE s.data_scope = 'real'
              AND s.publication_status IN ('published', 'candidate')
              AND NOT (s.id = ANY($2))
              AND NOT (s.name ~ ('^[' || chr(19968) || '-' || chr(40959) || ']{{2,6}}$'))
              AND {source_requirement}
              {initial_clause}
              {state_clause}
              AND NOT EXISTS (SELECT 1 FROM ownership_bindings ob WHERE ob.scholar_id = s.id AND ob.status = 'active')
              AND NOT EXISTS (SELECT 1 FROM ownership_disputes od WHERE od.scholar_id = s.id AND od.status = 'open')
              AND NOT EXISTS (SELECT 1 FROM claim_applications ca
                              WHERE ca.scholar_id = s.id
                                AND ca.claim_status IN ('submitted', 'verifying', 'needs_supplement', 'pending_review'))
            ORDER BY ew.work_count DESC, s.id ASC
            {limit_clause}"
        );
        sqlx::query_scalar(&sql)
            .bind(source.as_str())
            .bind(excluded_ids)
            .bind(opts.min_works)
            .fetch_all(pool)
            .await
            .map_err(db)?
    } else {
        let sql = format!(
            "SELECT s.id
            FROM scholars s
            LEFT JOIN (
                SELECT scholar_id, count(*)::bigint AS work_count
                FROM contributions
                WHERE status = 'confirmed' AND scholar_id IS NOT NULL
                GROUP BY scholar_id
            ) ew ON ew.scholar_id = s.id
            WHERE s.data_scope = 'real'
              AND s.publication_status IN ('published', 'candidate')
              AND NOT (s.id = ANY($2))
              AND NOT (s.name ~ ('^[' || chr(19968) || '-' || chr(40959) || ']{{2,6}}$'))
              AND {source_requirement}
              {initial_clause}
              {state_clause}
              AND NOT EXISTS (SELECT 1 FROM ownership_bindings ob WHERE ob.scholar_id = s.id AND ob.status = 'active')
              AND NOT EXISTS (SELECT 1 FROM ownership_disputes od WHERE od.scholar_id = s.id AND od.status = 'open')
              AND NOT EXISTS (SELECT 1 FROM claim_applications ca
                              WHERE ca.scholar_id = s.id
                                AND ca.claim_status IN ('submitted', 'verifying', 'needs_supplement', 'pending_review'))
            ORDER BY COALESCE(ew.work_count, 0) DESC, s.id ASC
            {limit_clause}"
        );
        sqlx::query_scalar(&sql)
            .bind(source.as_str())
            .bind(excluded_ids)
            .fetch_all(pool)
            .await
            .map_err(db)?
    };
    Ok(ids)
}

fn already_pure_simplified_han(name: &str) -> bool {
    let trimmed = name.trim();
    name_key::pure_han_name(trimmed).is_some_and(|h| h == trimmed && name_key::to_simplified_han(&h) == trimmed)
}

async fn load_candidate_batch(
    pool: &PgPool,
    ids: &[i64],
    initial_only: bool,
) -> Result<Vec<CandidateScholar>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let rows: Vec<(i64, String, Vec<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, name, aliases, orcid
         FROM scholars
         WHERE id = ANY($1)
           AND data_scope = 'real'
           AND publication_status IN ('published', 'candidate')",
    )
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(db)?;

    let oa_rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT scholar_id, external_author_key
         FROM scholar_source_mappings
         WHERE scholar_id = ANY($1)
           AND status = 'active'
           AND external_author_key LIKE 'https://openalex.org/A%'
         ORDER BY scholar_id, external_author_key",
    )
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(db)?;

    let han_rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT DISTINCT scholar_id, raw_name
         FROM contributions
         WHERE scholar_id = ANY($1)
           AND status = 'confirmed'
           AND (raw_name ~ ('[' || chr(13312) || '-' || chr(40959) || ']') OR raw_name LIKE '%&#%')",
    )
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(db)?;

    let mut oa_map: HashMap<i64, Vec<String>> = HashMap::new();
    for (sid, key) in oa_rows {
        if let Some(short) = normalize_openalex_short_id(&key) {
            let entry = oa_map.entry(sid).or_default();
            if !entry.contains(&short) {
                entry.push(short);
            }
        }
    }
    let mut han_map: HashMap<i64, Vec<String>> = HashMap::new();
    for (sid, raw) in han_rows {
        han_map.entry(sid).or_default().push(raw);
    }

    let mut by_id: HashMap<i64, CandidateScholar> = HashMap::with_capacity(rows.len());
    for (sid, name, aliases, orcid) in rows {
        if already_pure_simplified_han(&name) {
            continue;
        }
        if initial_only && name_key::parse_name(&name).kind != NameKeyKind::Initial {
            continue;
        }
        by_id.insert(
            sid,
            CandidateScholar {
                id: sid,
                name,
                aliases,
                orcid: orcid.as_deref().and_then(crate::paper::normalize_orcid),
                openalex_ids: oa_map.remove(&sid).unwrap_or_default(),
                confirmed_han_names: han_map.remove(&sid).unwrap_or_default(),
            },
        );
    }

    // 严格保持传入的 `work_count DESC, id ASC` 顺序
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

#[allow(clippy::too_many_arguments)]
async fn save_enrich_state(
    pool: &PgPool,
    scholar_id: i64,
    source: EnrichSource,
    status: &str,
    matched_han: Option<&str>,
    expanded_latin: Option<&str>,
    source_url: Option<&str>,
    payload: &Value,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO scholar_external_enrich_state
            (scholar_id, source_kind, status, matched_han, expanded_latin, source_url, payload, fetched_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         ON CONFLICT (scholar_id, source_kind) DO UPDATE
         SET status = EXCLUDED.status,
             matched_han = EXCLUDED.matched_han,
             expanded_latin = EXCLUDED.expanded_latin,
             source_url = EXCLUDED.source_url,
             payload = EXCLUDED.payload,
             fetched_at = now()",
    )
    .bind(scholar_id)
    .bind(source.as_str())
    .bind(status)
    .bind(matched_han)
    .bind(expanded_latin)
    .bind(source_url)
    .bind(payload)
    .execute(pool)
    .await
    .map_err(db)?;
    Ok(())
}

fn maybe_log_progress(
    source: EnrichSource,
    done: usize,
    total: usize,
    stats: &SourceEnrichStats,
    quiet: bool,
) {
    if !quiet && done > 0 && (done.is_multiple_of(PROGRESS_INTERVAL) || done == total) {
        eprintln!(
            "[enrich:{}] 进度 {done}/{total} | 中文提升={} 缩写展开={} 无匹配={} 冲突跳过={} 错误={}",
            source.as_str(),
            stats.promoted_han,
            stats.expanded_initial_latin,
            stats.no_match,
            stats.ambiguous,
            stats.errors,
        );
    }
}

async fn run_openalex_source(
    pool: &PgPool,
    client: &Client,
    opts: &EnrichOptions,
    promoted_in_run: &mut HashSet<i64>,
    summary: &mut EnrichSummary,
) -> Result<()> {
    let excluded: Vec<i64> = promoted_in_run.iter().copied().collect();
    let all_ids = query_candidate_ids(pool, opts, EnrichSource::OpenAlex, &excluded).await?;
    let total = all_ids.len();
    if total == 0 {
        return Ok(());
    }
    let oa_api_key = std::env::var("OPENALEX_API_KEY")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let mut processed = 0usize;
    for id_chunk in all_ids.chunks(OPENALEX_BATCH_SIZE) {
        if super::runner::shutdown_requested() {
            break;
        }
        let scholars: Vec<CandidateScholar> = load_candidate_batch(pool, id_chunk, opts.initial_only)
            .await?
            .into_iter()
            .filter(|s| !s.openalex_ids.is_empty())
            .collect();
        if scholars.is_empty() {
            continue;
        }

        // 收集本批学者的全部活跃 OpenAlex ID（不截断），按 50 ID/请求分片拉取并聚合后再对每位学者决策。
        let mut distinct_oa_ids: Vec<String> = Vec::new();
        for s in &scholars {
            for aid in &s.openalex_ids {
                if !distinct_oa_ids.contains(aid) {
                    distinct_oa_ids.push(aid.clone());
                }
            }
        }

        let mut parsed_entries: HashMap<String, OpenAlexAuthorEntry> =
            HashMap::with_capacity(distinct_oa_ids.len());
        let mut failed_oa_ids: HashMap<String, String> = HashMap::new();

        for oa_slice in distinct_oa_ids.chunks(OPENALEX_BATCH_SIZE) {
            let filter_val = format!("openalex_id:{}", oa_slice.join("|"));
            let outcome = send_with_retry(|| {
                let mut url = Url::parse(OPENALEX_AUTHORS_URL).expect("valid OpenAlex authors URL");
                url.query_pairs_mut()
                    .append_pair("filter", &filter_val)
                    .append_pair("per-page", "50")
                    .append_pair("select", "id,display_name,display_name_alternatives,orcid");
                if let Some(key) = &oa_api_key {
                    // 仅在出站请求附加密钥，绝不写入日志、错误或数据库状态。
                    url.query_pairs_mut().append_pair("api_key", key);
                }
                client
                    .get(url)
                    .header(header::ACCEPT, "application/json")
            })
            .await;

            let sub_err: Option<String> = match outcome {
                HttpOutcome::Json(root) => match parse_openalex_authors_json(&root) {
                    Ok(map) => {
                        parsed_entries.extend(map);
                        None
                    }
                    Err(msg) => Some(msg.to_owned()),
                },
                // 批量端点返回 404/410 属于端点异常而非单个作者不存在，必须记为 error 以便后续自动重试。
                HttpOutcome::NotFound(code) => Some(format!("http_status_{code}")),
                HttpOutcome::Failed(err_msg) => Some(err_msg),
            };
            if let Some(err_msg) = sub_err {
                for aid in oa_slice {
                    failed_oa_ids.insert(aid.clone(), err_msg.clone());
                }
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }

        for scholar in scholars {
            summary.openalex.candidates_scanned += 1;
            processed += 1;

            if let Some(err_msg) = scholar
                .openalex_ids
                .iter()
                .find_map(|aid| failed_oa_ids.get(aid))
            {
                summary.openalex.errors += 1;
                if opts.apply {
                    save_enrich_state(
                        pool,
                        scholar.id,
                        EnrichSource::OpenAlex,
                        "error",
                        None,
                        None,
                        None,
                        &json!({"error": err_msg, "openalex_ids": scholar.openalex_ids}),
                    )
                    .await?;
                }
                maybe_log_progress(
                    EnrichSource::OpenAlex,
                    processed,
                    total,
                    &summary.openalex,
                    opts.newest_first,
                );
                continue;
            }

            let (decision, combined_names, primary_url) = evaluate_openalex_scholar(
                &scholar.name,
                &scholar.aliases,
                &scholar.confirmed_han_names,
                scholar.orcid.as_deref(),
                &scholar.openalex_ids,
                &parsed_entries,
            );
            match decision {
                HanDecision::Promoted {
                    han_simplified,
                    variants,
                    source_url,
                } => {
                    let payload = json!({
                        "openalex_ids": scholar.openalex_ids,
                        "alternatives": combined_names,
                        "variants": variants,
                    });
                    if opts.apply {
                        match promote_scholar_name_tx(
                            pool,
                            scholar.id,
                            &han_simplified,
                            &variants,
                            "OpenAlex 作者权威档案中文名富化",
                            json!({
                                "source": "openalex",
                                "source_url": source_url,
                                "variants": variants,
                            }),
                        )
                        .await?
                        {
                            Some(enq) => {
                                promoted_in_run.insert(scholar.id);
                                summary.openalex.promoted_han += 1;
                                summary.openalex.buckets_enqueued += enq;
                                if summary.sample_promotions.len() < SAMPLE_CAP {
                                    summary.sample_promotions.push(format!(
                                        "[openalex] {} -> {han_simplified} ({source_url})",
                                        scholar.name
                                    ));
                                }
                                save_enrich_state(
                                    pool,
                                    scholar.id,
                                    EnrichSource::OpenAlex,
                                    "promoted",
                                    Some(&han_simplified),
                                    None,
                                    Some(&source_url),
                                    &payload,
                                )
                                .await?;
                            }
                            None => {
                                summary.openalex.ambiguous += 1;
                                save_enrich_state(
                                    pool,
                                    scholar.id,
                                    EnrichSource::OpenAlex,
                                    "ambiguous",
                                    None,
                                    None,
                                    Some(&source_url),
                                    &json!({"reason": "tx_guard_skipped", "openalex_ids": scholar.openalex_ids}),
                                )
                                .await?;
                            }
                        }
                    } else {
                        promoted_in_run.insert(scholar.id);
                        summary.openalex.promoted_han += 1;
                        if summary.sample_promotions.len() < SAMPLE_CAP {
                            summary.sample_promotions.push(format!(
                                "[openalex] {} -> {han_simplified} ({source_url})",
                                scholar.name
                            ));
                        }
                    }
                }
                HanDecision::NoMatch => {
                    summary.openalex.no_match += 1;
                    if opts.apply {
                        save_enrich_state(
                            pool,
                            scholar.id,
                            EnrichSource::OpenAlex,
                            "no_match",
                            None,
                            None,
                            (!primary_url.is_empty()).then_some(primary_url.as_str()),
                            &json!({"openalex_ids": scholar.openalex_ids}),
                        )
                        .await?;
                    }
                }
                HanDecision::Ambiguous { reason } => {
                    summary.openalex.ambiguous += 1;
                    if summary.sample_ambiguous.len() < SAMPLE_CAP {
                        summary.sample_ambiguous.push(format!(
                            "[openalex] {}:{} ({reason})",
                            scholar.id, scholar.name
                        ));
                    }
                    if opts.apply {
                        save_enrich_state(
                            pool,
                            scholar.id,
                            EnrichSource::OpenAlex,
                            "ambiguous",
                            None,
                            None,
                            (!primary_url.is_empty()).then_some(primary_url.as_str()),
                            &json!({
                                "reason": reason,
                                "openalex_ids": scholar.openalex_ids,
                                "alternatives": combined_names,
                            }),
                        )
                        .await?;
                    }
                }
            }
            maybe_log_progress(
                EnrichSource::OpenAlex,
                processed,
                total,
                &summary.openalex,
                opts.newest_first,
            );
        }
    }
    Ok(())
}

async fn run_wikidata_source(
    pool: &PgPool,
    client: &Client,
    opts: &EnrichOptions,
    promoted_in_run: &mut HashSet<i64>,
    summary: &mut EnrichSummary,
) -> Result<()> {
    let excluded: Vec<i64> = promoted_in_run.iter().copied().collect();
    let all_ids = query_candidate_ids(pool, opts, EnrichSource::Wikidata, &excluded).await?;
    let total = all_ids.len();
    if total == 0 {
        return Ok(());
    }

    let mut processed = 0usize;
    for id_chunk in all_ids.chunks(WIKIDATA_BATCH_SIZE) {
        if super::runner::shutdown_requested() {
            break;
        }
        let scholars = load_candidate_batch(pool, id_chunk, opts.initial_only).await?;
        let mut orcids = Vec::new();
        let mut oas = Vec::new();
        for s in &scholars {
            if let Some(o) = &s.orcid
                && !orcids.contains(o)
            {
                orcids.push(o.clone());
            }
            for a in &s.openalex_ids {
                if !oas.contains(a) {
                    oas.push(a.clone());
                }
            }
        }
        let Some(sparql) = build_wikidata_sparql_query(&orcids, &oas) else {
            continue;
        };
        let form_body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("query", &sparql)
            .finish();

        let outcome = send_with_retry(|| {
            client
                .post(WIKIDATA_SPARQL_URL)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .header(header::ACCEPT, "application/sparql-results+json")
                .body(form_body.clone())
        })
        .await;

        let batch_result: std::result::Result<WikidataBatchHits, String> = match outcome {
            HttpOutcome::Json(root) => parse_wikidata_sparql_json(&root).map_err(str::to_owned),
            // 批量 SPARQL 端点返回 404/410 同样视为端点错误而非 no_match。
            HttpOutcome::NotFound(code) => Err(format!("http_status_{code}")),
            HttpOutcome::Failed(err_msg) => Err(err_msg),
        };

        match batch_result {
            Ok(batch_hits) => {
                for scholar in scholars {
                    summary.wikidata.candidates_scanned += 1;
                    processed += 1;

                    let mut hits: Vec<WikidataLabelHit> = Vec::new();
                    if let Some(o) = &scholar.orcid
                        && let Some(h) = batch_hits.by_orcid.get(o)
                    {
                        hits.extend(h.iter().cloned());
                    }
                    for a in &scholar.openalex_ids {
                        if let Some(h) = batch_hits.by_openalex.get(a) {
                            hits.extend(h.iter().cloned());
                        }
                    }
                    hits.sort_by(|a, b| {
                        (a.lang_rank, &a.item_url, &a.label)
                            .cmp(&(b.lang_rank, &b.item_url, &b.label))
                    });
                    hits.dedup_by(|a, b| {
                        a.item_url == b.item_url && a.lang == b.lang && a.label == b.label
                    });

                    if hits.is_empty() {
                        summary.wikidata.no_match += 1;
                        if opts.apply {
                            save_enrich_state(
                                pool,
                                scholar.id,
                                EnrichSource::Wikidata,
                                "no_match",
                                None,
                                None,
                                None,
                                &json!({"orcid": scholar.orcid, "openalex_ids": scholar.openalex_ids}),
                            )
                            .await?;
                        }
                        maybe_log_progress(
                            EnrichSource::Wikidata,
                            processed,
                            total,
                            &summary.wikidata,
                            opts.newest_first,
                        );
                        continue;
                    }

                    let sourced_labels: Vec<(String, String)> = hits
                        .iter()
                        .map(|h| (h.label.clone(), h.item_url.clone()))
                        .collect();
                    let fallback_url = hits[0].item_url.clone();
                    let decision = evaluate_sourced_han_candidates(
                        &scholar.name,
                        &scholar.aliases,
                        &scholar.confirmed_han_names,
                        &sourced_labels,
                        &fallback_url,
                    );
                    let items_summary: BTreeMap<String, Vec<String>> =
                        hits.iter().fold(BTreeMap::new(), |mut acc, h| {
                            acc.entry(h.item_url.clone())
                                .or_default()
                                .push(format!("{}:{}", h.lang, h.label));
                            acc
                        });
                    match decision {
                        HanDecision::Promoted {
                            han_simplified,
                            variants,
                            source_url,
                        } => {
                            let payload = json!({
                                "items": items_summary,
                                "variants": variants,
                            });
                            if opts.apply {
                                match promote_scholar_name_tx(
                                    pool,
                                    scholar.id,
                                    &han_simplified,
                                    &variants,
                                    "Wikidata 权威实体中文名富化",
                                    json!({
                                        "source": "wikidata",
                                        "source_url": source_url,
                                        "variants": variants,
                                    }),
                                )
                                .await?
                                {
                                    Some(enq) => {
                                        promoted_in_run.insert(scholar.id);
                                        summary.wikidata.promoted_han += 1;
                                        summary.wikidata.buckets_enqueued += enq;
                                        if summary.sample_promotions.len() < SAMPLE_CAP {
                                            summary.sample_promotions.push(format!(
                                                "[wikidata] {} -> {han_simplified} ({source_url})",
                                                scholar.name
                                            ));
                                        }
                                        save_enrich_state(
                                            pool,
                                            scholar.id,
                                            EnrichSource::Wikidata,
                                            "promoted",
                                            Some(&han_simplified),
                                            None,
                                            Some(&source_url),
                                            &payload,
                                        )
                                        .await?;
                                    }
                                    None => {
                                        summary.wikidata.ambiguous += 1;
                                        save_enrich_state(
                                            pool,
                                            scholar.id,
                                            EnrichSource::Wikidata,
                                            "ambiguous",
                                            None,
                                            None,
                                            Some(&source_url),
                                            &json!({"reason": "tx_guard_skipped", "items": items_summary}),
                                        )
                                        .await?;
                                    }
                                }
                            } else {
                                promoted_in_run.insert(scholar.id);
                                summary.wikidata.promoted_han += 1;
                                if summary.sample_promotions.len() < SAMPLE_CAP {
                                    summary.sample_promotions.push(format!(
                                        "[wikidata] {} -> {han_simplified} ({source_url})",
                                        scholar.name
                                    ));
                                }
                            }
                        }
                        HanDecision::NoMatch => {
                            summary.wikidata.no_match += 1;
                            if opts.apply {
                                save_enrich_state(
                                    pool,
                                    scholar.id,
                                    EnrichSource::Wikidata,
                                    "no_match",
                                    None,
                                    None,
                                    (!fallback_url.is_empty()).then_some(fallback_url.as_str()),
                                    &json!({"items": items_summary}),
                                )
                                .await?;
                            }
                        }
                        HanDecision::Ambiguous { reason } => {
                            summary.wikidata.ambiguous += 1;
                            if summary.sample_ambiguous.len() < SAMPLE_CAP {
                                summary.sample_ambiguous.push(format!(
                                    "[wikidata] {}:{} ({reason})",
                                    scholar.id, scholar.name
                                ));
                            }
                            if opts.apply {
                                save_enrich_state(
                                    pool,
                                    scholar.id,
                                    EnrichSource::Wikidata,
                                    "ambiguous",
                                    None,
                                    None,
                                    (!fallback_url.is_empty()).then_some(fallback_url.as_str()),
                                    &json!({"reason": reason, "items": items_summary}),
                                )
                                .await?;
                            }
                        }
                    }
                    maybe_log_progress(
                        EnrichSource::Wikidata,
                        processed,
                        total,
                        &summary.wikidata,
                        opts.newest_first,
                    );
                }
            }
            Err(err_msg) => {
                for scholar in scholars {
                    summary.wikidata.candidates_scanned += 1;
                    summary.wikidata.errors += 1;
                    processed += 1;
                    if opts.apply {
                        save_enrich_state(
                            pool,
                            scholar.id,
                            EnrichSource::Wikidata,
                            "error",
                            None,
                            None,
                            None,
                            &json!({"error": err_msg}),
                        )
                        .await?;
                    }
                    maybe_log_progress(
                        EnrichSource::Wikidata,
                        processed,
                        total,
                        &summary.wikidata,
                        opts.newest_first,
                    );
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    Ok(())
}

enum OrcidItemResult {
    Fetched {
        scholar: CandidateScholar,
        orcid: String,
        extract: OrcidPersonExtract,
    },
    NotFound {
        scholar: CandidateScholar,
        orcid: String,
        code: u16,
    },
    Failed {
        scholar: CandidateScholar,
        orcid: String,
        error: String,
    },
    Shutdown,
}

async fn run_orcid_source(
    pool: &PgPool,
    client: &Client,
    opts: &EnrichOptions,
    promoted_in_run: &mut HashSet<i64>,
    summary: &mut EnrichSummary,
) -> Result<()> {
    let excluded: Vec<i64> = promoted_in_run.iter().copied().collect();
    let all_ids = query_candidate_ids(pool, opts, EnrichSource::Orcid, &excluded).await?;
    let total = all_ids.len();
    if total == 0 {
        return Ok(());
    }

    let concurrency = opts.concurrency.clamp(1, 16);
    let sem = Arc::new(Semaphore::new(concurrency));
    let mut interval = tokio::time::interval(Duration::from_millis(ORCID_PACER_INTERVAL_MS));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let pacer = Arc::new(Mutex::new(interval));
    let rate_limit_hits = Arc::new(AtomicUsize::new(0));
    let mut processed = 0usize;

    for id_chunk in all_ids.chunks(200) {
        if super::runner::shutdown_requested()
            || rate_limit_hits.load(Ordering::Acquire) >= ORCID_RATE_LIMIT_CIRCUIT_BREAKER
        {
            break;
        }
        let scholars = load_candidate_batch(pool, id_chunk, opts.initial_only).await?;
        let mut join_set = tokio::task::JoinSet::new();
        for scholar in scholars {
            let Some(orcid) = scholar.orcid.clone() else {
                continue;
            };
            let sem = sem.clone();
            let pacer = pacer.clone();
            let client = client.clone();
            let rate_limit_hits = rate_limit_hits.clone();
            join_set.spawn(async move {
                let _permit = sem.acquire_owned().await.expect("semaphore open");
                if super::runner::shutdown_requested()
                    || rate_limit_hits.load(Ordering::Acquire) >= ORCID_RATE_LIMIT_CIRCUIT_BREAKER
                {
                    return OrcidItemResult::Shutdown;
                }
                // 共享节拍器平滑错峰发车，杜绝多并发 worker 同步脉冲打满 ORCID 公共网关
                pacer.lock().await.tick().await;
                if super::runner::shutdown_requested()
                    || rate_limit_hits.load(Ordering::Acquire) >= ORCID_RATE_LIMIT_CIRCUIT_BREAKER
                {
                    return OrcidItemResult::Shutdown;
                }
                let url = format!("{ORCID_API_BASE}/{orcid}/person");
                match send_with_retry(|| client.get(&url).header(header::ACCEPT, "application/json"))
                    .await
                {
                    HttpOutcome::Json(root) => {
                        if !root.is_object() {
                            return OrcidItemResult::Failed {
                                scholar,
                                orcid,
                                error: "malformed_orcid_json_not_object".into(),
                            };
                        }
                        let extract = parse_orcid_person_json(&root);
                        OrcidItemResult::Fetched {
                            scholar,
                            orcid,
                            extract,
                        }
                    }
                    HttpOutcome::NotFound(code) => OrcidItemResult::NotFound {
                        scholar,
                        orcid,
                        code,
                    },
                    HttpOutcome::Failed(error) => {
                        if error == "http_status_429" {
                            rate_limit_hits.fetch_add(1, Ordering::AcqRel);
                        }
                        OrcidItemResult::Failed {
                            scholar,
                            orcid,
                            error,
                        }
                    }
                }
            });
        }

        while let Some(joined) = join_set.join_next().await {
            let item = joined
                .map_err(|_| share_core::AppError::Internal("ORCID 并发富化任务异常中断".into()))?;
            if matches!(item, OrcidItemResult::Shutdown) {
                continue;
            }
            summary.orcid.candidates_scanned += 1;
            processed += 1;

            match item {
                OrcidItemResult::Shutdown => unreachable!(),
                OrcidItemResult::Fetched {
                    scholar,
                    orcid,
                    extract,
                } => {
                    let decision = evaluate_orcid_person(
                        &scholar.name,
                        &scholar.aliases,
                        &scholar.confirmed_han_names,
                        &orcid,
                        &extract,
                    );
                    let default_url = format!("https://orcid.org/{orcid}");
                    match decision {
                        OrcidDecision::PromotedHan {
                            han_simplified,
                            variants,
                            source_url,
                        } => {
                            let payload = json!({
                                "orcid": orcid,
                                "credit_name": extract.credit_name,
                                "given_names": extract.given_names,
                                "family_name": extract.family_name,
                                "other_names": extract.other_names,
                                "researcher_urls": extract.researcher_urls,
                                "variants": variants,
                            });
                            if opts.apply {
                                match promote_scholar_name_tx(
                                    pool,
                                    scholar.id,
                                    &han_simplified,
                                    &variants,
                                    "ORCID 公开档案中文名富化",
                                    json!({
                                        "source": "orcid",
                                        "source_url": source_url,
                                        "variants": variants,
                                    }),
                                )
                                .await?
                                {
                                    Some(enq) => {
                                        promoted_in_run.insert(scholar.id);
                                        summary.orcid.promoted_han += 1;
                                        summary.orcid.buckets_enqueued += enq;
                                        if summary.sample_promotions.len() < SAMPLE_CAP {
                                            summary.sample_promotions.push(format!(
                                                "[orcid] {} -> {han_simplified} ({source_url})",
                                                scholar.name
                                            ));
                                        }
                                        save_enrich_state(
                                            pool,
                                            scholar.id,
                                            EnrichSource::Orcid,
                                            "promoted",
                                            Some(&han_simplified),
                                            None,
                                            Some(&source_url),
                                            &payload,
                                        )
                                        .await?;
                                    }
                                    None => {
                                        summary.orcid.ambiguous += 1;
                                        save_enrich_state(
                                            pool,
                                            scholar.id,
                                            EnrichSource::Orcid,
                                            "ambiguous",
                                            None,
                                            None,
                                            Some(&source_url),
                                            &json!({
                                                "reason": "tx_guard_skipped",
                                                "researcher_urls": extract.researcher_urls,
                                            }),
                                        )
                                        .await?;
                                    }
                                }
                            } else {
                                promoted_in_run.insert(scholar.id);
                                summary.orcid.promoted_han += 1;
                                if summary.sample_promotions.len() < SAMPLE_CAP {
                                    summary.sample_promotions.push(format!(
                                        "[orcid] {} -> {han_simplified} ({source_url})",
                                        scholar.name
                                    ));
                                }
                            }
                        }
                        OrcidDecision::ExpandedInitialLatin {
                            expanded_latin,
                            source_url,
                        } => {
                            let payload = json!({
                                "orcid": orcid,
                                "expanded_latin": expanded_latin,
                                "credit_name": extract.credit_name,
                                "given_names": extract.given_names,
                                "family_name": extract.family_name,
                                "other_names": extract.other_names,
                                "researcher_urls": extract.researcher_urls,
                            });
                            if opts.apply {
                                match promote_initial_to_full_latin_tx(
                                    pool,
                                    scholar.id,
                                    &expanded_latin,
                                    "ORCID 公开档案缩写全名展开",
                                    json!({
                                        "source": "orcid",
                                        "source_url": source_url,
                                        "expanded_latin": expanded_latin,
                                    }),
                                )
                                .await?
                                {
                                    Some(enq) => {
                                        promoted_in_run.insert(scholar.id);
                                        summary.orcid.expanded_initial_latin += 1;
                                        summary.orcid.buckets_enqueued += enq;
                                        if summary.sample_latin_expansions.len() < SAMPLE_CAP {
                                            summary.sample_latin_expansions.push(format!(
                                                "[orcid] {} -> {expanded_latin} ({source_url})",
                                                scholar.name
                                            ));
                                        }
                                        save_enrich_state(
                                            pool,
                                            scholar.id,
                                            EnrichSource::Orcid,
                                            "alias_added",
                                            None,
                                            Some(&expanded_latin),
                                            Some(&source_url),
                                            &payload,
                                        )
                                        .await?;
                                    }
                                    None => {
                                        summary.orcid.ambiguous += 1;
                                        save_enrich_state(
                                            pool,
                                            scholar.id,
                                            EnrichSource::Orcid,
                                            "ambiguous",
                                            None,
                                            None,
                                            Some(&source_url),
                                            &json!({
                                                "reason": "tx_guard_skipped",
                                                "researcher_urls": extract.researcher_urls,
                                            }),
                                        )
                                        .await?;
                                    }
                                }
                            } else {
                                promoted_in_run.insert(scholar.id);
                                summary.orcid.expanded_initial_latin += 1;
                                if summary.sample_latin_expansions.len() < SAMPLE_CAP {
                                    summary.sample_latin_expansions.push(format!(
                                        "[orcid] {} -> {expanded_latin} ({source_url})",
                                        scholar.name
                                    ));
                                }
                            }
                        }
                        OrcidDecision::NoMatch => {
                            summary.orcid.no_match += 1;
                            if opts.apply {
                                save_enrich_state(
                                    pool,
                                    scholar.id,
                                    EnrichSource::Orcid,
                                    "no_match",
                                    None,
                                    None,
                                    Some(&default_url),
                                    &json!({
                                        "orcid": orcid,
                                        "researcher_urls": extract.researcher_urls,
                                    }),
                                )
                                .await?;
                            }
                        }
                        OrcidDecision::Ambiguous { reason } => {
                            summary.orcid.ambiguous += 1;
                            if summary.sample_ambiguous.len() < SAMPLE_CAP {
                                summary.sample_ambiguous.push(format!(
                                    "[orcid] {}:{} ({reason})",
                                    scholar.id, scholar.name
                                ));
                            }
                            if opts.apply {
                                save_enrich_state(
                                    pool,
                                    scholar.id,
                                    EnrichSource::Orcid,
                                    "ambiguous",
                                    None,
                                    None,
                                    Some(&default_url),
                                    &json!({
                                        "reason": reason,
                                        "orcid": orcid,
                                        "researcher_urls": extract.researcher_urls,
                                    }),
                                )
                                .await?;
                            }
                        }
                    }
                }
                OrcidItemResult::NotFound {
                    scholar,
                    orcid,
                    code,
                } => {
                    summary.orcid.no_match += 1;
                    if opts.apply {
                        let url = format!("https://orcid.org/{orcid}");
                        save_enrich_state(
                            pool,
                            scholar.id,
                            EnrichSource::Orcid,
                            "no_match",
                            None,
                            None,
                            Some(&url),
                            &json!({"orcid": orcid, "http_status": code}),
                        )
                        .await?;
                    }
                }
                OrcidItemResult::Failed {
                    scholar,
                    orcid,
                    error,
                } => {
                    summary.orcid.errors += 1;
                    // 429 属于临时限流：触发熔断并保留未落盘状态，待下轮冷却后自动重试，不污染断点表。
                    if opts.apply && error != "http_status_429" {
                        let url = format!("https://orcid.org/{orcid}");
                        save_enrich_state(
                            pool,
                            scholar.id,
                            EnrichSource::Orcid,
                            "error",
                            None,
                            None,
                            Some(&url),
                            &json!({"orcid": orcid, "error": error}),
                        )
                        .await?;
                    }
                }
            }
            maybe_log_progress(
                EnrichSource::Orcid,
                processed,
                total,
                &summary.orcid,
                opts.newest_first,
            );
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BackgroundEnrichConfig {
    batch_limit: usize,
    orcid_limit: usize,
    concurrency: usize,
    min_works: i64,
}

fn parse_background_enrich_config(
    batch_limit_raw: Option<&str>,
    concurrency_raw: Option<&str>,
    min_works_raw: Option<&str>,
) -> BackgroundEnrichConfig {
    let batch_limit = batch_limit_raw
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(200)
        .clamp(10, 2000);
    let orcid_limit = (batch_limit / 4).clamp(10, 50);
    let concurrency = concurrency_raw
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(2)
        .clamp(1, 8);
    let min_works = min_works_raw
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(1)
        .clamp(0, 100);
    BackgroundEnrichConfig {
        batch_limit,
        orcid_limit,
        concurrency,
        min_works,
    }
}

/// 供 `share-collector` 常驻协程周期调用的增量外部三源姓名富化 tick：
/// - 优先从最新入库学者（`s.id DESC`）按小批次扫描未查过的非纯中文学者，零重复请求；
/// - 使用库级非阻塞咨询锁保证多副本不重复并发；
/// - 依次执行：① 纯缩写学者 ORCID 展开；② OpenAlex + Wikidata 批量富化；③ ORCID 增量中文名富化；
/// - 返回本轮累计扫描人次（0 表示当前队列已空，调用方转入长周期休眠）。
pub async fn run_external_name_enrichment_tick(pool: &PgPool) -> Result<usize> {
    if super::runner::shutdown_requested() {
        return Ok(0);
    }

    let mut lock_conn = pool.acquire().await.map_err(db)?;
    let locked: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_lock(hashtextextended('share_ext_name_enrich:' || current_schema(), 0))",
    )
    .fetch_one(&mut *lock_conn)
    .await
    .map_err(db)?;
    if !locked {
        return Ok(0);
    }

    let cfg = parse_background_enrich_config(
        std::env::var("EXTERNAL_ENRICH_BATCH_LIMIT").ok().as_deref(),
        std::env::var("EXTERNAL_ENRICH_CONCURRENCY").ok().as_deref(),
        std::env::var("EXTERNAL_ENRICH_MIN_WORKS").ok().as_deref(),
    );

    let tick_result: Result<usize> = async {
        let mut total_scanned = 0usize;
        let mut total_promoted = 0usize;
        let mut total_expanded = 0usize;
        let mut total_enqueued = 0u64;
        let mut total_errors = 0usize;

        // 1) 优先展开新入库/未处理的纯缩写学者（如 `Y. Ban` -> `Yong Ban`）
        if !super::runner::shutdown_requested() {
            let init_summary = run_enrich_external_names(
                pool,
                EnrichOptions {
                    apply: true,
                    org_ids: Vec::new(),
                    min_works: 1,
                    limit: Some(cfg.orcid_limit),
                    sources: vec![EnrichSource::Orcid],
                    initial_only: true,
                    concurrency: cfg.concurrency,
                    force: false,
                    newest_first: true,
                },
            )
            .await?;
            total_scanned += init_summary.orcid.candidates_scanned;
            total_promoted += init_summary.total_promoted_han;
            total_expanded += init_summary.total_expanded_initial_latin;
            total_enqueued += init_summary.total_buckets_enqueued;
            total_errors += init_summary.orcid.errors;
        }

        // 2) 批量查询 OpenAlex + Wikidata（每批 200 人仅需约 6 次 HTTP 请求）
        if !super::runner::shutdown_requested() {
            let batch_summary = run_enrich_external_names(
                pool,
                EnrichOptions {
                    apply: true,
                    org_ids: Vec::new(),
                    min_works: cfg.min_works,
                    limit: Some(cfg.batch_limit),
                    sources: vec![EnrichSource::OpenAlex, EnrichSource::Wikidata],
                    initial_only: false,
                    concurrency: cfg.concurrency,
                    force: false,
                    newest_first: true,
                },
            )
            .await?;
            total_scanned +=
                batch_summary.openalex.candidates_scanned + batch_summary.wikidata.candidates_scanned;
            total_promoted += batch_summary.total_promoted_han;
            total_expanded += batch_summary.total_expanded_initial_latin;
            total_enqueued += batch_summary.total_buckets_enqueued;
            total_errors += batch_summary.openalex.errors + batch_summary.wikidata.errors;
        }

        // 3) 温和节奏查询 ORCID 中文名（每轮上限 orcid_limit，若前面已触发 ORCID 429 熔断则本轮直接跳过）
        if !super::runner::shutdown_requested() && total_errors < ORCID_RATE_LIMIT_CIRCUIT_BREAKER {
            let orcid_summary = run_enrich_external_names(
                pool,
                EnrichOptions {
                    apply: true,
                    org_ids: Vec::new(),
                    min_works: cfg.min_works,
                    limit: Some(cfg.orcid_limit),
                    sources: vec![EnrichSource::Orcid],
                    initial_only: false,
                    concurrency: cfg.concurrency,
                    force: false,
                    newest_first: true,
                },
            )
            .await?;
            total_scanned += orcid_summary.orcid.candidates_scanned;
            total_promoted += orcid_summary.total_promoted_han;
            total_expanded += orcid_summary.total_expanded_initial_latin;
            total_enqueued += orcid_summary.total_buckets_enqueued;
            total_errors += orcid_summary.orcid.errors;
        }

        if total_scanned > 0 {
            tracing::info!(
                scanned = total_scanned,
                promoted_han = total_promoted,
                expanded_initial_latin = total_expanded,
                buckets_enqueued = total_enqueued,
                errors = total_errors,
                "外部三源姓名自动增量富化完成一轮"
            );
        }
        // 若触发 429 熔断，返回 0 让调用方进入长周期（默认 300s）退避冷却。
        if total_errors >= ORCID_RATE_LIMIT_CIRCUIT_BREAKER {
            tracing::warn!(
                errors = total_errors,
                "外部三源自动富化触发限流熔断，转入长周期冷却"
            );
            return Ok(0);
        }
        Ok(total_scanned)
    }
    .await;

    let _ = sqlx::query(
        "SELECT pg_advisory_unlock(hashtextextended('share_ext_name_enrich:' || current_schema(), 0))",
    )
    .execute(&mut *lock_conn)
    .await;

    tick_result
}

pub async fn run_enrich_external_names(
    pool: &PgPool,
    mut opts: EnrichOptions,
) -> Result<EnrichSummary> {
    opts.concurrency = opts.concurrency.clamp(1, 16);
    if opts.sources.is_empty() {
        opts.sources = EnrichOptions::default().sources;
    }

    let client = build_http_client()?;
    let mut summary = EnrichSummary {
        apply: opts.apply,
        org_ids: opts.org_ids.clone(),
        min_works: opts.min_works,
        limit: opts.limit,
        initial_only: opts.initial_only,
        concurrency: opts.concurrency,
        force: opts.force,
        sources: opts.sources.clone(),
        ..Default::default()
    };
    let mut promoted_in_run: HashSet<i64> = HashSet::new();

    for source in opts.sources.clone() {
        match source {
            EnrichSource::OpenAlex => {
                run_openalex_source(pool, &client, &opts, &mut promoted_in_run, &mut summary)
                    .await?;
            }
            EnrichSource::Wikidata => {
                run_wikidata_source(pool, &client, &opts, &mut promoted_in_run, &mut summary)
                    .await?;
            }
            EnrichSource::Orcid => {
                run_orcid_source(pool, &client, &opts, &mut promoted_in_run, &mut summary).await?;
            }
        }
    }

    summary.total_promoted_han =
        summary.openalex.promoted_han + summary.wikidata.promoted_han + summary.orcid.promoted_han;
    summary.total_expanded_initial_latin = summary.openalex.expanded_initial_latin
        + summary.wikidata.expanded_initial_latin
        + summary.orcid.expanded_initial_latin;
    summary.total_buckets_enqueued = summary.openalex.buckets_enqueued
        + summary.wikidata.buckets_enqueued
        + summary.orcid.buckets_enqueued;

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openalex_parser_extracts_simplified_preserves_traditional_and_rejects_ambiguity() {
        let payload = json!({
            "results": [
                {
                    "id": "https://openalex.org/A5023888391",
                    "orcid": "https://orcid.org/0000-0001-2345-6789",
                    "display_name": "Xiao-Jun Huang",
                    "display_name_alternatives": [
                        "Xiaojun Huang",
                        "黃曉軍",
                        "黄晓军",
                        "X. Huang"
                    ]
                },
                {
                    "id": "https://openalex.org/A5099999999",
                    "orcid": null,
                    "display_name": "Xiaojun Huang",
                    "display_name_alternatives": [
                        "黄晓军",
                        "黄小军"
                    ]
                }
            ]
        });

        let parsed = parse_openalex_authors_json(&payload).expect("valid openalex json");
        assert_eq!(parsed.len(), 2);

        // 非法/缺失 results 数组的批量响应必须返回 Err（写 status='error'），绝不误判为 no_match
        assert!(parse_openalex_authors_json(&json!({"error": "upstream gateway"})).is_err());
        assert!(parse_openalex_authors_json(&json!({"results": "not_an_array"})).is_err());

        let clean = &parsed["A5023888391"];
        assert_eq!(clean.orcid.as_deref(), Some("0000-0001-2345-6789"));
        assert_eq!(
            evaluate_han_candidates(
                "Xiaojun Huang",
                &["X. Huang".into()],
                &[],
                &clean.names,
                &clean.source_url,
            ),
            HanDecision::Promoted {
                han_simplified: "黄晓军".into(),
                variants: vec!["黃曉軍".into()],
                source_url: "https://openalex.org/A5023888391".into(),
            }
        );

        // 同一 OpenAlex 档案出现两个不同简体中文名 -> 严格拒绝提升并判 Ambiguous
        let ambig = &parsed["A5099999999"];
        assert!(matches!(
            evaluate_han_candidates("Xiaojun Huang", &[], &[], &ambig.names, &ambig.source_url),
            HanDecision::Ambiguous { .. }
        ));

        // 外部源中文名与库内已有已确认中文署名冲突 -> 严格拒绝提升
        assert!(matches!(
            evaluate_han_candidates(
                "Xiaojun Huang",
                &[],
                &["黄小军".into()],
                &clean.names,
                &clean.source_url,
            ),
            HanDecision::Ambiguous {
                reason: "conflicts_with_existing_db_names"
            }
        ));

        // 多 OpenAlex 档案聚合：首个档案纯拉丁名、第二个档案提供中文名时，精确记录实际提供中文名的第二个档案 URL；
        // 且校验库内学者 ORCID 与多个 OpenAlex 档案 ORCID 无跨人冲突。
        let multi_oa = parse_openalex_authors_json(&json!({
            "results": [
                {
                    "id": "https://openalex.org/A1000000001",
                    "orcid": null,
                    "display_name": "Xiaojun Huang",
                    "display_name_alternatives": ["X. Huang"]
                },
                {
                    "id": "https://openalex.org/A1000000002",
                    "orcid": "https://orcid.org/0000-0001-2345-6789",
                    "display_name": "Xiao-Jun Huang",
                    "display_name_alternatives": ["黄晓军"]
                },
                {
                    "id": "https://openalex.org/A1000000003",
                    "orcid": "https://orcid.org/0000-0009-9999-999X",
                    "display_name": "Xiaojun Huang",
                    "display_name_alternatives": ["黄晓军"]
                }
            ]
        }))
        .expect("valid multi oa");

        // 精确记录 A1000000002（而非排在前面但仅含拉丁名的 A1000000001）为 winning source_url
        let (dec_ok, _, win_url) = evaluate_openalex_scholar(
            "Xiaojun Huang",
            &[],
            &[],
            Some("0000-0001-2345-6789"),
            &["A1000000001".into(), "A1000000002".into()],
            &multi_oa,
        );
        assert_eq!(win_url, "https://openalex.org/A1000000002");
        assert_eq!(
            dec_ok,
            HanDecision::Promoted {
                han_simplified: "黄晓军".into(),
                variants: vec![],
                source_url: "https://openalex.org/A1000000002".into(),
            }
        );

        // 库内学者 ORCID 与 OpenAlex 档案 ORCID 不一致 -> Ambiguous 拒升
        let (dec_db_conflict, _, _) = evaluate_openalex_scholar(
            "Xiaojun Huang",
            &[],
            &[],
            Some("0000-0008-8888-8888"),
            &["A1000000002".into()],
            &multi_oa,
        );
        assert_eq!(
            dec_db_conflict,
            HanDecision::Ambiguous {
                reason: "openalex_orcid_conflicts_with_scholar"
            }
        );

        // 库内学者有主 ORCID，名下挂有多个 OpenAlex 映射时忽略 ORCID 冲突的次要映射，采信匹配主 ORCID 的档案
        let (dec_merged_ok, _, merged_url) = evaluate_openalex_scholar(
            "Xiaojun Huang",
            &[],
            &[],
            Some("0000-0001-2345-6789"),
            &["A1000000002".into(), "A1000000003".into()],
            &multi_oa,
        );
        assert_eq!(merged_url, "https://openalex.org/A1000000002");
        assert_eq!(
            dec_merged_ok,
            HanDecision::Promoted {
                han_simplified: "黄晓军".into(),
                variants: vec![],
                source_url: "https://openalex.org/A1000000002".into(),
            }
        );

        // 库内学者无 ORCID，但名下两个 OpenAlex 档案携带彼此冲突的 ORCID -> Ambiguous 拒升
        let (dec_oa_conflict, _, _) = evaluate_openalex_scholar(
            "Xiaojun Huang",
            &[],
            &[],
            None,
            &["A1000000002".into(), "A1000000003".into()],
            &multi_oa,
        );
        assert_eq!(
            dec_oa_conflict,
            HanDecision::Ambiguous {
                reason: "multiple_openalex_profiles_orcid_conflict"
            }
        );
    }

    #[test]
    fn wikidata_sparql_parser_prioritizes_zh_cn_and_maps_p496_and_p10283() {
        let sparql = build_wikidata_sparql_query(
            &["https://orcid.org/0000-0001-2345-6789".into()],
            &["https://openalex.org/A5023888391".into()],
        )
        .expect("sparql built");
        assert!(sparql.contains("wdt:P496"));
        assert!(sparql.contains("wdt:P10283"));
        assert!(sparql.contains("\"0000-0001-2345-6789\""));
        assert!(sparql.contains("\"A5023888391\""));

        let response = json!({
            "results": {
                "bindings": [
                    {
                        "item": { "type": "uri", "value": "http://www.wikidata.org/entity/Q12345" },
                        "orcid": { "type": "literal", "value": "0000-0001-2345-6789" },
                        "lang": { "type": "literal", "value": "zh-tw" },
                        "label": { "type": "literal", "value": "黃琪" }
                    },
                    {
                        "item": { "type": "uri", "value": "http://www.wikidata.org/entity/Q12345" },
                        "orcid": { "type": "literal", "value": "0000-0001-2345-6789" },
                        "oa": { "type": "literal", "value": "A5023888391" },
                        "lang": { "type": "literal", "value": "zh-cn" },
                        "label": { "type": "literal", "value": "黄琪" }
                    },
                    {
                        "item": { "type": "uri", "value": "http://www.wikidata.org/entity/Q12345" },
                        "oa": { "type": "literal", "value": "A5023888391" },
                        "lang": { "type": "literal", "value": "zh" },
                        "label": { "type": "literal", "value": "Qi Huang" }
                    }
                ]
            }
        });

        // 缺失 results.bindings 数组的非法 SPARQL 响应必须返回 Err（写 status='error'）
        assert!(parse_wikidata_sparql_json(&json!({"error": "timeout"})).is_err());
        assert!(parse_wikidata_sparql_json(&json!({"results": {}})).is_err());

        let hits = parse_wikidata_sparql_json(&response).expect("valid sparql json");
        let orcid_hits = &hits.by_orcid["0000-0001-2345-6789"];
        // zh-cn (rank 0) 排在 zh-tw (rank 3) 前，且实体 URI 升级为 https://
        assert_eq!(orcid_hits[0].lang, "zh-cn");
        assert_eq!(orcid_hits[0].label, "黄琪");
        assert_eq!(orcid_hits[0].item_url, "https://www.wikidata.org/entity/Q12345");
        assert_eq!(orcid_hits[1].lang, "zh-tw");
        assert_eq!(orcid_hits[1].label, "黃琪");

        let oa_hits = &hits.by_openalex["A5023888391"];
        assert_eq!(oa_hits.len(), 2);
        assert_eq!(oa_hits[0].lang, "zh-cn");

        // 若首个实体仅含英文回退标签而第二个实体提供中文标签，winning source_url 必须指向第二个实体
        let sourced_hits = vec![
            ("Qi Huang".to_owned(), "https://www.wikidata.org/entity/Q11111".to_owned()),
            ("黄琪".to_owned(), "https://www.wikidata.org/entity/Q12345".to_owned()),
            ("黃琪".to_owned(), "https://www.wikidata.org/entity/Q12345".to_owned()),
        ];
        assert_eq!(
            evaluate_sourced_han_candidates(
                "Qi Huang",
                &[],
                &[],
                &sourced_hits,
                "https://www.wikidata.org/entity/Q11111",
            ),
            HanDecision::Promoted {
                han_simplified: "黄琪".into(),
                variants: vec!["黃琪".into()],
                source_url: "https://www.wikidata.org/entity/Q12345".into(),
            }
        );
    }

    #[test]
    fn orcid_person_parser_handles_han_other_names_split_cjk_latin_expansion_and_conflicts() {
        // 1) other-names 中含中文名 + researcher-urls 提取
        let han_json = json!({
            "name": {
                "given-names": { "value": "Xiaofeng" },
                "family-name": { "value": "Wang" },
                "credit-name": null
            },
            "other-names": {
                "other-name": [
                    { "content": "Xiao-Feng Wang" },
                    { "content": "王晓锋; 王曉鋒" }
                ]
            },
            "researcher-urls": {
                "researcher-url": [
                    { "url": { "value": "https://faculty.tsinghua.edu.cn/wangxf" } },
                    { "url": { "value": "https://scholar.google.com/citations?user=xyz" } }
                ]
            }
        });
        let ext = parse_orcid_person_json(&han_json);
        assert_eq!(
            ext.researcher_urls,
            vec![
                "https://faculty.tsinghua.edu.cn/wangxf",
                "https://scholar.google.com/citations?user=xyz",
            ]
        );
        assert_eq!(
            evaluate_orcid_person("Xiaofeng Wang", &[], &[], "0000-0002-1111-2222", &ext),
            OrcidDecision::PromotedHan {
                han_simplified: "王晓锋".into(),
                variants: vec!["王曉鋒".into()],
                source_url: "https://orcid.org/0000-0002-1111-2222".into(),
            }
        );

        // 2) ORCID given-names="晓锋", family-name="王" 拆分填写中文不触发双字名伪冲突
        let split_cjk_json = json!({
            "name": {
                "given-names": { "value": "晓锋" },
                "family-name": { "value": "王" }
            },
            "other-names": { "other-name": [] },
            "researcher-urls": { "researcher-url": [] }
        });
        let split_ext = parse_orcid_person_json(&split_cjk_json);
        assert_eq!(
            evaluate_orcid_person(
                "Xiaofeng Wang",
                &[],
                &[],
                "0000-0002-1111-2222",
                &split_ext,
            ),
            OrcidDecision::PromotedHan {
                han_simplified: "王晓锋".into(),
                variants: vec![],
                source_url: "https://orcid.org/0000-0002-1111-2222".into(),
            }
        );

        // 3) 无汉字但主名为缩写 `Y. Ban` -> 展开为 `Yong Ban`
        let latin_expand_json = json!({
            "name": {
                "given-names": { "value": "Yong" },
                "family-name": { "value": "Ban" },
                "credit-name": { "value": "Y. Ban" }
            },
            "other-names": { "other-name": [] },
            "researcher-urls": {
                "researcher-url": [
                    { "url": { "value": "https://physics.pku.edu.cn/banyong" } }
                ]
            }
        });
        let latin_ext = parse_orcid_person_json(&latin_expand_json);
        assert_eq!(
            evaluate_orcid_person("Y. Ban", &[], &[], "0000-0003-0000-0001", &latin_ext),
            OrcidDecision::ExpandedInitialLatin {
                expanded_latin: "Yong Ban".into(),
                source_url: "https://orcid.org/0000-0003-0000-0001".into(),
            }
        );

        // 4) 冲突拦截：若已有同姓不同全名别名 `Yiming Ban` 或 ORCID 姓名与学者不兼容（如 `J. Wang` 对 `Yong Ban`），拒绝展开
        assert!(matches!(
            evaluate_orcid_person(
                "Y. Ban",
                &["Yiming Ban".into()],
                &[],
                "0000-0003-0000-0001",
                &latin_ext,
            ),
            OrcidDecision::Ambiguous { .. }
        ));
        assert!(matches!(
            evaluate_orcid_person("J. Wang", &[], &[], "0000-0003-0000-0001", &latin_ext),
            OrcidDecision::Ambiguous { .. }
        ));

        let swapped_orcid = OrcidPersonExtract {
            credit_name: None,
            given_names: Some("全".into()),
            family_name: Some("伟".into()),
            other_names: vec![],
            researcher_urls: vec![],
        };
        assert!(matches!(
            evaluate_orcid_person(
                "Wei Quan",
                &["Quan Wei".into()],
                &[],
                "0000-0003-2130-3046",
                &swapped_orcid,
            ),
            OrcidDecision::PromotedHan { ref han_simplified, .. } if han_simplified == "全伟"
        ));

        let parenthesized_orcid = OrcidPersonExtract {
            credit_name: Some("司鹏 (Si Peng)".into()),
            given_names: Some("Peng".into()),
            family_name: Some("Si".into()),
            other_names: vec![],
            researcher_urls: vec![],
        };
        assert!(matches!(
            evaluate_orcid_person(
                "Peng Si",
                &[],
                &[],
                "0000-0002-1901-9655",
                &parenthesized_orcid,
            ),
            OrcidDecision::PromotedHan { ref han_simplified, .. } if han_simplified == "司鹏"
        ));
    }

    #[test]
    fn cli_arg_parser_handles_defaults_flags_and_invalid_inputs() {
        let defaults = parse_enrich_args(Vec::<String>::new()).expect("defaults valid");
        assert!(!defaults.apply);
        assert!(defaults.org_ids.is_empty());
        assert_eq!(defaults.min_works, 3);
        assert_eq!(defaults.limit, None);
        assert_eq!(
            defaults.sources,
            vec![
                EnrichSource::OpenAlex,
                EnrichSource::Wikidata,
                EnrichSource::Orcid
            ]
        );
        assert!(!defaults.initial_only);
        assert_eq!(defaults.concurrency, 6);
        assert!(!defaults.force);

        let custom = parse_enrich_args(
            [
                "--org-ids",
                "1,2,3,2,5",
                "--min-works",
                "5",
                "--limit=250",
                "--sources",
                "orcid,openalex",
                "--initial-only",
                "--concurrency",
                "32",
                "--force",
                "--apply",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .expect("custom flags valid");
        assert!(custom.apply);
        assert_eq!(custom.org_ids, vec![1, 2, 3, 5]);
        assert_eq!(custom.min_works, 5);
        assert_eq!(custom.limit, Some(250));
        assert_eq!(
            custom.sources,
            vec![EnrichSource::Orcid, EnrichSource::OpenAlex]
        );
        assert!(custom.initial_only);
        assert_eq!(custom.concurrency, 16); // clamped 1..=16
        assert!(custom.force);

        assert!(parse_enrich_args(["--sources".into(), "dblp".into()]).is_err());
        assert!(parse_enrich_args(["--org-ids".into(), "0,-1".into()]).is_err());
        assert!(parse_enrich_args(["--limit".into(), "0".into()]).is_err());
        assert!(parse_enrich_args(["--unknown".into()]).is_err());
    }

    #[test]
    fn background_enrich_config_clamps_bounds_and_defaults() {
        let def = parse_background_enrich_config(None, None, None);
        assert_eq!(def.batch_limit, 200);
        assert_eq!(def.orcid_limit, 50);
        assert_eq!(def.concurrency, 2);
        assert_eq!(def.min_works, 1);

        let custom = parse_background_enrich_config(Some("80"), Some("99"), Some("0"));
        assert_eq!(custom.batch_limit, 80);
        assert_eq!(custom.orcid_limit, 20);
        assert_eq!(custom.concurrency, 8);
        assert_eq!(custom.min_works, 0);

        let tiny = parse_background_enrich_config(Some("1"), Some("0"), Some("-5"));
        assert_eq!(tiny.batch_limit, 10);
        assert_eq!(tiny.orcid_limit, 10);
        assert_eq!(tiny.concurrency, 1);
        assert_eq!(tiny.min_works, 0);
    }
}
