//! 管理员查询 OpenAlex 字典及预估采集规模，不创建任务。
use axum::{
    Json,
    extract::{
        Extension, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::HeaderMap,
};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};
use share_core::{AppError, AppState, RequestId, authenticate_request, verify_csrf_header};
use share_storage::StorageError;
use uuid::Uuid;

use crate::{
    ai_http::map_json_rejection,
    lens, openalex, openalex_awards,
    registration::Registration,
    scholar_input::invalid_input,
    transport::FetchError,
    worker::api::{Query as Scope, parse_scope},
};

fn upstream(error: FetchError) -> AppError {
    match error {
        FetchError::InvalidWindow => invalid_input("采集范围无效"),
        FetchError::Unregistered => invalid_input("来源入口或域名与适配器不符"),
        _ => AppError::Unavailable {
            code: "CHANNEL_UNAVAILABLE",
            message: match error {
                FetchError::Unconfigured => "来源凭据未配置",
                FetchError::Authorization => "来源授权失败",
                FetchError::RateLimited(_) => "来源请求已被限流",
                _ => "暂时无法取得来源数据",
            }
            .into(),
            retryable: matches!(error, FetchError::RateLimited(_) | FetchError::Transient),
        },
    }
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Institution,
    Funder,
    Field,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Lookup {
    kind: Kind,
    q: String,
    limit: Option<usize>,
}

impl Lookup {
    fn url(&self) -> Result<Url, AppError> {
        let term = self.q.trim();
        let limit = self.limit.unwrap_or(10);
        if term.is_empty()
            || self.q.chars().count() > 120
            || term.contains('\0')
            || !(1..=20).contains(&limit)
        {
            return Err(invalid_input("检索词须为 1 至 120 字，条数须为 1 至 20"));
        }
        let endpoint = match self.kind {
            Kind::Institution => "https://api.openalex.org/institutions",
            Kind::Funder => "https://api.openalex.org/funders",
            Kind::Field => "https://api.openalex.org/fields",
        };
        Ok(openalex::query_url(endpoint, "", Some(term), limit, None))
    }

    fn items(&self, response: &Value) -> Result<Value, FetchError> {
        let rows = response["results"]
            .as_array()
            .ok_or(FetchError::InvalidResponse)?;
        let mut items = Vec::new();
        for row in rows.iter().take(self.limit.unwrap_or(10)) {
            let id = row["id"].as_str().ok_or(FetchError::InvalidResponse)?;
            let short = id
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default();
            let valid = match self.kind {
                Kind::Institution => openalex::valid_id(short, 'I'),
                Kind::Funder => openalex::valid_id(short, 'F'),
                Kind::Field => openalex::digits(short),
            };
            if !valid {
                return Err(FetchError::InvalidResponse);
            }
            let name = row["display_name"]
                .as_str()
                .ok_or(FetchError::InvalidResponse)?;
            let mut aliases = Vec::new();
            for field in [
                "display_name_alternatives",
                "display_name_acronyms",
                "alternate_titles",
                "aliases",
            ] {
                for alias in row[field]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if alias != name && !aliases.contains(&alias) {
                        aliases.push(alias);
                    }
                }
            }
            items.push(json!({
                "id":id,"short_id":short,"name":name,"country_code":row["country_code"].as_str(),
                "works_count":row["works_count"].as_u64(),"aliases":aliases
            }));
        }
        Ok(json!({"items":items}))
    }
}

