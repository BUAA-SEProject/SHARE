use crate::{
    collaboration_store::{db_error, invalid, real_scope, scope_name, valid_years},
    keyword_hygiene::{
        ABBREVIATIONS, ALIASES, canonicalize_keyword, format_display_label, is_noise_keyword,
    },
    projector::view_rebuilding,
    statistics::{Generation, StatisticsService, default_top, paper_type},
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{State, rejection::JsonRejection},
    http::header,
    response::IntoResponse,
    routing::post,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use share_core::{AppError, AppState};
use share_domain::{AchievementType, DataScope, outbox_events::PRIORITY_VISIBILITY_TIGHTEN};
use sqlx::{PgConnection, PgPool};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use uuid::Uuid;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/statistics/keyword-insights", post(query))
        .layer(Extension(Arc::new(StatisticsService::new(
            128,
            Duration::from_secs(300),
        ))))
}

#[derive(Default, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Sort {
    #[default]
    Total,
    Latest,
    Growth,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Query {
    #[serde(rename = "type", default = "paper_type")]
    kind: AchievementType,
    year_from: Option<i16>,
    year_to: Option<i16>,
    #[serde(default)]
    topic_ids: Vec<Uuid>,
    #[serde(default)]
    organization_ids: Vec<Uuid>,
    #[serde(default = "real_scope")]
    data_scope: DataScope,
    #[serde(default)]
    sort_by: Sort,
    #[serde(default = "default_top")]
    top_n: i64,
}

impl Query {
    fn normalize(&mut self) -> Result<(), AppError> {
        if !valid_years(self.year_from, self.year_to)
            || !(1..=50).contains(&self.top_n)
            || self.topic_ids.len() > 20
            || self.organization_ids.len() > 20
        {
            return Err(invalid("热词筛选范围无效"));
        }
        for ids in [&mut self.topic_ids, &mut self.organization_ids] {
            ids.sort_unstable();
            ids.dedup();
        }
        Ok(())
    }
    fn kind(&self) -> &'static str {
        match self.kind {
            AchievementType::Paper => "paper",
            AchievementType::Patent => "patent",
            AchievementType::Award => "award",
            AchievementType::Project => "project",
        }
    }
    fn scopes(&self) -> Vec<&'static str> {
        match self.data_scope {
            DataScope::Mixed => vec!["real", "simulated"],
            scope => vec![scope_name(scope)],
        }
    }
}

// 普通写入由下一版汇总吸收。下架投递必须在读取缓存之前检查。
pub(crate) async fn generation(pool: &PgPool, scope: &str) -> Result<Option<Generation>, AppError> {
    let (blocked, version, generated_at): (bool, Option<i64>, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as(
            "SELECT EXISTS (
                SELECT 1 FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id=d.outbox_event_id
                WHERE d.consumer_name='stats_projector' AND d.status<>'succeeded' AND e.priority=1 AND e.priority=$2
                  AND e.object_kind IN ('achievement','scholar') AND e.event_type <> 'SCHOLAR_MERGED'
             ) OR COALESCE(bool_or(status='rebuilding'),false),
             max(data_version) FILTER (WHERE status='ready'), max(generated_at)
             FROM stat_summary_meta WHERE summary_key='stats:'||$1",
        )
        .bind(scope)
        .bind(PRIORITY_VISIBILITY_TIGHTEN)
        .fetch_one(pool)
        .await
        .map_err(db_error)?;
    if blocked {
        return Err(view_rebuilding(pool).await);
    }
    Ok(version.zip(generated_at))
}

