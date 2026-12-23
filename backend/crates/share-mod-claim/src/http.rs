use axum::{
    Json, Router,
    extract::{
        FromRequest, FromRequestParts, Path, Query, Request, State, rejection::QueryRejection,
    },
    http::{Method, StatusCode, request::Parts},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::Sha256;
use share_core::{
    AppError, AppState, RequestContext, RequestId, authenticate_request, extract_idempotency_key,
    verify_csrf_header,
};
use share_domain::{ClaimId, ClaimStatus, ScholarId};
use share_storage::{
    IdempotencyAcquire, IdempotencyScope, StorageError, VerifiedSession, acquire_idempotency,
    complete_idempotency_in_tx, release_idempotency,
};
use uuid::Uuid;

use crate::{
    claims::{self, ClaimWriter, PagePosition, WriteResult},
    input::{
        self, CreateClaim, DecideClaim, EditPortal, ListClaims, ManualProof, ReleaseBinding,
        SupplementClaim, Validate, Withdraw,
    },
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/claims/{claim_id}/email-challenges", post(send_code))
        .route("/claims/{claim_id}/email-verifications", post(verify_code))
        .route("/scholars/{scholar_id}/portal", get(get_portal).patch(edit_portal))
        .route(
            "/scholars/{scholar_id}/binding/release",
            post(release_binding),
        )
        .route("/claims", get(list).post(create))
        .route("/claims/{claim_id}", get(detail))
        .route("/claims/{claim_id}/evidence", post(supplement))
        .route("/claims/{claim_id}/withdraw", post(withdraw))
        .route("/claims/{claim_id}/decision", post(decide))
        .route(
            "/claims/{claim_id}/manual-control-evidence",
            post(manual_proof),
        )
}

pub(super) struct Auth(pub(super) RequestContext);

impl FromRequestParts<AppState> for Auth {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let request_id = parts
            .extensions
            .get::<RequestId>()
            .map(|id| id.0.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let context = authenticate_request(&state.pool, &parts.headers, request_id).await?;
        let session = context.require_session()?;
        if !matches!(parts.method, Method::GET | Method::HEAD) {
            verify_csrf_header(&parts.headers, session)?;
        }
        Ok(Self(context))
    }
}

fn claim_id(path: String) -> Result<ClaimId, AppError> {
    Uuid::parse_str(&path)
        .map(ClaimId)
        .map_err(|_| AppError::Unprocessable {
            code: "INVALID_INPUT",
            message: "申请编号须为 UUID".into(),
        })
}

async fn detail(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
) -> Result<Json<claims::ClaimView>, AppError> {
    let id = claim_id(path)?;
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let view = claims::get(&mut tx, context.require_session()?, id).await?;
    tx.commit().await.map_err(StorageError::from)?;
    Ok(Json(view))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    account: Uuid,
    admin: bool,
    status: Option<ClaimStatus>,
    size: u8,
    expires: DateTime<Utc>,
    position: PagePosition,
}

fn keyed_hash(state: &AppState, purpose: &[u8], bytes: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(state.config.app_secret.as_bytes())
        .expect("HMAC accepts any key size");
    mac.update(purpose);
    mac.update(bytes);
    mac
}

impl Cursor {
    fn encode(&self, state: &AppState) -> Result<String, AppError> {
        let bytes =
            serde_json::to_vec(self).map_err(|_| AppError::Internal("无法生成游标".into()))?;
        let signature = keyed_hash(state, b"claim-list-v1\0", &bytes)
            .finalize()
            .into_bytes();
        Ok(format!("{}.{}", hex::encode(bytes), hex::encode(signature)))
    }
    fn decode(
        raw: &str,
        state: &AppState,
        actor: &VerifiedSession,
        params: &ListClaims,
    ) -> Result<PagePosition, AppError> {
        let invalid = || AppError::BadRequest {
            code: "INVALID_CURSOR",
            message: "分页游标无效".into(),
        };
        let (body, tag) = raw.split_once('.').ok_or_else(invalid)?;
        if body.len() > 2048 || tag.len() != 64 {
            return Err(invalid());
        }
        let bytes = hex::decode(body).map_err(|_| invalid())?;
        keyed_hash(state, b"claim-list-v1\0", &bytes)
            .verify_slice(&hex::decode(tag).map_err(|_| invalid())?)
            .map_err(|_| invalid())?;
        let cursor: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if cursor.expires <= Utc::now() {
            return Err(AppError::Gone {
                code: "CURSOR_EXPIRED",
                message: "分页游标已到期".into(),
            });
        }
        if cursor.account != actor.account_public_id.0
            || cursor.admin != actor.is_admin
            || cursor.status != params.claim_status
            || cursor.size != params.page_size
        {
            return Err(AppError::Conflict {
                code: "QUERY_CHANGED",
                message: "分页查询范围已变化".into(),
            });
        }
        Ok(cursor.position)
    }
}

async fn list(
    State(state): State<AppState>,
    Auth(context): Auth,
    query: Result<Query<ListClaims>, QueryRejection>,
) -> Result<Json<Value>, AppError> {
    let params = input::query(query)?;
    // 列表、过期证明清理和游标都使用同一查询范围。
    let mut viewer = context.require_session()?.clone();
    viewer.is_admin = params.review(viewer.is_admin)?;
    let actor = &viewer;
    let after = params
        .cursor
        .as_deref()
        .map(|raw| Cursor::decode(raw, &state, actor, &params))
        .transpose()?;
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let page = claims::list(&mut tx, actor, params.claim_status, params.page_size, after).await?;
    let next = page
        .next
        .map(|position| {
            Cursor {
                account: actor.account_public_id.0,
                admin: actor.is_admin,
                status: params.claim_status,
                size: params.page_size,
                expires: actor.absolute_expires_at,
                position,
            }
            .encode(&state)
        })
        .transpose()?;
    tx.commit().await.map_err(StorageError::from)?;
    Ok(Json(
        json!({"items":page.items,"next_cursor":next,"page_size":params.page_size,"total":page.total}),
    ))
}

async fn payload<T: DeserializeOwned + Validate>(
    request: Request,
    state: &AppState,
) -> Result<T, AppError> {
    input::body(Json::<T>::from_request(request, state).await)
}

enum Command {
    SendCode(ClaimId, input::EmailChallenge, std::net::IpAddr),
    VerifyCode(ClaimId, input::VerifyEmail),
    Edit(ScholarId, EditPortal),
    Release(ScholarId, ReleaseBinding),
    Decide(ClaimId, DecideClaim),
    Manual(ClaimId, ManualProof),
    Create(CreateClaim),
    Supplement(ClaimId, SupplementClaim),
    Withdraw(ClaimId, Withdraw),
}
type Reply = Result<(StatusCode, Json<Value>), AppError>;

async fn owned_portal(
    state: &AppState,
    context: &RequestContext,
    path: String,
) -> Result<ScholarId, AppError> {
    let id = Uuid::parse_str(&path)
        .map(ScholarId)
        .map_err(|_| AppError::Unprocessable {
            code: "INVALID_INPUT",
            message: "门户编号须为 UUID".into(),
        })?;
    let owned:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM scholars s JOIN ownership_bindings b ON b.scholar_id=s.id WHERE s.public_id=$1 AND b.account_id=$2 AND b.status='active')")
        .bind(id.0).bind(context.require_session()?.account_db_id).fetch_one(&state.pool).await.map_err(StorageError::from)?;
    if !owned {
        return Err(AppError::Forbidden("需要当前门户的有效绑定".into()));
    }
    Ok(id)
}

