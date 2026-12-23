use axum::{
    Router,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::json;
use share_core::{AppError, AppState, RequestContext, tx_handoffs::NotificationEnqueueInput};
use share_domain::{AccountId, AuditResult, outbox_events::object_kind};
use share_storage::{AuditLogInput, PgTx, StorageError, record_audit_in_tx, sha256_hex};
use sqlx::FromRow;
use std::time::Duration;
use url::Url;
use uuid::Uuid;

#[cfg(test)]
mod tests;

use crate::{
    http::Auth,
    input::{self, OrcidCallback, StartOrcid},
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/claims/{claim_id}/orcid/start", get(start))
        .route("/identity/orcid/callback", get(callback))
}

struct Channel<'a> {
    origin: &'static str,
    client: &'a str,
    secret: &'a str,
    redirect: &'a str,
    result_base: Url,
}

fn unavailable() -> AppError {
    AppError::Unavailable {
        code: "CHANNEL_UNAVAILABLE",
        message: "ORCID 渠道未就绪".into(),
        retryable: false,
    }
}

impl<'a> Channel<'a> {
    fn configured(state: &'a AppState) -> Result<Self, AppError> {
        let config = &state.config;
        if !config.capabilities().claim_orcid {
            return Err(unavailable());
        }
        let origin = match config.orcid_env.as_deref() {
            Some("sandbox") => "https://sandbox.orcid.org",
            Some("production") => "https://orcid.org",
            _ => return Err(unavailable()),
        };
        let redirect = config
            .orcid_redirect_uri
            .as_deref()
            .ok_or_else(unavailable)?;
        let valid_base = |raw: &str| -> Result<Url, AppError> {
            let url = Url::parse(raw).map_err(|_| unavailable())?;
            if !url.has_host()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.fragment().is_some()
                || url.query().is_some()
            {
                return Err(unavailable());
            }
            if url.scheme() != "https"
                && !(url.scheme() == "http"
                    && config.orcid_env.as_deref() == Some("sandbox")
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
            {
                return Err(unavailable());
            }
            Ok(url)
        };
        valid_base(redirect)?;
        Ok(Self {
            origin,
            client: config.orcid_client_id.as_deref().ok_or_else(unavailable)?,
            secret: config
                .orcid_client_secret
                .as_deref()
                .ok_or_else(unavailable)?,
            redirect,
            result_base: valid_base(config.public_base_url.as_deref().ok_or_else(unavailable)?)?,
        })
    }
}

fn redirect(url: &Url) -> Response {
    (
        StatusCode::FOUND,
        [
            (header::LOCATION, url.as_str()),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
    )
        .into_response()
}

fn conflict(code: &'static str, message: &str) -> AppError {
    AppError::Conflict {
        code,
        message: message.into(),
    }
}

#[derive(FromRow)]
struct Claim {
    id: i64,
    public_id: Uuid,
    applicant_account_id: i64,
    claim_status: String,
    control_channel: String,
    version: i64,
    evidence_version: i64,
}

impl Claim {
    fn guard(&self, account: i64, evidence: i64) -> Result<(), AppError> {
        if self.applicant_account_id != account {
            return Err(AppError::NotFound("认领申请不可见".into()));
        }
        if self.evidence_version != evidence {
            return Err(conflict("VERSION_CONFLICT", "证据版本已变化"));
        }
        if self.control_channel != "orcid"
            || !matches!(
                self.claim_status.as_str(),
                "submitted" | "verifying" | "needs_supplement"
            )
        {
            return Err(conflict("STATE_CONFLICT", "申请当前不能使用 ORCID 验证"));
        }
        Ok(())
    }
    async fn lock(tx: &mut PgTx<'_>, id: Uuid) -> Result<Self, AppError> {
        sqlx::query_as("SELECT id,public_id,applicant_account_id,claim_status,control_channel,version,evidence_version FROM claim_applications WHERE public_id=$1 FOR UPDATE").bind(id).fetch_optional(&mut **tx).await.map_err(StorageError::from)?.ok_or_else(||AppError::NotFound("认领申请不可见".into()))
    }
    async fn audit(
        &self,
        tx: &mut PgTx<'_>,
        ctx: &RequestContext,
        operation: &str,
        version: i64,
    ) -> Result<(), AppError> {
        let actor = ctx.require_session()?;
        record_audit_in_tx(tx, AuditLogInput {
            actor_kind: "account",
            actor_account_db_id: Some(actor.account_db_id),
            operator_id: None,
            operation_id: operation,
            target_kind: object_kind::CLAIM,
            target_public_id: Some(self.public_id),
            result: AuditResult::Succeeded,
            before_version: Some(self.version),
            after_version: Some(version),
            reason: None,
            request_id: &ctx.request_id,
            details: json!({"actor_role": if actor.is_admin { "admin" } else { "user" }, "evidence_version": self.evidence_version}),
        }).await?;
        Ok(())
    }
}

async fn start(
    State(state): State<AppState>,
    Auth(ctx): Auth,
    Path(path): Path<String>,
    query: Result<Query<StartOrcid>, QueryRejection>,
) -> Result<Response, AppError> {
    let channel = Channel::configured(&state)?;
    let actor = ctx.require_session()?;
    let id = Uuid::parse_str(&path).map_err(|_| AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: "申请编号须为 UUID".into(),
    })?;
    let params = input::query(query)?;
    let nonce = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let mut url = Url::parse(channel.origin).map_err(|_| unavailable())?;
    url.set_path("/oauth/authorize");
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("scope", "/authenticate")
        .append_pair("client_id", channel.client)
        .append_pair("redirect_uri", channel.redirect)
        .append_pair("state", &nonce);
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let claim = Claim::lock(&mut tx, id).await?;
    claim.guard(actor.account_db_id, params.evidence_version)?;
    sqlx::query("UPDATE orcid_oauth_states SET status='failed',updated_at=statement_timestamp() WHERE claim_id=$1 AND status IN ('unused','exchanging')").bind(claim.id).execute(&mut *tx).await.map_err(StorageError::from)?;
    sqlx::query("INSERT INTO orcid_oauth_states(state_hash,claim_id,account_id,evidence_version,redirect_uri,expires_at) VALUES($1,$2,$3,$4,$5,statement_timestamp()+interval '10 minutes')").bind(sha256_hex(nonce.as_bytes())).bind(claim.id).bind(actor.account_db_id).bind(claim.evidence_version).bind(channel.redirect).execute(&mut *tx).await.map_err(StorageError::from)?;
    let version:i64=sqlx::query_scalar("UPDATE claim_applications SET version=version+1,claim_status='verifying',control_status='unverified',updated_at=statement_timestamp() WHERE id=$1 RETURNING version").bind(claim.id).fetch_one(&mut *tx).await.map_err(StorageError::from)?;
    claim.audit(&mut tx, &ctx, "start_orcid", version).await?;
    tx.commit().await.map_err(StorageError::from)?;
    Ok(redirect(&url))
}

#[derive(FromRow)]
struct Attempt {
    id: i64,
    account_id: i64,
    evidence_version: i64,
    redirect_uri: String,
    status: String,
    expired: bool,
}

async fn reserve(
    state: &AppState,
    ctx: &RequestContext,
    hash: &str,
    channel: &Channel<'_>,
) -> Result<(Uuid, Attempt), AppError> {
    let actor = ctx.require_session()?;
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let id:Uuid=sqlx::query_scalar("SELECT c.public_id FROM orcid_oauth_states s JOIN claim_applications c ON c.id=s.claim_id WHERE s.state_hash=$1").bind(hash).fetch_optional(&mut *tx).await.map_err(StorageError::from)?.ok_or_else(||conflict("ORCID_STATE_INVALID","授权状态无效"))?;
    let claim = Claim::lock(&mut tx, id).await?;
    let attempt:Attempt=sqlx::query_as("SELECT id,account_id,evidence_version,redirect_uri,status,expires_at<=clock_timestamp() AS expired FROM orcid_oauth_states WHERE state_hash=$1 FOR UPDATE").bind(hash).fetch_one(&mut *tx).await.map_err(StorageError::from)?;
    if attempt.account_id != actor.account_db_id {
        return Err(AppError::Forbidden("请使用发起授权的账号".into()));
    }
    if attempt.status == "expired" || (attempt.status == "unused" && attempt.expired) {
        sqlx::query("UPDATE orcid_oauth_states SET status='expired',updated_at=statement_timestamp() WHERE id=$1").bind(attempt.id).execute(&mut *tx).await.map_err(StorageError::from)?;
        tx.commit().await.map_err(StorageError::from)?;
        return Err(AppError::Gone {
            code: "ORCID_STATE_EXPIRED",
            message: "授权已到期，请重新发起".into(),
        });
    }
    if attempt.status != "unused" {
        return Err(conflict("STATE_ALREADY_USED", "授权已处理，请重新发起"));
    }
    claim.guard(actor.account_db_id, attempt.evidence_version)?;
    if channel.redirect != attempt.redirect_uri {
        return Err(conflict(
            "ORCID_STATE_INVALID",
            "回调地址已变化，请重新授权",
        ));
    }
    sqlx::query("UPDATE orcid_oauth_states SET status='exchanging',updated_at=statement_timestamp() WHERE id=$1").bind(attempt.id).execute(&mut *tx).await.map_err(StorageError::from)?;
    tx.commit().await.map_err(StorageError::from)?;
    Ok((id, attempt))
}

fn upstream() -> AppError {
    AppError::Unavailable {
        code: "UPSTREAM_UNAVAILABLE",
        message: "ORCID 换码失败，请重新发起授权".into(),
        retryable: false,
    }
}

#[derive(Deserialize)]
struct TokenReply {
    orcid: String,
}

fn valid_orcid(value: &str) -> bool {
    if value.len() != 19
        || !value.bytes().enumerate().all(|(index, byte)| match index {
            4 | 9 | 14 => byte == b'-',
            18 => byte.is_ascii_digit() || byte == b'X',
            _ => byte.is_ascii_digit(),
        })
    {
        return false;
    }
    let sum = value
        .bytes()
        .take(18)
        .filter(u8::is_ascii_digit)
        .fold(0u32, |sum, byte| (sum + u32::from(byte - b'0')) * 2);
    let check = (12 - sum % 11) % 11;
    value.as_bytes()[18]
        == if check == 10 {
            b'X'
        } else {
            b'0' + check as u8
        }
}

async fn exchange(channel: &Channel<'_>, code: &str, endpoint: &str) -> Result<String, AppError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| upstream())?;
    let mut response = client
        .post(endpoint)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", channel.client),
            ("client_secret", channel.secret),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", channel.redirect),
        ])
        .send()
        .await
        .map_err(|_| upstream())?;
    if !response.status().is_success() {
        return Err(upstream());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| upstream())? {
        if chunk.len() > 16384 - bytes.len() {
            return Err(upstream());
        }
        bytes.extend_from_slice(&chunk);
    }
    let reply: TokenReply = serde_json::from_slice(&bytes).map_err(|_| upstream())?;
    if !valid_orcid(&reply.orcid) {
        return Err(upstream());
    }
    Ok(reply.orcid)
}