async fn query(
    State(state): State<AppState>,
    Extension(cache): Extension<Arc<StatisticsService>>,
    request: Result<Json<Query>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(mut q) = request.map_err(|_| invalid("热词查询参数无效"))?;
    q.normalize()?;
    let scope = scope_name(q.data_scope);
    let headers = [(header::CONTENT_TYPE, "application/json")];
    let version = generation(&state.pool, scope).await?;
    let slot = if let Some(v) = version {
        let key = serde_json::to_string(&q).map_err(|e| AppError::Internal(e.to_string()))?;
        let full_key = (key, v);
        if let Some(body) = cache.get_ready(&full_key).await {
            return Ok((headers, body));
        }
        let entry = cache.entry(full_key.clone()).await.lock_owned().await;
        if let Some(body) = entry.as_ref() {
            return Ok((headers, body.clone()));
        }
        Some((full_key, entry))
    } else {
        None
    };
    let response = load(&state.pool, &q, version.is_some()).await?;
    let body = Bytes::from(response.to_string());
    if let Some((key, mut slot)) = slot
        && generation(&state.pool, scope).await? == version
    {
        *slot = Some(body.clone());
        drop(slot);
        cache.publish_ready(&key, body.clone()).await;
    }
    Ok((headers, body))
}

pub(crate) async fn rising(pool: &PgPool, ready: bool) -> Result<Value, AppError> {
    let q = Query {
        kind: paper_type(),
        year_from: None,
        year_to: None,
        topic_ids: vec![],
        organization_ids: vec![],
        data_scope: real_scope(),
        sort_by: Sort::Growth,
        top_n: 8,
    };
    let mut result = load(pool, &q, ready).await?;
    let mut items = result["items"].take();
    for item in items.as_array_mut().unwrap() {
        item.as_object_mut().unwrap().retain(|k, _| {
            matches!(
                k.as_str(),
                "keyword"
                    | "display_label"
                    | "total_count"
                    | "latest_year"
                    | "latest_count"
                    | "yoy_growth"
                    | "trend_tag"
                    | "series"
            )
        });
        for point in item["series"].as_array_mut().unwrap() {
            point.as_object_mut().unwrap().remove("share");
        }
    }
    Ok(items)
}

#[derive(Default)]
struct Data {
    totals: BTreeMap<i32, (i64, i64)>,
    words: HashMap<String, Word>,
}
#[derive(Default)]
struct Word {
    terms: HashMap<String, i64>,
    counts: BTreeMap<i32, i64>,
    total: i64,
}

fn ratio(n: i64, d: i64) -> f64 {
    if d > 0 { n as f64 / d as f64 } else { 0.0 }
}
fn trend(n: i64, p: i64) -> (Option<f64>, &'static str) {
    if p == 0 {
        return (None, if n > 0 { "emerging" } else { "steady" });
    }
    let g = ratio(n - p, p);
    (
        Some(g),
        if g >= 0.35 {
            "surging"
        } else if g >= 0.10 {
            "rising"
        } else if g <= -0.15 {
            "cooling"
        } else {
            "steady"
        },
    )
}

impl Word {
    fn count(&self, y: i32) -> i64 {
        self.counts.get(&y).copied().unwrap_or(0)
    }
    fn score(&self, y: i32, sort: Sort) -> f64 {
        match sort {
            Sort::Total => self.total as f64,
            Sort::Latest => self.count(y) as f64,
            Sort::Growth => (self.count(y) as f64 + 5.0) / (self.count(y - 1) as f64 + 5.0),
        }
    }
}