async fn get_portal(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
) -> Reply {
    let id = owned_portal(&state, &context, path).await?;
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let writer = ClaimWriter::new(&state, &context)?;
    let view = writer.get_portal(&mut tx, id).await?;
    tx.commit().await.map_err(StorageError::from)?;
    Ok((StatusCode::OK, Json(view)))
}

async fn edit_portal(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
    request: Request,
) -> Reply {
    let id = owned_portal(&state, &context, path).await?;
    let key = extract_idempotency_key(request.headers());
    let input = payload(request, &state).await?;
    execute(&state, &context, Command::Edit(id, input), key?).await
}

async fn release_binding(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
    request: Request,
) -> Reply {
    let id = owned_portal(&state, &context, path).await?;
    let key = extract_idempotency_key(request.headers());
    let input = payload(request, &state).await?;
    execute(&state, &context, Command::Release(id, input), key?).await
}

async fn manual_proof(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
    request: Request,
) -> Reply {
    let id = reviewable(&state, &context, path, "record_manual_proof").await?;
    let key = extract_idempotency_key(request.headers());
    let input = input::parse_json(Json::<ManualProof>::from_request(request, &state).await)?;
    input.validate_fields()?;
    execute(&state, &context, Command::Manual(id, input), key?).await
}

async fn decide(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
    request: Request,
) -> Reply {
    let id = reviewable(&state, &context, path, "decide_claim").await?;
    let key = extract_idempotency_key(request.headers());
    let input = payload(request, &state).await?;
    execute(&state, &context, Command::Decide(id, input), key?).await
}

