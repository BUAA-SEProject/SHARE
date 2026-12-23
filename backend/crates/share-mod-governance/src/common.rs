use axum::{
    Json,
    extract::{FromRequest, FromRequestParts, Path, Query, Request},
    http::{StatusCode, request::Parts},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, RequestContext, RequestId, authenticate_request, extract_idempotency_key,
    verify_csrf_header,
};
use share_domain::{
    AuditResult, OutboxConsumer,
    outbox_events::{PRIORITY_VISIBILITY_TIGHTEN, event_type, object_kind},
};
use share_storage::{
    AuditLogInput, IdempotencyAcquire, IdempotencyScope, OutboxEventInput, PgTx,
    acquire_idempotency, complete_idempotency_in_tx, publish_outbox_in_tx, record_audit_in_tx,
    release_idempotency, sha256_hex,
};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, AppError>;
pub type Reply = Result<(StatusCode, Json<Value>)>;

pub fn invalid(message: &str) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: message.into(),
    }
}

pub fn conflict() -> AppError {
    AppError::Conflict {
        code: "VERSION_OR_STATE_CONFLICT",
        message: "版本、状态或唯一标识冲突".into(),
    }
}

pub fn db(error: sqlx::Error) -> AppError {
    match error {
        sqlx::Error::RowNotFound => AppError::NotFound("对象不存在".into()),
        sqlx::Error::Database(ref cause) if cause.is_unique_violation() => conflict(),
        sqlx::Error::Database(ref cause)
            if cause.is_foreign_key_violation()
                || cause.is_check_violation()
                || cause.code().as_deref() == Some("22001") =>
        {
            invalid("字段或引用无效")
        }
        _ => AppError::Internal("数据库操作失败".into()),
    }
}

pub fn check(valid: bool) -> Result<()> {
    valid.then_some(()).ok_or_else(|| invalid("字段不符合约定"))
}

pub fn text(value: &str, max: usize) -> Result<()> {
    check(!value.trim().is_empty() && value.chars().count() <= max)
}

pub fn normalize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn check_version(id: Option<Uuid>, version: i64) -> Result<()> {
    check(if id.is_some() {
        version >= 1
    } else {
        version == 0
    })
}

pub fn participants(
    survivor: Uuid,
    absorbed: &[Uuid],
    versions: &std::collections::HashMap<Uuid, i64>,
) -> Result<Vec<Uuid>> {
    check((1..=100).contains(&absorbed.len()))?;
    let mut ids = absorbed.to_vec();
    ids.push(survivor);
    ids.sort_unstable();
    check(
        ids.windows(2).all(|pair| pair[0] != pair[1])
            && ids.len() == versions.len()
            && ids
                .iter()
                .all(|id| versions.get(id).is_some_and(|version| *version > 0)),
    )?;
    Ok(ids)
}

pub fn ensure_not_same_account(actor: i64, owner: Option<i64>) -> Result<()> {
    if Some(actor) == owner {
        return Err(AppError::Forbidden("RECUSAL_REQUIRED".into()));
    }
    Ok(())
}

pub struct StrictJson<T>(pub T, pub Value);
impl<T: DeserializeOwned + Send> FromRequest<AppState> for StrictJson<T> {
    type Rejection = AppError;
    async fn from_request(req: Request, state: &AppState) -> Result<Self> {
        let Json(body) = Json::<Value>::from_request(req, state)
            .await
            .map_err(|_| invalid("JSON 格式错误"))?;
        let input = serde_json::from_value(body.clone())
            .map_err(|_| invalid("请求字段缺失、未知或类型错误"))?;
        Ok(Self(input, body))
    }
}

pub struct Filters<T>(pub T);
impl<T: DeserializeOwned + Send> FromRequestParts<AppState> for Filters<T> {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|query| Self(query.0))
            .map_err(|_| invalid("查询参数错误"))
    }
}

pub struct Id(pub Uuid);
impl FromRequestParts<AppState> for Id {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        Path::<Uuid>::from_request_parts(parts, state)
            .await
            .map(|path| Self(path.0))
            .map_err(|_| invalid("路径标识错误"))
    }
}

