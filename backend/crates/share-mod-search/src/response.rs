//! 公开响应装配与 AC46 / R211 字段裁剪（PublicAchievement / PublicScholar）。

use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use share_domain::DataScope;
use uuid::Uuid;

use crate::query::{SearchMode, SearchQuery, SearchSort};

/// PublicAchievement 允许出现的字段（DI08 / responses.json / R211）。
pub const PUBLIC_ACHIEVEMENT_KEYS: &[&str] = &[
    "id",
    "type",
    "title",
    "statistical_year",
    "date_precision",
    "data_scope",
    "type_details",
    "identifiers",
    "authors_display",
    "confirmed_scholars",
    "organization_relations",
    "classifications",
    "keywords",
    "source_refs",
    "updated_at",
];

/// PublicScholar 允许出现的字段（公开详情；不含内部质量/账号字段）。
pub const PUBLIC_SCHOLAR_KEYS: &[&str] = &[
    "id",
    "name",
    "aliases",
    "biography",
    "topic_ids",
    "claim_state",
    "public_updated_at",
    "affiliations",
    "representative_achievements",
];

/// 从可能含内部字段的对象裁剪为 PublicAchievement（AC46）。
pub fn strip_to_public_achievement(raw: &Value) -> Value {
    strip_object_keys(raw, PUBLIC_ACHIEVEMENT_KEYS)
}

/// 从可能含内部字段的对象裁剪为 PublicScholar。
pub fn strip_to_public_scholar(raw: &Value) -> Value {
    strip_object_keys(raw, PUBLIC_SCHOLAR_KEYS)
}

fn strip_object_keys(raw: &Value, allow: &[&str]) -> Value {
    let Some(obj) = raw.as_object() else {
        return Value::Null;
    };
    let mut out = Map::new();
    for key in allow {
        if let Some(v) = obj.get(*key) {
            out.insert((*key).to_string(), v.clone());
        }
    }
    Value::Object(out)
}

/// `AchievementDetailOrRedirect` / `ScholarDetailOrRedirect` 装配。
pub fn achievement_detail_response(
    kind: &str,
    achievement: Option<Value>,
    replacement_ids: &[Uuid],
    public_message: Option<&str>,
) -> Value {
    json!({
        "kind": kind,
        "achievement": achievement.map(|v| strip_to_public_achievement(&v)),
        "replacement_ids": replacement_ids.iter().map(|u| u.to_string()).collect::<Vec<_>>(),
        "public_message": public_message,
    })
}

pub fn scholar_detail_response(
    kind: &str,
    scholar: Option<Value>,
    replacement_ids: &[Uuid],
    public_message: Option<&str>,
) -> Value {
    json!({
        "kind": kind,
        "scholar": scholar.map(|v| strip_to_public_scholar(&v)),
        "replacement_ids": replacement_ids.iter().map(|u| u.to_string()).collect::<Vec<_>>(),
        "public_message": public_message,
    })
}

pub fn applied_filters(query: &SearchQuery) -> Value {
    json!({
        "mode": match query.mode {
            SearchMode::Achievement => "achievement",
            SearchMode::Scholar => "scholar",
        },
        "q": query.q,
        "year_from": query.year_from,
        "year_to": query.year_to,
        "topic_ids": query.topic_ids,
        "organization_ids": query.organization_ids,
        "organization_role": query.organization_role,
        "types": query.types.iter().map(|t| format!("{t:?}").to_ascii_lowercase()).collect::<Vec<_>>(),
        "data_scope": data_scope_wire(query.data_scope),
    })
}

pub fn sort_explanation(query: &SearchQuery) -> Value {
    let sort = query.sort.unwrap_or(SearchSort::Relevance);
    let rules = if !query.portal_order.is_empty() {
        vec!["portal_order", "year_desc", "public_id_asc"]
    } else if query.mode == SearchMode::Scholar {
        match sort {
            SearchSort::Time | SearchSort::YearDesc => {
                vec!["year_desc", "achievement_count_desc", "public_id_asc"]
            }
            SearchSort::AchievementCountDesc => {
                vec!["achievement_count_desc", "year_desc", "public_id_asc"]
            }
            SearchSort::Relevance => vec!["relevance", "public_id_asc"],
        }
    } else {
        let mut rules = vec![
            "exact_doi_tier_3",
            "exact_primary_identifier_tier_3",
            "exact_title_tier_2",
            "weighted_bm25_title^5_keywords^3_author_names^2_venue^1",
            "year_desc",
            "public_id_asc",
        ];
        if sort != SearchSort::Relevance {
            rules[..5].rotate_right(1);
        }
        rules
    };
    json!({"sort":sort.name(), "rules":rules})
}