impl Data {
    fn add(&mut self, year: i32, raw: String, n: i64) {
        let key = canonicalize_keyword(&raw);
        if is_noise_keyword(&key) {
            return;
        }
        let word = self.words.entry(key).or_default();
        word.total += n;
        *word.terms.entry(raw).or_default() += n;
        *word.counts.entry(year).or_default() += n;
    }
    fn years(&self, q: &Query) -> Vec<i32> {
        let start = q
            .year_from
            .map(i32::from)
            .or_else(|| self.totals.keys().next().copied());
        let end = q
            .year_to
            .map(i32::from)
            .or_else(|| self.totals.keys().next_back().copied());
        match (start, end) {
            (Some(a), Some(b)) => (a..=b).collect(),
            _ => vec![],
        }
    }
    fn total(&self) -> i64 {
        self.totals.values().map(|v| v.0).sum()
    }
    fn min_latest(&self) -> i64 {
        (self.total() / 1500).clamp(3, 80)
    }
    fn ranked(&self, q: &Query, year: i32) -> Vec<(&String, &Word)> {
        let min = if q.sort_by == Sort::Growth {
            self.min_latest()
        } else {
            0
        };
        let mut rows: Vec<_> = self
            .words
            .iter()
            .filter(|(_, w)| w.count(year) >= min)
            .collect();
        rows.sort_unstable_by(|(a, x), (b, y)| {
            y.score(year, q.sort_by)
                .total_cmp(&x.score(year, q.sort_by))
                .then_with(|| y.count(year).cmp(&x.count(year)))
                .then_with(|| a.cmp(b))
        });
        rows.truncate(q.top_n as usize);
        rows
    }
    fn response(&self, q: &Query, version: i64) -> Value {
        let years = self.years(q);
        let total = self.total();
        let covered = self.totals.values().map(|v| v.1).sum();
        let yearly = |y: &i32| self.totals.get(y).copied().unwrap_or_default();
        let totals: Vec<_> = years
            .iter()
            .map(|y| {
                let (n, c) = yearly(y);
                json!({"year":y,"total_achievements":n,"covered_achievements":c})
            })
            .collect();
        let latest = years.last().copied().unwrap_or_default();
        let prev = (years.len() > 1).then_some(latest - 1);
        let mut items = Vec::new();
        for (key, word) in self.ranked(q, latest) {
            let mut terms: Vec<_> = word.terms.keys().collect();
            terms.sort_unstable_by_key(|k| (std::cmp::Reverse(word.terms[*k]), *k));
            let n = word.count(latest);
            let p = prev.map_or(0, |y| word.count(y));
            let (growth, tag) = trend(n, p);
            let series: Vec<_> = years
                .iter()
                .map(|y| {
                    let count = word.count(*y);
                    json!({"year": y, "count": count, "share": ratio(count, yearly(y).0)})
                })
                .collect();
            let label = format_display_label(key);
            items.push(json!({
                "rank": items.len()+1, "keyword": terms[0], "display_label": label, "query_terms": terms,
                "total_count": word.total, "latest_year": latest, "latest_count": n, "prev_year": prev,
                "prev_count": p, "yoy_growth": growth, "latest_share": ratio(n, yearly(&latest).0),
                "trend_tag": tag, "series": series
            }));
        }
        json!({
            "type": q.kind, "data_scope": q.data_scope, "sort_by": q.sort_by, "years": years,
            "year_totals": totals, "total_achievements": total, "keyword_coverage": ratio(covered, total),
            "items": items, "data_version": version, "generated_at": Utc::now()
        })
    }
}