pub struct Auth(pub RequestContext);
impl FromRequestParts<AppState> for Auth {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let request_id = parts
            .extensions
            .get::<RequestId>()
            .map(|id| id.0.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        Ok(Self(
            authenticate_request(&state.pool, &parts.headers, request_id).await?,
        ))
    }
}

pub type AdminWrite = AccountWrite<true>;

pub struct AccountWrite<const ADMIN: bool> {
    pub state: AppState,
    pub actor: i64,
    actor_key: String,
    request_id: String,
    key: String,
}

impl<const ADMIN: bool> FromRequestParts<AppState> for AccountWrite<ADMIN> {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let Auth(context) = Auth::from_request_parts(parts, state).await?;
        let session = if ADMIN {
            context.require_admin()?
        } else {
            context.require_session()?
        };
        verify_csrf_header(&parts.headers, session)?;
        Ok(Self {
            state: state.clone(),
            actor: session.account_db_id,
            actor_key: format!("acc:{}", session.account_public_id.0),
            request_id: context.request_id,
            key: extract_idempotency_key(&parts.headers)?,
        })
    }
}

impl<const ADMIN: bool> AccountWrite<ADMIN> {
    pub async fn run(
        &self,
        operation: &str,
        target: Option<Uuid>,
        body: &Value,
        execute: impl AsyncFnOnce(&mut PgTx<'_>) -> Result<Value>,
    ) -> Reply {
        let scope = IdempotencyScope {
            actor_key: &self.actor_key,
            operation_id: operation,
            target_id: &target.map(|id| id.to_string()).unwrap_or_default(),
            idempotency_key: &self.key,
            request_hash: &sha256_hex(body.to_string().as_bytes()),
        };
        run_idempotent(&self.state.pool, scope, StatusCode::OK, execute).await
    }
}

pub async fn run_idempotent(
    pool: &sqlx::PgPool,
    scope: IdempotencyScope<'_>,
    success: StatusCode,
    execute: impl AsyncFnOnce(&mut PgTx<'_>) -> Result<Value>,
) -> Reply {
    let record = match acquire_idempotency(pool, scope).await? {
        IdempotencyAcquire::Replayed { status, body } => {
            return Ok((
                StatusCode::from_u16(status)
                    .map_err(|_| AppError::Internal("重放状态错误".into()))?,
                Json(body),
            ));
        }
        IdempotencyAcquire::Acquired(record) => record,
    };
    let result = async {
        let mut tx = pool.begin().await.map_err(db)?;
        let response = execute(&mut tx).await?;
        complete_idempotency_in_tx(&mut tx, record, success.as_u16(), &response).await?;
        tx.commit().await.map_err(db)?;
        Ok((success, Json(response)))
    }
    .await;
    if result.is_err() {
        release_idempotency(pool, record).await?;
    }
    result
}

impl<const ADMIN: bool> AccountWrite<ADMIN> {
    pub async fn audit(
        &self,
        tx: &mut PgTx<'_>,
        operation: &str,
        target: (&str, Uuid),
        before: i64,
        reason: &str,
        details: Value,
    ) -> Result<Uuid> {
        Ok(record_audit_in_tx(
            tx,
            AuditLogInput {
                actor_kind: "account",
                actor_account_db_id: Some(self.actor),
                operator_id: None,
                operation_id: operation,
                target_kind: target.0,
                target_public_id: Some(target.1),
                result: AuditResult::Succeeded,
                before_version: (before > 0).then_some(before),
                after_version: Some(before + 1),
                reason: Some(reason),
                request_id: &self.request_id,
                details,
            },
        )
        .await?)
    }
}

pub struct Page {
    pub size: i64,
    pub offset: i64,
}
impl Page {
    pub fn new(size: Option<i64>, cursor: Option<String>) -> Result<Self> {
        let raw = cursor.as_deref().unwrap_or("0");
        let offset = raw.parse::<u32>().map_err(|_| invalid("分页游标无效"))?;
        check(raw == offset.to_string())?;
        Ok(Self {
            size: size.unwrap_or(20).clamp(1, 50),
            offset: offset.into(),
        })
    }
    pub fn response(&self, rows: Vec<(Value, i64)>) -> Json<Value> {
        let total = rows.first().map_or(0, |row| row.1);
        let next = self.offset + self.size;
        let items: Vec<_> = rows.into_iter().map(|row| row.0).collect();
        Json(
            json!({"items":items,"total":total,"next_cursor":(next<total).then(||next.to_string()),"page_size":self.size}),
        )
    }
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Achievement,
    Scholar,
}
impl Target {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Achievement => object_kind::ACHIEVEMENT,
            Self::Scholar => object_kind::SCHOLAR,
        }
    }
}

