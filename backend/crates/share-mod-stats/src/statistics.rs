use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use share_core::{AppError, AppState};
use share_domain::{AchievementType, DataScope, OutboxConsumer, outbox_events};
use sqlx::types::Json as PgJson;
use uuid::Uuid;

use crate::{
    collaboration_store::{invalid, present, real_scope, scope_name, valid_years},
    projector::view_rebuilding,
};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Statistic {
    InstitutionRanking,
    TopicDistribution,
    KeywordTrend,
}

impl Statistic {
    fn name(self) -> &'static str {
        match self {
            Self::InstitutionRanking => "institution_ranking",
            Self::TopicDistribution => "topic_distribution",
            Self::KeywordTrend => "keyword_trend",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Affiliation,
    Applicant,
    Rightsholder,
    Host,
    Implementer,
    CompletingOrganization,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Affiliation => "affiliation",
            Self::Applicant => "applicant",
            Self::Rightsholder => "rightsholder",
            Self::Host => "host",
            Self::Implementer => "implementer",
            Self::CompletingOrganization => "completing_organization",
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
enum System {
    #[default]
    #[serde(rename = "topic")]
    Topic,
    #[serde(rename = "moe-2022")]
    Moe,
}

impl System {
    fn name(self) -> &'static str {
        match self {
            Self::Topic => "topic",
            Self::Moe => "moe-2022",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    statistics_query: Filters,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Filters {
    statistic: Statistic,
    #[serde(rename = "type", default = "paper_type")]
    achievement_type: AchievementType,
    #[serde(default = "real_scope")]
    data_scope: DataScope,
    #[serde(default, deserialize_with = "present")]
    year_from: Option<i16>,
    #[serde(default, deserialize_with = "present")]
    year_to: Option<i16>,
    #[serde(default)]
    topic_ids: Vec<Uuid>,
    #[serde(default)]
    organization_ids: Vec<Uuid>,
    #[serde(default, deserialize_with = "present")]
    institution_role: Option<Role>,
    #[serde(default = "default_top")]
    top_n: i64,
    #[serde(default)]
    system: System,
    #[serde(default, deserialize_with = "present")]
    system_version: Option<String>,
}

fn paper_type() -> AchievementType {
    AchievementType::Paper
}
fn default_top() -> i64 {
    20
}

impl Filters {
    fn normalize(&mut self) -> Result<(&'static str, &'static str), AppError> {
        if !(1..=50).contains(&self.top_n)
            || self.topic_ids.len() > 20
            || self.organization_ids.len() > 20
            || !valid_years(self.year_from, self.year_to)
        {
            return Err(invalid("invalid statistics filters"));
        }
        let (kind, role) = match (self.achievement_type, self.institution_role) {
            (AchievementType::Paper, role @ (None | Some(Role::Affiliation))) => {
                ("paper", role.unwrap_or(Role::Affiliation))
            }
            (
                AchievementType::Patent,
                role @ (None | Some(Role::Rightsholder | Role::Applicant)),
            ) => ("patent", role.unwrap_or(Role::Rightsholder)),
            (AchievementType::Project, role @ (None | Some(Role::Host))) => {
                ("project", role.unwrap_or(Role::Host))
            }
            (AchievementType::Award, role @ (None | Some(Role::CompletingOrganization))) => {
                ("award", role.unwrap_or(Role::CompletingOrganization))
            }
            _ => {
                return Err(invalid(
                    "institution_role is incompatible with the achievement type",
                ));
            }
        };
        self.institution_role = Some(role);
        match self.system_version.as_deref() {
            Some(version) if version.trim().is_empty() || version.chars().count() > 64 => {
                return Err(invalid("invalid system_version"));
            }
            None if matches!(self.system, System::Moe) => {
                return Err(invalid("moe-2022 requires an explicit system_version"));
            }
            None => self.system_version = Some("topic-v1".into()),
            Some(_) => {}
        }
        self.topic_ids.sort_unstable();
        self.topic_ids.dedup();
        self.organization_ids.sort_unstable();
        self.organization_ids.dedup();
        Ok((kind, role.name()))
    }
}

pub(crate) async fn query(
    State(state): State<AppState>,
    request: Result<Json<Request>, JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(Request {
        statistics_query: mut filters,
    }) = request.map_err(|_| invalid("invalid statistics request"))?;
    let (kind, role) = filters.normalize()?;
    let (references_valid, rebuilding, PgJson(mut response)): (bool, bool, PgJson<Value>) =
        sqlx::query_as(include_str!("statistics.sql"))
            .bind(scope_name(filters.data_scope))
            .bind(kind)
            .bind(filters.year_from)
            .bind(filters.year_to)
            .bind(&filters.topic_ids)
            .bind(&filters.organization_ids)
            .bind(role)
            .bind(filters.statistic.name())
            .bind(filters.top_n)
            .bind(filters.system.name())
            .bind(&filters.system_version)
            .bind(outbox_events::PRIORITY_VISIBILITY_TIGHTEN)
            .bind(OutboxConsumer::StatsProjector.as_str())
            .bind(outbox_events::object_kind::ACHIEVEMENT)
            .fetch_one(&state.pool)
            .await
            .map_err(|error| AppError::Internal(error.to_string()))?;
    if !references_valid {
        return Err(invalid("unknown topic or organization"));
    }
    if rebuilding {
        return Err(view_rebuilding(&state.pool).await);
    }
    response["filters"] =
        serde_json::to_value(filters).map_err(|error| AppError::Internal(error.to_string()))?;
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_statistical_roles_tied_to_achievement_type() {
        let mut patent: Filters = serde_json::from_value(json!({
            "statistic":"institution_ranking","type":"patent"
        }))
        .unwrap();
        assert_eq!(patent.normalize().unwrap(), ("patent", "rightsholder"));
        patent.institution_role = Some(Role::Applicant);
        assert_eq!(patent.normalize().unwrap(), ("patent", "applicant"));
        patent.institution_role = Some(Role::Affiliation);
        assert!(patent.normalize().is_err());

        let mut award: Filters = serde_json::from_value(json!({
            "statistic":"institution_ranking","type":"award"
        }))
        .unwrap();
        assert_eq!(
            award.normalize().unwrap(),
            ("award", "completing_organization")
        );
    }

    #[test]
    fn topic_distribution_respects_top_n_bounds() {
        for (top_n, accepted) in [(0, false), (1, true), (50, true), (51, false)] {
            let mut filters: Filters = serde_json::from_value(json!({
                "statistic":"topic_distribution", "top_n":top_n
            }))
            .unwrap();
            assert_eq!(filters.normalize().is_ok(), accepted);
            assert_eq!(filters.top_n, top_n);
        }
    }

    #[test]
    fn validates_year_bounds_limits_and_topic_system_version() {
        for invalid_filter in [
            json!({"statistic":"keyword_trend","top_n":51}),
            json!({"statistic":"institution_ranking","year_from":2025,"year_to":2024}),
            json!({"statistic":"topic_distribution","system":"moe-2022"}),
            json!({"statistic":"topic_distribution","system_version":"  "}),
        ] {
            let mut filters: Filters = serde_json::from_value(invalid_filter).unwrap();
            assert!(filters.normalize().is_err());
        }
        let mut moe: Filters = serde_json::from_value(json!({
            "statistic":"topic_distribution","system":"moe-2022","system_version":"2022"
        }))
        .unwrap();
        assert!(moe.normalize().is_ok());
        assert_eq!(moe.system.name(), "moe-2022");
    }
}