async fn load(pool: &PgPool, q: &Query, ready: bool) -> Result<Value, AppError> {
    let mut tx = pool
        .begin_with(
            "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
             SET LOCAL plan_cache_mode=force_custom_plan",
        )
        .await
        .map_err(db_error)?;
    let (version, rebuilding): (i64, bool) = sqlx::query_as(
        "SELECT COALESCE(max(data_version),1),COALESCE(bool_or(status='rebuilding'),false)
         FROM stat_summary_meta WHERE summary_key='stats:'||$1",
    )
    .bind(scope_name(q.data_scope))
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    if rebuilding {
        tx.rollback().await.map_err(db_error)?;
        return Err(view_rebuilding(pool).await);
    }
    let mut dimension = ("all", 0i64, String::new());
    if !q.organization_ids.is_empty() {
        let orgs: Vec<i64> = sqlx::query_scalar(
            "WITH RECURSIVE path AS (
             SELECT id,merged_into_id FROM organizations WHERE public_id=ANY($1)
             UNION ALL SELECT o.id,o.merged_into_id FROM organizations o JOIN path p ON o.id=p.merged_into_id
             ) SELECT id FROM path WHERE merged_into_id IS NULL"
        )
        .bind(&q.organization_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        if orgs.len() != q.organization_ids.len() {
            return Err(invalid("未知机构"));
        }
        dimension = ("org", orgs[0], String::new());
    }
    let mut fast = ready && q.organization_ids.len() + q.topic_ids.len() <= 1;
    if !q.topic_ids.is_empty() {
        let topics: Vec<(i64, String, bool)> = sqlx::query_as(
            "SELECT id,system_version,system='topic' AND parent_id IS NULL FROM topics WHERE active AND public_id=ANY($1)"
        )
        .bind(&q.topic_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        if topics.len() != q.topic_ids.len() {
            return Err(invalid("未知学科"));
        }
        fast &= topics[0].2;
        dimension = ("topic", topics[0].0, topics[0].1.clone());
    }
    if fast && dimension.0 != "all" {
        let missing: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM stat_keyword_dimension_totals)
                AND EXISTS (SELECT 1 FROM stat_yearly_totals)",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        fast = !missing;
    }
    let mut data = Data::default();
    if fast {
        data.projected(&mut tx, q, dimension)
            .await
            .map_err(db_error)?;
    } else {
        let ids: Option<Vec<i64>> = if q.organization_ids.is_empty() && q.topic_ids.is_empty() {
            None
        } else {
            Some(
                sqlx::query_scalar(include_str!("keyword_filtered_ids.sql"))
                    .bind(&q.organization_ids)
                    .bind(&q.topic_ids)
                    .bind(q.kind())
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db_error)?,
            )
        };
        let rows: Vec<(i32, Option<String>, i64, i64)> =
            sqlx::query_as(include_str!("keyword_exact.sql"))
                .bind(ids)
                .bind(q.scopes())
                .bind(q.kind())
                .bind(q.year_from.unwrap_or(1))
                .bind(q.year_to.unwrap_or(9999))
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
        for (year, word, n, c) in rows {
            if year == 0 {
                tx.rollback().await.map_err(db_error)?;
                return Err(view_rebuilding(pool).await);
            }
            if let Some(raw) = word {
                data.add(year, raw, n);
            } else {
                data.totals.insert(year, (n, c));
            }
        }
    }
    tx.commit().await.map_err(db_error)?;
    Ok(data.response(q, version))
}

