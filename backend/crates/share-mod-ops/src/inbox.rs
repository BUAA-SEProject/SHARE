use crate::http_support::invalid_input;
use axum::{
    Extension, Json,
    extract::{Query, State, rejection::QueryRejection},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::Value;
use share_core::{AppError, AppState, RequestId, authenticate_request};
use share_storage::StorageError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filters {
    kind: Option<String>,
    q: Option<String>,
    offset: Option<u32>,
    limit: Option<u16>,
}

pub(crate) async fn get(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
    query: Result<Query<Filters>, QueryRejection>,
) -> Result<Json<Value>, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, request_id).await?;
    let admin = ctx.require_admin()?;
    let Query(query) = query.map_err(|_| invalid_input("收件箱查询参数无效"))?;
    let (kind, limit) = query.selection()?;
    sqlx::query_scalar(include_str!("inbox.sql"))
        .bind(admin.account_db_id)
        .bind(kind)
        .bind(query.q.as_deref().unwrap_or_default().trim())
        .bind(i64::from(query.offset.unwrap_or(0)))
        .bind(i64::from(limit))
        .fetch_one(&state.pool)
        .await
        .map(Json)
        .map_err(|e| StorageError::Db(e).into())
}

impl Filters {
    fn selection(&self) -> Result<(&str, u16), AppError> {
        let kind = self.kind.as_deref().unwrap_or("all");
        let limit = self.limit.unwrap_or(20);
        if !matches!(
            kind,
            "all" | "claim" | "submission" | "correction" | "privacy" | "dispute"
        ) || !(1..=100).contains(&limit)
        {
            return Err(invalid_input("收件箱类型或分页大小无效"));
        }
        Ok((kind, limit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn inbox_filters_use_bounded_pages() {
        let parse = |value| serde_json::from_value::<Filters>(value).unwrap();
        assert_eq!(parse(json!({})).selection().unwrap(), ("all", 20));
        for kind in ["claim", "submission", "correction", "privacy", "dispute"] {
            assert_eq!(
                parse(json!({"kind":kind,"limit":100})).selection().unwrap(),
                (kind, 100)
            );
        }
        for bad in [
            json!({"kind":"other"}),
            json!({"limit":101}),
            json!({"limit":0}),
        ] {
            assert!(parse(bad).selection().is_err());
        }
        assert!(serde_json::from_value::<Filters>(json!({"offset":-1})).is_err());
    }
}