async fn finish(
    state: &AppState,
    ctx: &RequestContext,
    id: Uuid,
    attempt: &Attempt,
    orcid: &str,
) -> Result<(), AppError> {
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let claim = Claim::lock(&mut tx, id).await?;
    claim.guard(
        ctx.require_session()?.account_db_id,
        attempt.evidence_version,
    )?;
    let actor = ctx.require_session()?;
    let session_is_active = sqlx::query_scalar::<_, i64>(
        "SELECT s.id FROM sessions s JOIN accounts a ON a.id=s.account_id
         WHERE s.public_id=$1 AND a.id=$2 AND a.status='active' AND s.revoked_at IS NULL
           AND least(s.idle_expires_at,s.absolute_expires_at)>clock_timestamp() FOR SHARE OF s,a",
    )
    .bind(actor.session_public_id)
    .bind(actor.account_db_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(StorageError::from)?
    .is_some();
    if !session_is_active {
        return Err(AppError::Unauthenticated("请重新登录".into()));
    }
    let status: Option<String> = sqlx::query_scalar(
        "UPDATE orcid_oauth_states SET status=CASE WHEN expires_at<=clock_timestamp() THEN 'expired' ELSE 'consumed' END,
         updated_at=statement_timestamp() WHERE id=$1 AND status='exchanging' RETURNING status",
    ).bind(attempt.id).fetch_optional(&mut *tx).await.map_err(StorageError::from)?;
    if status.as_deref() == Some("expired") {
        tx.commit().await.map_err(StorageError::from)?;
        return Err(AppError::Gone {
            code: "ORCID_STATE_EXPIRED",
            message: "授权已到期，请重新发起".into(),
        });
    }
    if status.is_none() {
        return Err(conflict("STATE_ALREADY_USED", "本次授权已失效，请重新发起"));
    }
    sqlx::query("INSERT INTO control_proofs(claim_id,account_id,evidence_version,channel,summary,verified_at,expires_at)
                 VALUES($1,$2,$3,'orcid',$4,statement_timestamp(),statement_timestamp()+interval '168 hours')")
        .bind(claim.id).bind(attempt.account_id).bind(claim.evidence_version)
        .bind(json!({"orcid":orcid,"source":"orcid"})).execute(&mut *tx).await.map_err(StorageError::from)?;
    sqlx::query("UPDATE claim_applications SET claim_status='pending_review',control_status='verified',version=version+1,updated_at=statement_timestamp() WHERE id=$1").bind(claim.id).execute(&mut *tx).await.map_err(StorageError::from)?;
    claim
        .audit(&mut tx, ctx, "complete_orcid", claim.version + 1)
        .await?;
    let reviewers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT public_id FROM accounts WHERE status='active' AND is_admin AND id<>$1 ORDER BY id",
    )
    .bind(attempt.account_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(StorageError::from)?;
    let event = Uuid::new_v4();
    for reviewer in reviewers {
        state
            .tx_services
            .notification
            .enqueue_in_app_and_email(
                &mut tx,
                NotificationEnqueueInput {
                    recipient_account_id: AccountId(reviewer),
                    event_id: event,
                    template_code: "claim_pending_review".into(),
                    target_kind: Some(object_kind::CLAIM.into()),
                    target_public_id: Some(id),
                    summary: "认领申请待审核".into(),
                    enqueue_email: true,
                },
            )
            .await?;
    }
    tx.commit().await.map_err(StorageError::from)?;
    Ok(())
}

async fn callback(
    State(state): State<AppState>,
    Auth(ctx): Auth,
    query: Result<Query<OrcidCallback>, QueryRejection>,
) -> Result<Response, AppError> {
    let channel = Channel::configured(&state)?;
    let params = input::query(query)?;
    let endpoint = format!("{}/oauth/token", channel.origin);
    complete(&state, &ctx, channel, params, &endpoint).await
}

async fn complete(
    state: &AppState,
    ctx: &RequestContext,
    channel: Channel<'_>,
    params: OrcidCallback,
    endpoint: &str,
) -> Result<Response, AppError> {
    let (id, attempt) = reserve(state, ctx, &sha256_hex(params.state.as_bytes()), &channel).await?;
    let result = async {
        let orcid = exchange(&channel, &params.code, endpoint).await?;
        finish(state, ctx, id, &attempt, &orcid).await
    }
    .await;
    if let Err(error) = result {
        sqlx::query("UPDATE orcid_oauth_states SET status=CASE WHEN expires_at<=clock_timestamp() THEN 'expired' ELSE 'failed' END,updated_at=statement_timestamp() WHERE id=$1 AND status='exchanging'").bind(attempt.id).execute(&state.pool).await.map_err(StorageError::from)?;
        return Err(error);
    }
    let mut result = channel.result_base;
    result.set_path(&format!(
        "{}/console/claims/{id}",
        result.path().trim_end_matches('/')
    ));
    result.query_pairs_mut().append_pair("orcid", "completed");
    Ok(redirect(&result))
}