impl Data {
    async fn projected(
        &mut self,
        db: &mut PgConnection,
        q: &Query,
        (dim, id, system): (&str, i64, String),
    ) -> Result<(), sqlx::Error> {
        let scopes = q.scopes();
        let lo = i32::from(q.year_from.unwrap_or(1));
        let hi = i32::from(q.year_to.unwrap_or(9999));
        let (table, filter) = match dim {
            "org" => ("stat_keyword_org_yearly", "organization_id=$5"),
            "topic" => (
                "stat_keyword_topic_yearly",
                "topic_id=$5 AND system_version=$6",
            ),
            _ => ("stat_keyword_yearly", "TRUE"),
        };
        let totals: Vec<(i32, i64, i64)> = sqlx::query_as(
            "SELECT stat_year::int,sum(year_total)::bigint,sum(covered_count)::bigint FROM (
             SELECT stat_year,year_total,covered_count FROM stat_yearly_totals
             WHERE $5='all' AND data_scope=ANY($1) AND achievement_type=$2 AND stat_year BETWEEN $3 AND $4
             UNION ALL
             SELECT stat_year,year_total,covered_count FROM stat_keyword_dimension_totals
             WHERE dimension=$5 AND dimension_id=$6 AND data_scope=ANY($1) AND achievement_type=$2
               AND stat_year BETWEEN $3 AND $4
             ) y GROUP BY stat_year"
        )
        .bind(&scopes)
        .bind(q.kind())
        .bind(lo)
        .bind(hi)
        .bind(dim)
        .bind(id)
        .fetch_all(&mut *db)
        .await?;
        for (y, n, c) in totals {
            self.totals.insert(y, (n, c));
        }
        let Some((&latest, _)) = self.totals.last_key_value() else {
            return Ok(());
        };
        let (years, limit) = match q.sort_by {
            Sort::Latest => (
                vec![q.year_to.map(i32::from).unwrap_or(latest)],
                q.top_n + 200,
            ),
            Sort::Total | Sort::Growth => (self.totals.keys().copied().collect(), 200),
        };
        let seed_sql = format!(
            r#"SELECT k.normalized_keyword
             FROM unnest($1::text[]) s(scope) CROSS JOIN unnest($3::integer[]) y(year)
             CROSS JOIN LATERAL (
               SELECT normalized_keyword FROM {table}
               WHERE data_scope=s.scope AND achievement_type=$2 AND stat_year>0 AND stat_year=y.year AND {filter}
               ORDER BY achievement_count DESC,normalized_keyword COLLATE "C" LIMIT $4
             ) k"#
        );
        let mut seed = sqlx::query_scalar::<_, String>(&seed_sql)
            .bind(&scopes)
            .bind(q.kind())
            .bind(years)
            .bind(limit);
        if dim != "all" {
            seed = seed.bind(id);
        }
        if dim == "topic" {
            seed = seed.bind(&system);
        }
        let terms = candidate_terms(seed.fetch_all(&mut *db).await?);
        if terms.is_empty() {
            return Ok(());
        }
        let terms_param = match dim {
            "org" => "$6",
            "topic" => "$7",
            _ => "$5",
        };
        let lookup = format!(
            "SELECT stat_year::int,normalized_keyword,achievement_count::bigint FROM {table}
             WHERE data_scope=ANY($1) AND achievement_type=$2 AND stat_year>0 AND stat_year BETWEEN $3 AND $4
               AND {filter} AND normalized_keyword=ANY({terms_param}::text[])"
        );
        let mut query = sqlx::query_as::<_, (i32, String, i64)>(&lookup)
            .bind(&scopes)
            .bind(q.kind())
            .bind(lo)
            .bind(hi);
        if dim != "all" {
            query = query.bind(id);
        }
        if dim == "topic" {
            query = query.bind(&system);
        }
        for (year, raw, n) in query.bind(&terms).fetch_all(&mut *db).await? {
            self.add(year, raw, n);
        }
        Ok(())
    }
}