async fn reviewable(
    state: &AppState,
    context: &RequestContext,
    path: String,
    operation: &'static str,
) -> Result<ClaimId, AppError> {
    let admin = match context.require_admin() {
        Ok(admin) => admin,
        Err(error) => {
            ClaimWriter::new(state, context)?
                .audit_denied_review(operation, Uuid::parse_str(&path).ok(), "ADMIN_REQUIRED")
                .await?;
            return Err(error);
        }
    };
    let id = claim_id(path)?;
    let owner: i64 = sqlx::query_scalar(
        "SELECT applicant_account_id FROM claim_applications WHERE public_id=$1",
    )
    .bind(id.0)
    .fetch_optional(&state.pool)
    .await
    .map_err(StorageError::from)?
    .ok_or_else(|| AppError::NotFound("认领申请不可见".into()))?;
    if owner == admin.account_db_id {
        ClaimWriter::new(state, context)?
            .audit_denied_review(operation, Some(id.0), "SELF_REVIEW")
            .await?;
        return Err(AppError::Forbidden("申请须由其他管理员处理".into()));
    }
    Ok(id)
}

async fn create(State(state): State<AppState>, Auth(context): Auth, request: Request) -> Reply {
    let key = extract_idempotency_key(request.headers());
    let input: CreateClaim = payload(request, &state).await?;
    let visible:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM scholars WHERE public_id=$1 AND publication_status='published')").bind(input.scholar_id.0).fetch_one(&state.pool).await.map_err(StorageError::from)?;
    if !visible {
        return Err(AppError::NotFound("学者门户不可见".into()));
    }
    execute(&state, &context, Command::Create(input), key?).await
}

async fn owned(
    state: &AppState,
    context: &RequestContext,
    path: String,
) -> Result<ClaimId, AppError> {
    let id = claim_id(path)?;
    let visible:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM claim_applications WHERE public_id=$1 AND applicant_account_id=$2)").bind(id.0).bind(context.require_session()?.account_db_id).fetch_one(&state.pool).await.map_err(StorageError::from)?;
    if visible {
        Ok(id)
    } else {
        Err(AppError::NotFound("认领申请不可见".into()))
    }
}

async fn supplement(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
    request: Request,
) -> Reply {
    let id = owned(&state, &context, path).await?;
    let key = extract_idempotency_key(request.headers());
    let input = payload(request, &state).await?;
    execute(&state, &context, Command::Supplement(id, input), key?).await
}

async fn withdraw(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
    request: Request,
) -> Reply {
    let id = owned(&state, &context, path).await?;
    let key = extract_idempotency_key(request.headers());
    let input = payload(request, &state).await?;
    execute(&state, &context, Command::Withdraw(id, input), key?).await
}

async fn send_code(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
    request: Request,
) -> Reply {
    let id = owned(&state, &context, path).await?;
    let key = extract_idempotency_key(request.headers())?;
    let peer = request
        .extensions()
        .get::<share_core::ClientIp>()
        .and_then(|source| source.0);
    let source =
        share_core::resolve_client_ip(request.headers(), peer, state.config.trust_proxy_headers)
            .ok_or_else(|| AppError::Unavailable {
                code: "SOURCE_IP_UNAVAILABLE",
                message: "无法核验发送频率".into(),
                retryable: true,
            })?;
    let input = payload(request, &state).await?;
    execute(&state, &context, Command::SendCode(id, input, source), key).await
}

async fn verify_code(
    State(state): State<AppState>,
    Auth(context): Auth,
    Path(path): Path<String>,
    request: Request,
) -> Reply {
    let id = owned(&state, &context, path).await?;
    let key = extract_idempotency_key(request.headers())?;
    let input = payload(request, &state).await?;
    execute(&state, &context, Command::VerifyCode(id, input), key).await
}