pub fn data_scope_wire(scope: DataScope) -> &'static str {
    match scope {
        DataScope::Real => "real",
        DataScope::Simulated => "simulated",
        DataScope::Mixed => "mixed",
    }
}

/// 检索页外壳字段入参（避免过长参数列表）。
pub struct SearchPageParts<'a> {
    pub results: Vec<Value>,
    pub total: u64,
    pub stats: crate::ports::SnapshotStats,
    pub page_size: i32,
    pub snapshot_id: &'a str,
    pub expires_at: DateTime<Utc>,
    pub next_cursor: Option<String>,
    pub query: &'a SearchQuery,
    pub visibility_adjusted: bool,
    pub removed_in_page: usize,
    pub generated_at: DateTime<Utc>,
}

/// 组装检索页响应（成果 / 学者共用外壳字段）。
pub fn search_page_response(parts: SearchPageParts<'_>) -> Value {
    json!({
        "results": parts.results,
        "total": parts.total,
        "page_size": parts.page_size,
        "snapshot_id": parts.snapshot_id,
        "expires_at": parts.expires_at.to_rfc3339(),
        "next_cursor": parts.next_cursor,
        "applied_filters": applied_filters(parts.query),
        "sort_explanation": sort_explanation(parts.query),
        "data_scope": data_scope_wire(parts.query.data_scope),
        "data_version": parts.stats.data_version,
        "real_count": parts.total - parts.stats.simulated_count,
        "simulated_count": parts.stats.simulated_count,
        "generated_at": parts.generated_at.to_rfc3339(),
        "cutoff_at": parts.stats.cutoff_at.to_rfc3339(),
        "visibility_adjusted": parts.visibility_adjusted,
        "removed_in_page": parts.removed_in_page,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_scholar_matches_contract() {
        let expected = json!({"id":Uuid::new_v4(),"name":"李","aliases":[],"biography":"",
            "topic_ids":[Uuid::new_v4()],"claim_state":"claimed","public_updated_at":"2026-01-01T00:00:00Z"});
        let mut raw = expected.clone();
        for key in [
            "homepage",
            "orcid",
            "display_topics",
            "updated_at",
            "data_scope",
            "portal_url",
            "missing_fields",
            "source_affiliation_and_years",
        ] {
            raw[key] = json!("内部");
        }
        assert_eq!(strip_to_public_scholar(&raw), expected);
    }

    #[test]
    fn ac46_strips_private_achievement_fields() {
        let raw = json!({
            "id": "00000000-0000-0000-0000-000000000001",
            "type": "paper",
            "title": "Visible",
            "statistical_year": 2024,
            "date_precision": "year",
            "data_scope": "real",
            "type_details": {},
            "identifiers": {},
            "authors_display": ["A"],
            "confirmed_scholars": [],
            "organization_relations": [],
            "classifications": [],
            "keywords": ["k"],
            "source_refs": [],
            "updated_at": "2024-01-01T00:00:00Z",
            "quality_notes": "internal only",
            "field_decisions": [{"field": "title"}],
            "account_id": "secret"
        });
        let public = strip_to_public_achievement(&raw);
        let obj = public.as_object().unwrap();
        assert_eq!(obj.get("title").and_then(|v| v.as_str()), Some("Visible"));
        assert!(!obj.contains_key("quality_notes"));
        assert!(!obj.contains_key("field_decisions"));
        assert!(!obj.contains_key("account_id"));
        for key in PUBLIC_ACHIEVEMENT_KEYS {
            assert!(obj.contains_key(*key), "missing public key {key}");
        }
    }
}