// 只扩展年度榜单中命中的词，保留原始拼写供回查和检索。
fn candidate_terms(seeds: Vec<String>) -> Vec<String> {
    let mut terms = HashSet::new();
    let mut keys = HashSet::new();
    for raw in seeds {
        let key = canonicalize_keyword(&raw);
        if !is_noise_keyword(&key) {
            terms.insert(raw);
            keys.insert(key);
        }
    }
    for &(alias, key) in ALIASES {
        if keys.contains(key) {
            terms.insert(alias.to_owned());
        }
    }
    for &raw in ABBREVIATIONS {
        if keys.contains(&canonicalize_keyword(raw)) {
            terms.insert(raw.to_owned());
        }
    }
    terms.extend(keys);
    terms.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn filters(v: Value) -> Query {
        serde_json::from_value(v).unwrap()
    }
    #[test]
    fn candidate_pool_only_expands_clean_seed_terms() {
        let terms = candidate_terms(vec![
            "China".into(),
            "Large  Language Model".into(),
            "GaN".into(),
        ]);
        for word in [
            "LLM",
            "LLMs",
            "llm",
            "large language models",
            "Large  Language Model",
            "GaN",
        ] {
            assert!(terms.iter().any(|s| s == word), "{word}");
        }
        assert!(
            !terms
                .iter()
                .any(|s| matches!(s.as_str(), "China" | "china" | "GAN" | "IoT"))
        );
        assert!(candidate_terms(vec!["patient".into()]).is_empty());
    }

    #[test]
    fn input_and_defaults() {
        for v in [
            json!({"type":"book"}),
            json!({"topic_ids":["bad"]}),
            json!({"other":true}),
        ] {
            assert!(serde_json::from_value::<Query>(v).is_err());
        }
        for v in [
            json!({"year_from":2024,"year_to":2023}),
            json!({"top_n":51}),
            json!({"top_n":0}),
        ] {
            assert!(filters(v).normalize().is_err());
        }
        let mut q = filters(json!({"year_from":null,"organization_ids":[Uuid::nil(),Uuid::nil()]}));
        q.normalize().unwrap();
        assert_eq!(
            (
                q.kind(),
                q.top_n,
                q.organization_ids.len(),
                scope_name(q.data_scope)
            ),
            ("paper", 20, 1, "real")
        );
    }
    #[test]
    fn merges_before_ranking_and_fills_every_gap() {
        let mut d = Data::default();
        d.totals.extend([(2021, (10, 9)), (2023, (10, 6))]);
        for (year, raw, count) in [
            (2021, "China", 10),
            (2021, "LLM", 5),
            (2021, "robotics", 8),
            (2023, "large  language model", 4),
        ] {
            d.add(year, raw.into(), count);
        }
        let r = d.response(&filters(json!({"top_n":1})), 7);
        assert_eq!(r["keyword_coverage"], 0.75);
        let first = &r["items"][0];
        assert_eq!(
            first["query_terms"],
            json!(["LLM", "large  language model"])
        );
        assert_eq!(first["total_count"], 9);
        assert_eq!(first["trend_tag"], "emerging");
        assert!(first["yoy_growth"].is_null());
        assert_eq!(
            first["series"],
            json!([{"year":2021,"count":5,"share":0.5},{"year":2022,"count":0,"share":0.0},{"year":2023,"count":4,"share":0.4}])
        );
        assert_eq!(
            d.response(&filters(json!({"year_to":2024})), 1)["items"][0]["latest_count"],
            0
        );
    }
    #[test]
    fn single_year_and_empty_period_have_no_synthetic_previous_year() {
        let mut data = Data::default();
        let q = filters(json!({"year_from": 2024, "year_to": 2024}));
        let empty = data.response(&q, 1);
        assert_eq!(empty["years"], json!([2024]));
        assert_eq!(empty["items"], json!([]));
        assert_eq!(empty["keyword_coverage"], 0.0);
        data.totals.insert(2024, (3, 2));
        data.add(2024, "GaN".into(), 1);
        data.add(2024, "GAN".into(), 1);
        let result = data.response(&q, 2);
        assert_eq!(result["items"].as_array().unwrap().len(), 2);
        for item in result["items"].as_array().unwrap() {
            assert!(item["prev_year"].is_null() && item["yoy_growth"].is_null());
            assert_eq!(item["trend_tag"], "emerging");
        }
    }

    #[test]
    fn smoothed_growth_and_cutoffs() {
        for (n, p, tag) in [
            (0, 0, "steady"),
            (1, 0, "emerging"),
            (135, 100, "surging"),
            (110, 100, "rising"),
            (85, 100, "cooling"),
            (86, 100, "steady"),
        ] {
            assert_eq!(trend(n, p).1, tag);
        }
        let mut d = Data::default();
        d.totals.extend([(2023, (1500, 10)), (2024, (4500, 25))]);
        for (raw, n, p) in [("ai", 3, 0), ("iot", 4, 0), ("robotics", 10, 10)] {
            d.add(2024, raw.into(), n);
            if p > 0 {
                d.add(2023, raw.into(), p);
            }
        }
        let r = d.response(&filters(json!({"sort_by":"growth"})), 1);
        assert_eq!(r["items"].as_array().unwrap().len(), 2);
        assert_eq!(r["items"][0]["keyword"], "iot");
        assert_eq!(
            d.response(&filters(json!({"sort_by":"latest"})), 1)["items"][0]["keyword"],
            "robotics"
        );
    }
}
