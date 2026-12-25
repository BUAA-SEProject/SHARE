//! HTTP 读路径编排：索引检索 → 权威状态核对 → 可见性过滤 → 公开响应装配。
//! 本文件不写权威表、不记审计（见 `policy`）；阶段 A 由 mock / 未实现端口驱动。

use chrono::Utc;
use serde_json::Value;
use share_core::AppError;
use share_domain::{AchievementId, AchievementStatus, DataScope, ScholarId, ScholarStatus};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::cursor::{SearchCursorPayload, encode_cursor};
use crate::error::not_found;
use crate::ports::{
    AchievementSearchHits, IndexedAchievementHit, ScholarSearchHits, SearchServices, SnapshotStats,
};
use crate::query::SearchQuery;
use crate::response::{
    SearchPageParts, achievement_detail_response, scholar_detail_response, search_page_response,
    strip_to_public_achievement,
};
use crate::text::ParsedQueryText;
use crate::visibility::{filter_achievement_page, filter_scholar_page};

pub async fn search_achievements(
    services: &SearchServices,
    query: &SearchQuery,
    parsed: &ParsedQueryText,
    cursor: Option<&SearchCursorPayload>,
    app_secret: &str,
) -> Result<Value, AppError> {
    let hits = services
        .index
        .search_achievements(query, parsed, cursor)
        .await?;
    assemble_achievement_page(services, query, hits, None, app_secret).await
}

pub async fn search_scholars(
    services: &SearchServices,
    query: &SearchQuery,
    parsed: &ParsedQueryText,
    cursor: Option<&SearchCursorPayload>,
    app_secret: &str,
) -> Result<Value, AppError> {
    let hits = services
        .index
        .search_scholars(query, parsed, cursor)
        .await?;
    assemble_scholar_page(services, query, hits, app_secret).await
}

