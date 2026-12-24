//! 检索输入契约与 DI20 校验（`SearchQuery` / 操作级 `mode`）。
//! 本文件只做反序列化与可观察输入边界，不访问 PostgreSQL / OpenSearch。

use chrono::{Datelike, Utc};
use serde::{Deserialize, Serialize};
use share_core::AppError;
use share_domain::{AchievementType, DataScope, OrganizationId, TopicId};
use uuid::Uuid;

/// 检索模式（DI20 / OpenAPI `SearchQuery.mode`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    Achievement,
    Scholar,
}

/// 排序方式（OpenAPI `SearchQuery.sort`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchSort {
    Relevance,
    Time,
    YearDesc,
    AchievementCountDesc,
}

impl SearchSort {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Time => "time",
            Self::YearDesc => "year_desc",
            Self::AchievementCountDesc => "achievement_count_desc",
        }
    }
}

/// 成果机构角色过滤（DI20 / DI22）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrganizationRole {
    Affiliation,
    Applicant,
    Rightsholder,
    Host,
    Implementer,
    CompletingOrganization,
}

/// OpenAPI `SearchQuery`（`additionalProperties: false`）。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchQuery {
    pub mode: SearchMode,
    #[serde(default)]
    pub q: String,
    pub year_from: Option<i32>,
    pub year_to: Option<i32>,
    #[serde(default)]
    pub topic_ids: Vec<Uuid>,
    #[serde(default)]
    pub organization_ids: Vec<Uuid>,
    pub organization_role: Option<OrganizationRole>,
    #[serde(default = "default_data_scope")]
    pub data_scope: DataScope,
    #[serde(default)]
    pub types: Vec<AchievementType>,
    pub sort: Option<SearchSort>,
    #[serde(default = "default_page_size")]
    pub page_size: i32,
    pub cursor: Option<String>,
    /// 由权威库提供，不接受客户端指定顺序。
    #[serde(skip)]
    pub(crate) portal_order: Vec<Uuid>,
}

fn default_data_scope() -> DataScope {
    DataScope::Real
}

fn default_page_size() -> i32 {
    20
}

/// `POST ...` 请求体包装（仅允许 `search_query`）。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchQueryBody {
    pub search_query: SearchQuery,
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_ARGUMENT",
        message: message.into(),
    }
}

impl SearchQuery {
    pub(crate) fn filters_works(&self) -> bool {
        self.year_from.is_some()
            || self.year_to.is_some()
            || !self.types.is_empty()
            || !self.topic_ids.is_empty()
            || !self.organization_ids.is_empty()
    }

    /// DI20 边界校验（未知字段由 serde 在反序列化阶段拒绝）。
    pub fn validate(&self) -> Result<(), AppError> {
        if self.mode != SearchMode::Scholar && self.sort == Some(SearchSort::AchievementCountDesc) {
            return Err(invalid("成果数排序仅适用于学者检索"));
        }
        if self.q.chars().count() > 200 {
            return Err(invalid("q must be at most 200 characters"));
        }

        let max_year = Utc::now().year() + 1;
        for (label, year) in [("year_from", self.year_from), ("year_to", self.year_to)] {
            if let Some(y) = year
                && !(1000..=max_year).contains(&y)
            {
                return Err(invalid(format!(
                    "{label} must be between 1000 and {max_year} (inclusive)"
                )));
            }
        }
        if let (Some(from), Some(to)) = (self.year_from, self.year_to)
            && from > to
        {
            return Err(invalid("year_from must not be greater than year_to"));
        }

        if self.topic_ids.len() > 20 {
            return Err(invalid("topic_ids accepts at most 20 ids"));
        }
        if self.organization_ids.len() > 20 {
            return Err(invalid("organization_ids accepts at most 20 ids"));
        }
        if self.types.len() > 4 {
            return Err(invalid("types accepts at most 4 values"));
        }
        // 去重后仍不得超过四种；重复值按契约视为合法集合输入时静默保留，但上限按长度。
        if !(1..=50).contains(&self.page_size) {
            return Err(invalid("page_size must be between 1 and 50"));
        }

        if let Some(cursor) = &self.cursor
            && !(1..=4096).contains(&cursor.len())
        {
            return Err(invalid("cursor length must be between 1 and 4096"));
        }

        if let Some(role) = self.organization_role {
            if self.types.len() != 1 {
                return Err(invalid(
                    "organization_role requires exactly one achievement type in types",
                ));
            }
            let ty = self.types[0];
            if !role_compatible_with_type(role, ty) {
                return Err(invalid(format!(
                    "organization_role {role:?} is incompatible with achievement type {ty:?}"
                )));
            }
        }

        let _topics: Vec<TopicId> = self.topic_ids.iter().copied().map(TopicId).collect();
        let _orgs: Vec<OrganizationId> = self
            .organization_ids
            .iter()
            .copied()
            .map(OrganizationId)
            .collect();

        Ok(())
    }

    /// 操作级 mode 约束（AC52）：路由期望的 mode 必须匹配。
    pub fn require_mode(&self, expected: SearchMode) -> Result<(), AppError> {
        if self.mode != expected {
            return Err(invalid(format!(
                "search_query.mode must be '{}' for this operation",
                mode_wire_name(expected)
            )));
        }
        Ok(())
    }

