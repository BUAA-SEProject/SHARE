use crate::http_support::{self as http, Cursor, Page};
use axum::{
    Extension, Json,
    extract::{Query, State, rejection::QueryRejection},
    http::HeaderMap,
};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use share_core::{AppError, AppState, RequestId, authenticate_request};
use share_storage::{StorageError, sha256_hex};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filters {
    actor_id: Option<String>,
    target_id: Option<String>,
    action: Option<String>,
    time_from: Option<DateTime<Utc>>,
    time_to: Option<DateTime<Utc>>,
    page_size: Option<u16>,
    cursor: Option<String>,
}

#[derive(sqlx::FromRow)]
struct AuditRow {
    id: Uuid,
    actor_id: Option<Uuid>,
    actor_kind: String,
    actor_display_name: Option<String>,
    actor_username: Option<String>,
    target_label: Option<String>,
    target_type: String,
    target_id: Option<Uuid>,
    action: String,
    reason: Option<String>,
    before_version: Option<i64>,
    after_version: Option<i64>,
    details: Value,
    request_id: String,
    occurred_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub(crate) struct AuditEntry {
    id: Uuid,
    actor_id: Uuid,
    role: String,
    actor_display_name: Option<String>,
    actor_username: Option<String>,
    target_label: Option<String>,
    operation_label: String,
    target_type: String,
    target_id: Uuid,
    action: String,
    reason: String,
    before_version: Option<i64>,
    after_version: Option<i64>,
    field_diff: Value,
    request_id: String,
    occurred_at: DateTime<Utc>,
}

impl From<AuditRow> for AuditEntry {
    fn from(row: AuditRow) -> Self {
        let role = match row.actor_kind.as_str() {
            "account" => match row.details["actor_role"].as_str() {
                Some("admin") => "admin",
                Some("user") => "user",
                _ => "unknown",
            },
            "operator" => "operator",
            _ => "system",
        };
        let reason = match row.reason.as_deref() {
            None | Some("") => "",
            Some("manual_retry") => "manual_retry",
            Some("delivery_state_conflict") => "delivery_state_conflict",
            Some(_) => "[REDACTED]",
        };
        let mut field_diff = serde_json::Map::new();
        for key in ["evidence_version", "previous_version", "new_version"] {
            if let Some(value) = row.details.get(key).and_then(Value::as_i64) {
                field_diff.insert(key.into(), value.into());
            }
        }
        Self {
            id: row.id,
            actor_id: row.actor_id.unwrap_or_default(),
            role: role.into(),
            actor_display_name: row.actor_display_name,
            actor_username: row.actor_username,
            target_label: row.target_label,
            operation_label: operation_label(&row.action).into(),
            target_type: row.target_type,
            target_id: row.target_id.unwrap_or_default(),
            action: row.action,
            reason: reason.into(),
            before_version: row.before_version,
            after_version: row.after_version,
            field_diff: Value::Object(field_diff),
            request_id: row.request_id,
            occurred_at: row.occurred_at,
        }
    }
}

pub(crate) async fn query(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
    query: Result<Query<Filters>, QueryRejection>,
) -> Result<Json<Page<AuditEntry>>, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, request_id).await?;
    let admin = ctx.require_admin()?;
    let Query(mut query) = query.map_err(|_| http::invalid_input("invalid audit parameters"))?;
    if query.action.as_deref() == Some("review_case_resolve") {
        query.action = Some("resolve_review_case".into());
    }
    let size = http::page_size(query.page_size)?;
    let (from, to) = match (query.time_from, query.time_to) {
        (Some(from), Some(to)) if to >= from && (to - from) <= TimeDelta::days(366) => (from, to),
        _ => {
            return Err(AppError::Unprocessable {
                code: "DATE_RANGE",
                message: "time_from and time_to must specify an ordered range of at most 366 days"
                    .into(),
            });
        }
    };
    let actor = query.actor_id.as_deref().map(http::public_id).transpose()?;
    let target = query
        .target_id
        .as_deref()
        .map(http::public_id)
        .transpose()?;
    let scope = sha256_hex(
        json!([
            admin.account_public_id.0,
            actor,
            target,
            query.action,
            from,
            to
        ])
        .to_string()
        .as_bytes(),
    );
    let cursor = Cursor::read(query.cursor.as_deref(), &scope)?;
    let mut tx = http::read_snapshot(&state.pool).await?;
    let records: Vec<AuditRow> = sqlx::query_as(&format!(r#"
        {SELECT_AUDIT}
        WHERE a.created_at BETWEEN $1 AND $2 AND ($3::uuid IS NULL OR actor.public_id = $3)
          AND ($4::uuid IS NULL OR a.target_public_id = $4) AND ($5::text IS NULL OR a.operation_id = $5)
          AND ($6::timestamptz IS NULL OR a.created_at < $6 OR (a.created_at = $6 AND a.public_id > $7))
        ORDER BY a.created_at DESC, a.public_id ASC LIMIT $8
    "#)).bind(from).bind(to).bind(actor).bind(target).bind(&query.action)
        .bind(cursor.as_ref().map(|c| c.at)).bind(cursor.as_ref().map(|c| c.id)).bind(i64::from(size)+1)
        .fetch_all(&mut *tx).await.map_err(StorageError::Db)?;
    let total = match cursor {
        Some(cursor) => cursor.total,
        None => sqlx::query_scalar(r#"
            SELECT count(*) FROM audit_logs a LEFT JOIN accounts actor ON actor.id = a.actor_account_id
            WHERE a.created_at BETWEEN $1 AND $2 AND ($3::uuid IS NULL OR actor.public_id = $3)
              AND ($4::uuid IS NULL OR a.target_public_id = $4) AND ($5::text IS NULL OR a.operation_id = $5)
        "#).bind(from).bind(to).bind(actor).bind(target).bind(&query.action)
          .fetch_one(&mut *tx).await.map_err(StorageError::Db)?,
    };
    tx.commit().await.map_err(StorageError::Db)?;
    http::page(
        records.into_iter().map(AuditEntry::from).collect(),
        size,
        total,
        scope,
        |a| (a.occurred_at, a.id),
    )
}

const SELECT_AUDIT: &str = "
        SELECT a.public_id AS id, actor.public_id AS actor_id, a.actor_kind,
               actor.display_name AS actor_display_name,actor.username AS actor_username,
               CASE a.target_kind
                 WHEN 'account' THEN (SELECT display_name FROM accounts WHERE public_id=a.target_public_id)
                 WHEN 'scholar' THEN (SELECT name FROM scholars WHERE public_id=a.target_public_id)
                 WHEN 'achievement' THEN (SELECT title FROM achievements WHERE public_id=a.target_public_id)
                 WHEN 'organization' THEN (SELECT canonical_name FROM organizations WHERE public_id=a.target_public_id)
               END AS target_label,
               a.target_kind AS target_type, a.target_public_id AS target_id, a.operation_id AS action,
               a.reason, a.before_version, a.after_version, a.details, a.request_id, a.created_at AS occurred_at
        FROM audit_logs a LEFT JOIN accounts actor ON actor.id = a.actor_account_id
";

pub(crate) async fn detail(
    State(state): State<AppState>,
    Extension(RequestId(request_id)): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<AuditEntry>, AppError> {
    let ctx = authenticate_request(&state.pool, &headers, request_id).await?;
    ctx.require_admin()?;
    let row: AuditRow = sqlx::query_as(&format!("{SELECT_AUDIT} WHERE a.public_id=$1"))
        .bind(http::public_id(&id)?)
        .fetch_optional(&state.pool)
        .await
        .map_err(StorageError::Db)?
        .ok_or_else(|| AppError::NotFound("审计记录不存在".into()))?;
    Ok(Json(row.into()))
}

fn operation_label(action: &str) -> &str {
    match action {
        "register" => "注册账号",
        "activate_account" => "激活账号",
        "login" => "登录",
        "logout" => "退出登录",
        "change_password" => "修改密码",
        "confirm_password_reset" => "重置密码",
        "set_admin_role" | "set_account_role" => "变更账号角色",
        "set_account_status" => "变更账号状态",
        "create_claim" => "申请认领",
        "supplement_claim" => "补充认领材料",
        "withdraw_claim" => "撤回认领",
        "decide_claim" => "审核认领",
        "record_manual_proof" => "记录人工核验",
        "release_binding" => "解除绑定",
        "create_ownership_dispute" => "发起归属争议",
        "decide_ownership_dispute" => "处理归属争议",
        "submit_submission" => "提交成果补录",
        "submit_correction" => "提交更正",
        "decide_submission" => "审核成果补录",
        "decide_correction" => "审核更正",
        "submit_privacy_request" => "提交个人信息异议",
        "decide_privacy_request" => "处理个人信息异议",
        "resolve_review_case" | "review_case_resolve" => "处理复核单",
        "submit_governance_issue" => "提交治理建议",
        "merge_scholars" => "合并学者",
        "split_scholar" => "拆分学者",
        "merge_achievements" => "合并成果",
        "split_achievement" => "拆分成果",
        "save_organization" => "保存机构",
        "merge_organizations" => "合并机构",
        "link_contributor" => "关联署名",
        "set_contribution_status" => "变更署名状态",
        "set_publication" => "变更公开状态",
        "retry_dead_letter" => "重发邮件",
        _ => "其他操作",
    }
}