pub async fn list_scholar_achievements(
    services: &SearchServices,
    scholar_id: ScholarId,
    mut query: SearchQuery,
    parsed: &ParsedQueryText,
    app_secret: &str,
) -> Result<Value, AppError> {
    let scholar = services
        .authority
        .get_scholar(scholar_id, query.data_scope)
        .await;
    if let Ok(record) = &scholar {
        query.portal_order = record.body["ordered_achievement_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(public_id)
            .collect();
    }
    // 跨门户游标优先返回查询变化，即使新学者尚未公开。
    let cursor = query
        .cursor
        .as_deref()
        .map(|token| {
            crate::decode_cursor(
                app_secret,
                token,
                &query.fingerprint_for(Some(scholar_id)),
                Utc::now(),
            )
        })
        .transpose()?;
    if scholar?.status != ScholarStatus::Published {
        return Err(not_found("学者不存在或未公开"));
    }
    let hits = services
        .index
        .list_scholar_achievements(scholar_id, &query, parsed, cursor.as_ref())
        .await?;
    assemble_achievement_page(services, &query, hits, Some(scholar_id), app_secret).await
}

pub async fn get_achievement(
    services: &SearchServices,
    id: AchievementId,
    data_scope: DataScope,
) -> Result<Value, AppError> {
    let record = services.authority.get_achievement(id, data_scope).await?;
    match record.status {
        AchievementStatus::Published => Ok(achievement_detail_response(
            "detail",
            Some(record.body),
            &[],
            None,
        )),
        AchievementStatus::Merged { replacement_id } => {
            let ids = if record.replacement_ids.is_empty() {
                vec![replacement_id.0]
            } else {
                record.replacement_ids
            };
            Ok(achievement_detail_response(
                "merged",
                None,
                &ids,
                record.public_message.as_deref(),
            ))
        }
        AchievementStatus::Split { replacement_ids } => {
            let ids = if record.replacement_ids.is_empty() {
                replacement_ids.into_iter().map(|r| r.0).collect()
            } else {
                record.replacement_ids
            };
            Ok(achievement_detail_response(
                "split",
                None,
                &ids,
                record.public_message.as_deref(),
            ))
        }
        AchievementStatus::Hidden
        | AchievementStatus::PendingReview
        | AchievementStatus::Rejected => Err(not_found("achievement hidden or missing")),
    }
}

pub async fn get_scholar(
    services: &SearchServices,
    id: ScholarId,
    data_scope: DataScope,
) -> Result<Value, AppError> {
    let record = services.authority.get_scholar(id, data_scope).await?;
    match record.status {
        ScholarStatus::Published => Ok(scholar_detail_response(
            "detail",
            Some(record.body),
            &[],
            None,
        )),
        ScholarStatus::Merged { replacement_id } => {
            let ids = if record.replacement_ids.is_empty() {
                vec![replacement_id.0]
            } else {
                record.replacement_ids
            };
            Ok(scholar_detail_response(
                "merged",
                None,
                &ids,
                record.public_message.as_deref(),
            ))
        }
        ScholarStatus::Hidden | ScholarStatus::Candidate | ScholarStatus::Rejected => {
            Err(not_found("scholar hidden or missing"))
        }
    }
}

async fn assemble_achievement_page(
    services: &SearchServices,
    query: &SearchQuery,
    hits: AchievementSearchHits,
    scholar_id: Option<ScholarId>,
    app_secret: &str,
) -> Result<Value, AppError> {
    let ids: Vec<AchievementId> = hits
        .hits
        .iter()
        .map(|h| AchievementId(h.public_id))
        .collect();
    let statuses = services.authority.achievement_statuses(&ids).await?;
    let status_map: HashMap<Uuid, AchievementStatus> =
        statuses.into_iter().map(|(id, st)| (id.0, st)).collect();

    let page_hits: Vec<IndexedAchievementHit> = hits.hits;
    let filtered = filter_achievement_page(page_hits, |h| {
        status_map
            .get(&h.public_id)
            .cloned()
            .unwrap_or(AchievementStatus::Hidden)
    });

    let mut results: Vec<Value> = filtered
        .items
        .iter()
        .map(|h| strip_summary_achievement(&h.summary))
        .collect();

    // PIT 可能仍含刚隐藏的学者。保留原始署名，只移除失效的门户链接（去重回查，避免重复学者 ID 放大 SQL）。
    let unique_ids: HashSet<Uuid> = results
        .iter()
        .filter_map(|r| r["confirmed_scholar_ids"].as_array())
        .flatten()
        .filter_map(public_id)
        .collect();
    let ids: Vec<_> = unique_ids.into_iter().map(ScholarId).collect();
    if !ids.is_empty() {
        let published: HashSet<_> = services
            .authority
            .scholar_statuses(&ids)
            .await?
            .into_iter()
            .filter(|(_, status)| *status == ScholarStatus::Published)
            .map(|(id, _)| id.0)
            .collect();
        for result in &mut results {
            if let Some(links) = result
                .get_mut("confirmed_scholar_ids")
                .and_then(Value::as_array_mut)
            {
                links.retain(|value| public_id(value).is_some_and(|id| published.contains(&id)));
            }
        }
    }

    let next_cursor = encode_next_cursor(
        app_secret,
        query,
        scholar_id,
        &hits.snapshot_id,
        hits.next_search_after,
        hits.expires_at,
        (hits.total, hits.stats),
    )?;

    Ok(search_page_response(SearchPageParts {
        results,
        total: hits.total,
        stats: hits.stats,
        page_size: query.page_size,
        snapshot_id: &hits.snapshot_id,
        expires_at: hits.expires_at,
        next_cursor,
        query,
        visibility_adjusted: filtered.visibility_adjusted,
        removed_in_page: filtered.removed_in_page,
        generated_at: Utc::now(),
    }))
}

async fn assemble_scholar_page(
    services: &SearchServices,
    query: &SearchQuery,
    hits: ScholarSearchHits,
    app_secret: &str,
) -> Result<Value, AppError> {
    let ids: Vec<ScholarId> = hits.hits.iter().map(|h| ScholarId(h.public_id)).collect();
    let statuses = services.authority.scholar_statuses(&ids).await?;
    let status_map: HashMap<Uuid, ScholarStatus> =
        statuses.into_iter().map(|(id, st)| (id.0, st)).collect();

    let filtered = filter_scholar_page(hits.hits, |h| {
        status_map
            .get(&h.public_id)
            .cloned()
            .unwrap_or(ScholarStatus::Hidden)
    });

    let mut results: Vec<Value> = filtered
        .items
        .iter()
        .map(|h| clamp_representative_achievements(&h.summary))
        .collect();

    // DI21 先截取快照内的两项代表成果，再批量核对，下架后不补位。
    let scholars: Vec<_> = filtered.items.iter().map(|h| h.public_id).collect();
    let representatives: Vec<_> = results
        .iter()
        .filter_map(|r| r["representative_achievements"].as_array())
        .flatten()
        .filter_map(|work| public_id(&work["id"]))
        .collect();
    let matches = services
        .authority
        .matching_scholar_works(&scholars, &representatives, query)
        .await?;
    let mut removed_in_page = filtered.removed_in_page;
    results.retain_mut(|result| {
        let live = public_id(&result["id"]).and_then(|id| matches.get(&id));
        if query.filters_works() && live.is_none() {
            removed_in_page += 1;
            return false;
        }
        if let Some(reps) = result
            .get_mut("representative_achievements")
            .and_then(Value::as_array_mut)
        {
            let before = reps.len();
            reps.retain(|work| {
                public_id(&work["id"]).is_some_and(|id| live.is_some_and(|ids| ids.contains(&id)))
            });
            removed_in_page += before - reps.len();
        }
        true
    });

    let next_cursor = encode_next_cursor(
        app_secret,
        query,
        None,
        &hits.snapshot_id,
        hits.next_search_after,
        hits.expires_at,
        (hits.total, hits.stats),
    )?;

    Ok(search_page_response(SearchPageParts {
        results,
        total: hits.total,
        stats: hits.stats,
        page_size: query.page_size,
        snapshot_id: &hits.snapshot_id,
        expires_at: hits.expires_at,
        next_cursor,
        query,
        visibility_adjusted: removed_in_page > 0,
        removed_in_page,
        generated_at: Utc::now(),
    }))
}

fn public_id(value: &Value) -> Option<Uuid> {
    value.as_str()?.parse().ok()
}

fn strip_summary_achievement(summary: &Value) -> Value {
    // Summary 本身已是公开摘要；若误带内部键则剔除已知私有键。
    let mut v = summary.clone();
    if let Some(obj) = v.as_object_mut() {
        obj.remove("quality_notes");
        obj.remove("field_decisions");
        obj.remove("account_id");
    }
    v
}

fn clamp_representative_achievements(summary: &Value) -> Value {
    let mut v = summary.clone();
    if let Some(obj) = v.as_object_mut()
        && let Some(Value::Array(reps)) = obj.get_mut("representative_achievements")
    {
        reps.truncate(2);
        for item in reps.iter_mut() {
            *item = strip_to_public_achievement(item);
        }
    }
    v
}

fn encode_next_cursor(
    app_secret: &str,
    query: &SearchQuery,
    scholar_id: Option<ScholarId>,
    snapshot_id: &str,
    next_search_after: Option<Vec<Value>>,
    expires_at: chrono::DateTime<chrono::Utc>,
    (total, stats): (u64, SnapshotStats),
) -> Result<Option<String>, AppError> {
    let Some(search_after) = next_search_after else {
        return Ok(None);
    };
    let payload = SearchCursorPayload {
        mode: query.mode,
        snapshot_id: snapshot_id.to_string(),
        query_fingerprint: query.fingerprint_for(scholar_id),
        expires_at,
        search_after,
        total: Some(total),
        stats: Some(stats),
    };
    Ok(Some(encode_cursor(app_secret, &payload)?))
}