    /// 反序列化 + DI20 校验。
    pub fn parse_json(raw: &str) -> Result<Self, AppError> {
        let query: Self = serde_json::from_str(raw).map_err(map_serde_error)?;
        query.validate()?;
        Ok(query)
    }

    /// 解析请求体包装并校验。
    pub fn parse_body_json(raw: &str) -> Result<Self, AppError> {
        let body: SearchQueryBody = serde_json::from_str(raw).map_err(map_serde_error)?;
        body.search_query.validate()?;
        Ok(body.search_query)
    }
}

fn mode_wire_name(mode: SearchMode) -> &'static str {
    match mode {
        SearchMode::Achievement => "achievement",
        SearchMode::Scholar => "scholar",
    }
}

fn role_compatible_with_type(role: OrganizationRole, ty: AchievementType) -> bool {
    matches!(
        (role, ty),
        (OrganizationRole::Affiliation, AchievementType::Paper)
            | (
                OrganizationRole::Rightsholder | OrganizationRole::Applicant,
                AchievementType::Patent
            )
            | (
                OrganizationRole::Host | OrganizationRole::Implementer,
                AchievementType::Project
            )
            | (
                OrganizationRole::CompletingOrganization,
                AchievementType::Award
            )
    )
}

fn map_serde_error(err: serde_json::Error) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_ARGUMENT",
        message: err.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_achievement_json() -> String {
        r#"{"search_query":{"mode":"achievement"}}"#.to_string()
    }

    #[test]
    fn accepts_minimal_achievement_query() {
        let q = SearchQuery::parse_body_json(&base_achievement_json()).unwrap();
        assert_eq!(q.mode, SearchMode::Achievement);
        assert_eq!(q.q, "");
        assert_eq!(q.page_size, 20);
        assert_eq!(q.data_scope, DataScope::Real);
    }

    #[test]
    fn rejects_unknown_fields() {
        let raw = r#"{"search_query":{"mode":"achievement","extra":1}}"#;
        let err = SearchQuery::parse_body_json(raw).unwrap_err();
        assert!(matches!(
            err,
            AppError::Unprocessable {
                code: "INVALID_ARGUMENT",
                ..
            }
        ));
    }

    #[test]
    fn rejects_missing_mode() {
        let raw = r#"{"search_query":{"q":"ai"}}"#;
        assert!(SearchQuery::parse_body_json(raw).is_err());
    }

    #[test]
    fn rejects_q_longer_than_200() {
        let q = "a".repeat(201);
        let raw = format!(r#"{{"search_query":{{"mode":"achievement","q":"{q}"}}}}"#);
        let err = SearchQuery::parse_body_json(&raw).unwrap_err();
        assert!(matches!(err, AppError::Unprocessable { .. }));
    }

    #[test]
    fn rejects_year_from_greater_than_year_to() {
        let raw = r#"{"search_query":{"mode":"achievement","year_from":2020,"year_to":2010}}"#;
        assert!(SearchQuery::parse_body_json(raw).is_err());
    }

    #[test]
    fn rejects_year_below_1000() {
        let raw = r#"{"search_query":{"mode":"achievement","year_from":999}}"#;
        assert!(SearchQuery::parse_body_json(raw).is_err());
    }

    #[test]
    fn rejects_too_many_topic_ids() {
        let ids: Vec<String> = (0..21).map(|_| Uuid::new_v4().to_string()).collect();
        let joined = ids
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(",");
        let raw = format!(r#"{{"search_query":{{"mode":"achievement","topic_ids":[{joined}]}}}}"#);
        assert!(SearchQuery::parse_body_json(&raw).is_err());
    }

    #[test]
    fn rejects_page_size_out_of_range() {
        let raw = r#"{"search_query":{"mode":"achievement","page_size":0}}"#;
        assert!(SearchQuery::parse_body_json(raw).is_err());
        let raw = r#"{"search_query":{"mode":"achievement","page_size":51}}"#;
        assert!(SearchQuery::parse_body_json(raw).is_err());
    }

    #[test]
    fn organization_role_requires_single_compatible_type() {
        let raw = r#"{"search_query":{"mode":"achievement","organization_role":"affiliation","types":["paper","patent"]}}"#;
        assert!(SearchQuery::parse_body_json(raw).is_err());

        let raw = r#"{"search_query":{"mode":"achievement","organization_role":"affiliation","types":["patent"]}}"#;
        assert!(SearchQuery::parse_body_json(raw).is_err());

        let raw = r#"{"search_query":{"mode":"achievement","organization_role":"affiliation","types":["paper"]}}"#;
        assert!(SearchQuery::parse_body_json(raw).is_ok());
    }

    #[test]
    fn require_mode_enforces_operation_contract_ac52() {
        let q = SearchQuery::parse_body_json(r#"{"search_query":{"mode":"scholar"}}"#).unwrap();
        assert!(q.require_mode(SearchMode::Scholar).is_ok());
        assert!(q.require_mode(SearchMode::Achievement).is_err());

        let q = SearchQuery::parse_body_json(r#"{"search_query":{"mode":"achievement"}}"#).unwrap();
        assert!(q.require_mode(SearchMode::Achievement).is_ok());
        assert!(q.require_mode(SearchMode::Scholar).is_err());
    }

    #[test]
    fn rejects_unknown_body_field() {
        let raw = r#"{"search_query":{"mode":"achievement"},"hack":true}"#;
        assert!(SearchQuery::parse_body_json(raw).is_err());
    }
}