pub async fn recuse(tx: &mut PgTx<'_>, actor: i64, id: Uuid) -> Result<()> {
    let owner=sqlx::query_scalar("SELECT b.account_id FROM ownership_bindings b JOIN scholars s ON s.id=b.scholar_id
        WHERE b.status='active' AND b.account_id=$1 AND (s.public_id=$2 OR EXISTS (
            SELECT FROM contributions c JOIN achievements a ON a.id=c.achievement_id
            WHERE c.scholar_id=s.id AND c.status='confirmed' AND (a.public_id=$2 OR c.public_id=$2))) LIMIT 1")
        .bind(actor).bind(id).fetch_optional(&mut **tx).await.map_err(db)?;
    ensure_not_same_account(actor, owner)
}

pub async fn emit(
    tx: &mut PgTx<'_>,
    kind: Target,
    id: Uuid,
    priority: i16,
    hidden: bool,
) -> Result<()> {
    let (event,sql)=match (kind,hidden){
        (Target::Achievement,false)=>(event_type::ACHIEVEMENT_UPSERTED,"SELECT version,jsonb_build_object('data_scope',data_scope,'achievement_type',type,'statistical_year',statistical_year) FROM achievements WHERE public_id=$1"),
        (Target::Achievement,true)=>(event_type::ACHIEVEMENT_HIDDEN,"SELECT version,jsonb_build_object('data_scope',data_scope,'affected_years',CASE WHEN statistical_year IS NULL THEN '{}'::smallint[] ELSE ARRAY[statistical_year] END,
            'affected_org_ids',ARRAY(SELECT DISTINCT o.public_id FROM organizations o WHERE o.id IN (SELECT organization_id FROM achievement_organizations WHERE achievement_id=a.id UNION SELECT affiliation_org_id FROM contributions WHERE achievement_id=a.id)),
            'affected_topic_ids',ARRAY(SELECT t.public_id FROM achievement_classifications ac JOIN topics t ON t.id=ac.topic_id WHERE ac.achievement_id=a.id)) FROM achievements a WHERE public_id=$1"),
        (Target::Scholar,false)=>(event_type::SCHOLAR_UPSERTED,"SELECT version,jsonb_build_object('data_scope',data_scope,'claim_state',CASE WHEN EXISTS(SELECT 1 FROM ownership_bindings WHERE scholar_id=s.id AND status='active') THEN 'claimed' ELSE 'unclaimed' END) FROM scholars s WHERE public_id=$1"),
        (Target::Scholar,true)=>(event_type::SCHOLAR_HIDDEN,"SELECT version,jsonb_build_object('data_scope',data_scope) FROM scholars WHERE public_id=$1"),
    };
    let (version, payload) = sqlx::query_as(sql)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
    let priority = if hidden {
        PRIORITY_VISIBILITY_TIGHTEN
    } else {
        priority
    };
    publish_change(tx, kind, id, version, event, priority, payload).await
}

pub async fn publish_change(
    tx: &mut PgTx<'_>,
    kind: Target,
    id: Uuid,
    version: i64,
    event: &str,
    priority: i16,
    payload: Value,
) -> Result<()> {
    publish_outbox_in_tx(
        tx,
        OutboxEventInput {
            object_kind: kind.kind(),
            object_public_id: id,
            object_version: version,
            event_type: event,
            priority,
            payload,
            consumers: &[
                OutboxConsumer::SearchProjector,
                OutboxConsumer::StatsProjector,
            ],
        },
    )
    .await?;
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Evidence {
    PublicUrl {
        url: String,
        explanation: String,
    },
    SourceRecord {
        source_record_id: Uuid,
        source_version: i32,
        explanation: String,
    },
}

pub fn https(url: &str) -> Result<()> {
    check(
        url.starts_with("https://")
            && url.len() > 8
            && url.chars().count() <= 2048
            && !url.contains(char::is_whitespace),
    )
}

pub async fn evidence(tx: &mut PgTx<'_>, items: &[Evidence]) -> Result<()> {
    check((1..=5).contains(&items.len()))?;
    for item in items {
        match item {
            Evidence::PublicUrl { url, explanation } => {
                https(url)?;
                text(explanation, 1000)?;
            }
            Evidence::SourceRecord {
                source_record_id,
                source_version,
                explanation,
            } => {
                text(explanation, 1000)?;
                check(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM source_records WHERE public_id=$1 AND content_version=$2)").bind(source_record_id).bind(source_version).fetch_one(&mut **tx).await.map_err(db)?)?;
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldPatch {
    pub field_name: String,
    pub current_value: Value,
    pub proposed_value: Value,
    pub evidence: Vec<Evidence>,
}

pub fn apply_patch(kind: Target, current: &mut Value, patch: &FieldPatch) -> Result<()> {
    let name = patch.field_name.as_str();
    let value = &patch.proposed_value;
    let slot = match (kind, name) {
        (Target::Achievement, "title") | (Target::Scholar, "name") => {
            text(
                value.as_str().unwrap_or_default(),
                if name == "title" { 500 } else { 200 },
            )?;
            &mut current[name]
        }
        (Target::Scholar, "biography") => {
            check(value.as_str().is_some_and(|v| v.chars().count() <= 2000))?;
            &mut current[name]
        }
        (Target::Scholar, "aliases") | (Target::Achievement, "keywords") => {
            strings(value, 50, if name == "aliases" { 200 } else { 100 })?;
            &mut current[name]
        }
        (Target::Achievement, "statistical_year") => {
            check(
                value.is_null()
                    || value
                        .as_i64()
                        .is_some_and(|year| (1000..=9999).contains(&year)),
            )?;
            &mut current[name]
        }
        (Target::Achievement, _) if name.starts_with("type_details.") => {
            let field = &name[13..];
            crate::specifications::description_field(&current["type"], field, value)?;
            &mut current["type_details"][field]
        }
        _ => return Err(invalid("不允许更正此字段")),
    };
    if *slot != patch.current_value {
        return Err(conflict());
    }
    *slot = value.clone();
    Ok(())
}

pub fn strings(value: &Value, max: usize, width: usize) -> Result<()> {
    let items = value.as_array().ok_or_else(|| invalid("需要字符串数组"))?;
    check(items.len() <= max)?;
    for item in items {
        text(item.as_str().unwrap_or_default(), width)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursors_and_versions() {
        let page = Page::new(Some(80), None).unwrap();
        let result = page.response(vec![(json!({}), 51)]);
        assert_eq!(result["next_cursor"], "50");
        for raw in ["", "-1", "+3", " 2", "01", "1.2", "4294967296"] {
            assert!(Page::new(None, Some(raw.into())).is_err())
        }
        assert!(check_version(None, 1).is_err());
        assert!(check_version(Some(Uuid::new_v4()), 0).is_err());
        assert_eq!(normalize_name("  Test  中\t文 "), "test 中 文");
    }
    #[test]
    fn patch_checks_identity_and_old_value() {
        let mut row = json!({"type":"paper","type_details":{"doi":"a","venue":"旧"}});
        let mut patch = FieldPatch {
            field_name: "type_details.doi".into(),
            current_value: json!("a"),
            proposed_value: json!("新"),
            evidence: vec![],
        };
        assert!(apply_patch(Target::Achievement, &mut row, &patch).is_err());
        patch.field_name = "type_details.venue".into();
        assert!(matches!(
            apply_patch(Target::Achievement, &mut row, &patch),
            Err(AppError::Conflict { .. })
        ));
        patch.current_value = json!("旧");
        apply_patch(Target::Achievement, &mut row, &patch).unwrap();
        assert_eq!(row["type_details"]["venue"], "新");
    }
}