async fn execute(
    state: &AppState,
    context: &RequestContext,
    command: Command,
    key: String,
) -> Reply {
    let (operation, target, body) = match &command {
        Command::SendCode(id, input, _) => ("request_email_challenge", Some(id.0), json!(input)),
        Command::VerifyCode(id, input) => ("verify_email_challenge", Some(id.0), json!(input)),
        Command::Edit(id, input) => ("edit_portal", Some(id.0), json!(input)),
        Command::Release(id, input) => ("release_binding", Some(id.0), json!(input)),
        Command::Decide(id, input) => ("decide_claim", Some(id.0), json!(input)),
        Command::Manual(id, input) => ("record_manual_proof", Some(id.0), json!(input)),
        Command::Create(input) => ("create_claim", None, json!(input)),
        Command::Supplement(id, input) => ("supplement_claim", Some(id.0), json!(input)),
        Command::Withdraw(id, input) => ("withdraw_claim", Some(id.0), json!(input)),
    };
    let actor = context.require_session()?.account_public_id.0.to_string();
    let target = target.map(|id| id.to_string()).unwrap_or_default();
    let hash = hex::encode(
        keyed_hash(state, b"claim-write-v1\0", body.to_string().as_bytes())
            .finalize()
            .into_bytes(),
    );
    let acquired = acquire_idempotency(
        &state.pool,
        IdempotencyScope {
            actor_key: &actor,
            operation_id: operation,
            target_id: &target,
            idempotency_key: &key,
            request_hash: &hash,
        },
    )
    .await?;
    let record_id = match acquired {
        IdempotencyAcquire::Acquired(id) => id,
        IdempotencyAcquire::Replayed { status, mut body } => {
            let status = StatusCode::from_u16(status)
                .map_err(|_| AppError::Internal("幂等记录状态损坏".into()))?;
            if status.is_client_error() {
                body["request_id"] = json!(context.request_id);
            }
            return Ok((status, Json(body)));
        }
    };
    let outcome = async {
        let writer = ClaimWriter::new(state, context)?;
        if let Command::SendCode(id, input, source) = &command {
            let body = writer.send_code(*id, input, *source, record_id).await?;
            return Ok((StatusCode::OK, Json(body)));
        }
        let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
        let (success, result) = match command {
            Command::SendCode(..) => unreachable!(),
            Command::VerifyCode(id, input) => writer.verify_code(&mut tx, id, &input).await?,
            Command::Edit(id, input) => (
                StatusCode::OK,
                writer.edit_portal(&mut tx, id, &input).await?,
            ),
            Command::Release(id, input) => (
                StatusCode::OK,
                writer.release_binding(&mut tx, id, &input).await?,
            ),
            Command::Decide(id, input) => (
                StatusCode::OK,
                writer.decide(&mut tx, id, &input).await?.into_json(),
            ),
            Command::Manual(id, input) => (
                StatusCode::OK,
                writer
                    .record_manual_proof(&mut tx, id, &input)
                    .await?
                    .into_json(),
            ),
            Command::Create(input) => (
                StatusCode::CREATED,
                writer.create(&mut tx, &input).await?.into_json(),
            ),
            Command::Supplement(id, input) => (
                StatusCode::OK,
                writer.supplement(&mut tx, id, &input).await?.into_json(),
            ),
            Command::Withdraw(id, input) => (
                StatusCode::OK,
                writer.withdraw(&mut tx, id, &input).await?.into_json(),
            ),
        };
        let (status, response) = match result {
            WriteResult::Applied(view) => (success, view),
            WriteResult::Conflict { code, details } => {
                let message = match code {
                    "VERSION_CONFLICT" => "申请版本已变化",
                    "EXISTING_PENDING_CLAIM" => "该门户已有你的未决申请",
                    "PORTAL_ALREADY_CLAIMED" => "门户已有有效绑定",
                    _ => "当前申请状态不支持该操作",
                };
                let mut error = AppError::Conflict {
                    code,
                    message: message.into(),
                }
                .to_response(&context.request_id);
                error.details = Some(details);
                (StatusCode::CONFLICT, json!(error))
            }
        };
        complete_idempotency_in_tx(&mut tx, record_id, status.as_u16(), &response).await?;
        tx.commit().await.map_err(StorageError::from)?;
        Ok((status, Json(response)))
    }
    .await;
    if outcome.is_err() {
        release_idempotency(&state.pool, record_id).await?;
    }
    outcome
}