pub(crate) async fn lookup(
    State(state): State<AppState>,
    Extension(request): Extension<RequestId>,
    headers: HeaderMap,
    params: Result<Query<Lookup>, QueryRejection>,
) -> Result<Json<Value>, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, request.0).await?;
    ctx.require_admin()?;
    let Query(query) = params.map_err(|_| invalid_input("字典类型、检索词或条数无效"))?;
    let url = query.url()?;
    let key = state
        .config
        .openalex_api_key
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| upstream(FetchError::Unconfigured))?;
    let bytes = openalex::fetch(url, key).await.map_err(upstream)?;
    let response =
        serde_json::from_slice(&bytes).map_err(|_| upstream(FetchError::InvalidResponse))?;
    Ok(Json(query.items(&response).map_err(upstream)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Estimate {
    source_id: Uuid,
    scope: Value,
}

async fn count(state: &AppState, source: &Registration, query: Scope) -> Result<u64, FetchError> {
    let hosts = &source.allowed_hosts;
    let entries = &source.entrypoints;
    match query {
        Scope::Works(window) => {
            openalex::OpenAlex::new(state, hosts, entries)?
                .count(&openalex::window_filter(window)?, None)
                .await
        }
        Scope::StructuredWorks(q) => {
            openalex::OpenAlex::new(state, hosts, entries)?
                .count(&q.filter()?, openalex::keyword(&q.keyword))
                .await
        }
        Scope::Projects(q) => {
            openalex_awards::OpenAlexAwards::new(state, hosts, entries)?
                .count(&q)
                .await
        }
        Scope::Patents(q) => lens::LensPatents::new(hosts, entries)?.count(&q).await,
        Scope::Awards(_) => Err(FetchError::InvalidWindow),
    }
}

fn estimate_result(adapter: &str, total: u64, cap: Option<u64>) -> Value {
    let limit = total.min(cap.unwrap_or(total));
    let requests = limit.div_ceil(100);
    let seconds = if adapter == "lens_patents" {
        (requests * 13).div_ceil(2)
    } else {
        requests
    };
    json!({
        "adapter":adapter,"estimated_total":total,"effective_limit":limit,
        "estimated_requests":requests,"estimated_seconds":seconds,
        "note":"按默认每批 100 条和来源请求间隔估算，不含预估请求、重试和入库耗时。"
    })
}

pub(crate) async fn estimate(
    State(state): State<AppState>,
    Extension(request): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<Estimate>, JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, request.0).await?;
    verify_csrf_header(&headers, ctx.require_admin()?)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    let source = sqlx::query_as::<_, Registration>(
        "SELECT source_code,name,entrypoints,allowed_hosts,acquisition_method
         FROM data_sources WHERE public_id=$1 AND status='enabled'",
    )
    .bind(input.source_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(StorageError::from)?
    .ok_or_else(|| AppError::NotFound("未找到已启用的数据源".into()))?;
    let adapter = source.adapter();
    if source.acquisition_method != "api"
        || !matches!(adapter, "openalex" | "openalex_awards" | "lens_patents")
    {
        return Err(invalid_input(
            "仅支持 OpenAlex 论文、科研项目和 The Lens 专利预估",
        ));
    }
    let scope = parse_scope(adapter, &input.scope).map_err(upstream)?;
    let total = count(&state, &source, scope).await.map_err(upstream)?;
    Ok(Json(estimate_result(
        adapter,
        total,
        input.scope["max_records"].as_u64(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_parameters_and_short_ids() {
        for (kind, path, id, short) in [
            ("institution", "/institutions", "I82880672", "I82880672"),
            ("funder", "/funders", "F4320321001", "F4320321001"),
            ("field", "/fields", "fields/17", "17"),
        ] {
            let mut query: Lookup =
                serde_json::from_value(json!({"kind":kind,"q":" C++ " })).unwrap();
            let url = query.url().unwrap();
            assert_eq!(url.path(), path);
            assert_eq!(url.query(), Some("per_page=10&search=C%2B%2B"));
            let result = query
                .items(&json!({"results":[{
                    "id":format!("https://openalex.org/{id}"),"display_name":"甲",
                    "display_name_alternatives":["乙"],"alternate_titles":["乙","丙"]
                }]}))
                .unwrap();
            assert_eq!(result["items"][0]["short_id"], short);
            assert_eq!(result["items"][0]["aliases"], json!(["乙", "丙"]));
            query.limit = Some(21);
            assert!(query.url().is_err());
            query.limit = Some(20);
            query.q = "中".repeat(121);
            assert!(query.url().is_err());
            query.q = "  ".into();
            assert!(query.url().is_err());
        }
    }

    #[test]
    fn estimate_caps_records_and_rounds_up() {
        let result = estimate_result("lens_patents", 600, Some(201));
        assert_eq!(result["effective_limit"], 201);
        assert_eq!(result["estimated_requests"], 3);
        assert_eq!(result["estimated_seconds"], 20);
        let result = estimate_result("openalex_awards", 100, Some(201));
        assert_eq!(result["effective_limit"], 100);
        assert_eq!(result["estimated_seconds"], 1);
        assert_eq!(
            estimate_result("openalex", 0, None)["estimated_requests"],
            0
        );
        assert!(
            serde_json::from_value::<Estimate>(json!({
                "source_id":Uuid::nil(),"scope":{},"extra":true
            }))
            .is_err()
        );
    }
}
