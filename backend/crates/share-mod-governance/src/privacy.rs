use crate::{
    change_requests::{Material, materials},
    common::*,
    review_cases::corrections::Correction,
};
use async_trait::async_trait;
use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, ClientIp, RequestContext, extract_idempotency_key, resolve_client_ip,
    tx_handoffs::NotificationEnqueueInput, verify_csrf_header,
};
use share_domain::{AccountId, AuditResult, ScholarId, outbox_events::PRIORITY_VISIBILITY_TIGHTEN};
use share_storage::{AuditLogInput, IdempotencyScope, PgTx, record_audit_in_tx, sha256_hex};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

static GUEST_PRIVACY_WINDOW: LazyLock<Mutex<HashMap<String, VecDeque<Instant>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn check_guest_privacy_rate_limit(
    headers: &HeaderMap,
    client_ip: Option<std::net::IpAddr>,
    trust_proxy_headers: bool,
) -> Result<()> {
    let resolved = resolve_client_ip(headers, client_ip, trust_proxy_headers).or_else(|| {
        if trust_proxy_headers {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .and_then(|s| s.parse::<std::net::IpAddr>().ok())
        } else {
            None
        }
    });
    // 遵循 DI02 fail-closed 原则：缺失来源 IP 时统一落入共享兜底桶，不可跳过限流。
    let key = resolved
        .map(|ip| ip.to_canonical().to_string())
        .unwrap_or_else(|| "unknown".to_string());
    const MAX_PER_MINUTE: usize = 10;
    let window = Duration::from_secs(60);
    let now = Instant::now();
    let mut map = GUEST_PRIVACY_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= 4096 {
        map.retain(|_, q| q.back().is_some_and(|t| now.duration_since(*t) < window));
    }
    let q = map.entry(key).or_default();
    while q.front().is_some_and(|t| now.duration_since(*t) >= window) {
        q.pop_front();
    }
    if q.len() >= MAX_PER_MINUTE {
        let retry = q
            .front()
            .map(|t| window.saturating_sub(now.duration_since(*t)).as_secs().max(1))
            .unwrap_or(60);
        return Err(AppError::rate_limited("个人信息异议提交过于频繁，请稍后重试", retry));
    }
    q.push_back(now);
    Ok(())
}

#[async_trait]
pub trait VerifiedContactMailer: Send + Sync {
    async fn send_withdraw_token(&self, request: Uuid, contact: &str, token: &str);
}

#[async_trait]
impl<F, Fut> VerifiedContactMailer for F
where
    F: Fn(Uuid, String, String) -> Fut + Send + Sync,
    Fut: Future<Output = ()> + Send,
{
    async fn send_withdraw_token(&self, request: Uuid, contact: &str, token: &str) {
        self(request, contact.to_owned(), token.to_owned()).await;
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submit {
    scholar_id: Uuid,
    privacy_request_type: String,
    contact_email: String,
    control_channel: String,
    materials: Vec<Material>,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Withdraw {
    expected_version: i64,
    withdraw_token: Option<String>,
    reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    expected_version: i64,
    decision: String,
    reason: String,
    patch: Option<Vec<FieldPatch>>,
}

impl Decision {
    fn status(&self, kind: &str) -> Result<&'static str> {
        let correction = self.decision == "approve" && kind == "correct_profile";
        check(
            self.patch.is_some() == correction
                && self
                    .patch
                    .as_ref()
                    .is_none_or(|items| (1..=30).contains(&items.len())),
        )?;
        match self.decision.as_str() {
            "approve" => Ok("approved"),
            "reject" => Ok("rejected"),
            _ => Err(invalid("隐私异议决定无效")),
        }
    }
}

fn contact_email(raw: &str) -> Result<String> {
    let email = raw.trim().to_lowercase();
    let (local, domain) = email
        .split_once('@')
        .ok_or_else(|| invalid("联系邮箱格式错误"))?;
    check(
        email.len() <= 254
            && !email.contains(char::is_whitespace)
            && !local.is_empty()
            && local.len() <= 64
            && !local.starts_with('.')
            && !local.ends_with('.')
            && !local.contains("..")
            && local.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&byte)
            })
            && domain.contains('.')
            && domain.split('.').all(|part| {
                !part.is_empty()
                    && part.len() <= 63
                    && !part.starts_with('-')
                    && !part.ends_with('-')
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            }),
    )?;
    Ok(email)
}

struct Actor<'a> {
    account: Option<i64>,
    request_id: &'a str,
    actor_key: String,
    key: String,
    hash: String,
}

impl<'a> Actor<'a> {
    fn new(
        context: &'a RequestContext,
        headers: &HeaderMap,
        guest: &str,
        body: &Value,
    ) -> Result<Self> {
        let actor_key = if let Some(session) = &context.session {
            verify_csrf_header(headers, session)?;
            format!("acc:{}", session.account_public_id.0)
        } else {
            format!("guest:{}", sha256_hex(guest.as_bytes()))
        };
        Ok(Self {
            account: context
                .session
                .as_ref()
                .map(|session| session.account_db_id),
            actor_key,
            request_id: &context.request_id,
            key: extract_idempotency_key(headers)?,
            hash: sha256_hex(body.to_string().as_bytes()),
        })
    }

    fn scope<'scope>(
        &'scope self,
        operation_id: &'scope str,
        target_id: &'scope str,
    ) -> IdempotencyScope<'scope> {
        IdempotencyScope {
            actor_key: &self.actor_key,
            operation_id,
            target_id,
            idempotency_key: &self.key,
            request_hash: &self.hash,
        }
    }

    async fn audit(
        &self,
        tx: &mut PgTx<'_>,
        operation_id: &str,
        id: Uuid,
        before: i64,
        reason: Option<&str>,
    ) -> Result<Uuid> {
        Ok(record_audit_in_tx(
            tx,
            AuditLogInput {
                actor_kind: if self.account.is_some() {
                    "account"
                } else {
                    "system"
                },
                actor_account_db_id: self.account,
                operator_id: None,
                operation_id,
                target_kind: "privacy_request",
                target_public_id: Some(id),
                result: AuditResult::Succeeded,
                before_version: (before > 0).then_some(before),
                after_version: Some(before + 1),
                reason,
                request_id: self.request_id,
                details: json!({}),
            },
        )
        .await?)
    }
}

#[derive(sqlx::FromRow)]
struct RequestRow {
    view: Value,
    requester_account_id: Option<i64>,
    requester: Option<Uuid>,
    scholar: Uuid,
    withdraw_token_hash: Option<String>,
    version: i64,
    status: String,
    request_type: String,
}

impl RequestRow {
    fn submitted(&self, version: i64) -> Result<()> {
        if self.version != version || self.status != "submitted" {
            return Err(conflict());
        }
        Ok(())
    }
}

async fn read(tx: &mut PgTx<'_>, id: Uuid, lock: bool) -> Result<RequestRow> {
    let mut sql="SELECT p.requester_account_id,u.public_id requester,s.public_id scholar,p.withdraw_token_hash,p.version,p.status,p.request_type,
        jsonb_build_object('id',p.public_id,'scholar_name',s.name,
        'applicant_username',u.username,'applicant_display_name',u.display_name,'scholar_id',s.public_id,'type',p.request_type,'status',p.status,'decision',p.decision,
        'reason',coalesce(p.review_comment,p.reason),'materials',CASE WHEN p.materials_purged_at IS NULL THEN p.materials ELSE '[]'::jsonb END,
        'version',p.version,'created_at',p.created_at) AS view FROM privacy_requests p JOIN scholars s ON s.id=p.scholar_id
        LEFT JOIN accounts u ON u.id=p.requester_account_id WHERE p.public_id=$1".to_owned();
    if lock {
        sql.push_str(" FOR UPDATE OF p");
    }
    sqlx::query_as(&sql)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)
}

async fn notify(
    tx: &mut PgTx<'_>,
    state: &AppState,
    id: Uuid,
    event_id: Uuid,
    recipient_account_id: AccountId,
    submitted: bool,
) -> Result<()> {
    let (code, summary) = if submitted {
        ("privacy_request_submitted", "有新的个人信息异议待审核")
    } else {
        ("privacy_request_decided", "个人信息异议已处理")
    };
    state
        .tx_services
        .notification
        .enqueue_in_app_and_email(
            tx,
            NotificationEnqueueInput {
                recipient_account_id,
                event_id,
                template_code: code.into(),
                target_kind: Some("privacy_request".into()),
                target_public_id: Some(id),
                summary: summary.into(),
                enqueue_email: true,
            },
        )
        .await?;
    Ok(())
}

pub async fn submit_privacy_request(
    State(state): State<AppState>,
    Auth(context): Auth,
    headers: HeaderMap,
    client_ip: Option<Extension<ClientIp>>,
    mailer: Option<Extension<Arc<dyn VerifiedContactMailer>>>,
    StrictJson(input, body): StrictJson<Submit>,
) -> Reply {
    let operation = "submit_privacy_request";
    if context.session.is_none() {
        check_guest_privacy_rate_limit(
            &headers,
            client_ip.and_then(|Extension(ip)| ip.0),
            state.config.trust_proxy_headers,
        )?;
    }
    let contact = contact_email(&input.contact_email)?;
    let actor = Actor::new(&context, &headers, &contact, &body)?;
    check(
        matches!(
            input.privacy_request_type.as_str(),
            "hide_portal" | "correct_profile" | "other"
        ) && matches!(input.control_channel.as_str(), "email" | "orcid" | "manual"),
    )?;
    text(&input.reason, 1000)?;
    materials(&input.materials)?;
    let mut delivery = None;
    let reply=run_idempotent(&state.pool,actor.scope(operation,&input.scholar_id.to_string()),StatusCode::CREATED,async |tx| {
        let (scholar,status):(i64,String)=sqlx::query_as("SELECT id,publication_status FROM scholars WHERE public_id=$1 FOR SHARE").bind(input.scholar_id).fetch_one(&mut **tx).await.map_err(db)?;
        if matches!(status.as_str(),"rejected"|"merged"){return Err(conflict());}
        let token=actor.account.is_none().then(||format!("{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple()));
        let id=sqlx::query_scalar("INSERT INTO privacy_requests(scholar_id,requester_account_id,request_type,contact_email,control_channel,materials,reason,withdraw_token_hash)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING public_id")
            .bind(scholar).bind(actor.account).bind(&input.privacy_request_type).bind(&contact).bind(&input.control_channel).bind(&body["materials"]).bind(&input.reason)
            .bind(token.as_ref().map(|secret|sha256_hex(secret.as_bytes()))).fetch_one(&mut **tx).await.map_err(db)?;
        let event=actor.audit(tx,operation,id,0,None).await?;
        let reviewers:Vec<Uuid>=sqlx::query_scalar("SELECT public_id FROM accounts u WHERE is_admin AND status='active' AND id IS DISTINCT FROM $1
            AND NOT EXISTS(SELECT FROM ownership_bindings WHERE account_id=u.id AND scholar_id=$2 AND status='active')")
            .bind(actor.account).bind(scholar).fetch_all(&mut **tx).await.map_err(db)?;
        for reviewer in reviewers {notify(tx,&state,id,event,AccountId(reviewer),true).await?;}
        delivery=token.map(|secret|(id,secret));
        Ok(read(tx,id,false).await?.view)
    }).await?;
    if let (Some(Extension(sender)), Some((id, token))) = (mailer, delivery) {
        sender.send_withdraw_token(id, &contact, &token).await;
    }
    Ok(reply)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    status: Option<String>,
    page_size: Option<i64>,
}

pub async fn list_requests(
    State(state): State<AppState>,
    Auth(context): Auth,
    Filters(query): Filters<ListQuery>,
) -> Result<Json<Value>> {
    let actor = context.require_admin()?.account_db_id;
    let status = query.status.as_deref().unwrap_or("submitted");
    check(matches!(
        status,
        "submitted" | "approved" | "rejected" | "withdrawn"
    ))?;
    let size = query.page_size.unwrap_or(20);
    check((1..=50).contains(&size))?;
    let rows: Vec<(Value, i64)> = sqlx::query_as(
        "SELECT jsonb_build_object('id',p.public_id,'scholar_name',s.name,
        'applicant_username',u.username,'applicant_display_name',u.display_name,'version',p.version,'status',p.status,
            'target_type','scholar','target_id',s.public_id,'request_kind',p.request_type,
            'created_at',p.created_at), count(*) OVER ()
         FROM privacy_requests p JOIN scholars s ON s.id=p.scholar_id
         LEFT JOIN accounts u ON u.id=p.requester_account_id
         WHERE p.status=$1 AND p.requester_account_id IS DISTINCT FROM $2
           AND NOT EXISTS (SELECT FROM ownership_bindings b WHERE b.scholar_id=p.scholar_id
                           AND b.account_id=$2 AND b.status='active')
         ORDER BY p.created_at,p.id LIMIT $3",
    )
    .bind(status)
    .bind(actor)
    .bind(size)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    let total = rows.first().map_or(0, |row| row.1);
    let items: Vec<_> = rows.into_iter().map(|row| row.0).collect();
    Ok(Json(json!({"items":items,"total":total})))
}

pub async fn get_privacy_request(
    State(state): State<AppState>,
    Auth(context): Auth,
    Id(id): Id,
) -> Result<Json<Value>> {
    let session = context.require_session()?;
    let mut tx = state.pool.begin().await.map_err(db)?;
    let row = read(&mut tx, id, false).await?;
    if row.requester_account_id != Some(session.account_db_id) {
        if !session.is_admin {
            return Err(AppError::NotFound("对象不存在".into()));
        }
        recuse(&mut tx, session.account_db_id, row.scholar).await?;
    }
    tx.commit().await.map_err(db)?;
    Ok(Json(row.view))
}

pub async fn withdraw_privacy_request(
    State(state): State<AppState>,
    Auth(context): Auth,
    headers: HeaderMap,
    Id(id): Id,
    StrictJson(input, body): StrictJson<Withdraw>,
) -> Reply {
    let operation = "withdraw_privacy_request";
    let token = input.withdraw_token.as_deref().unwrap_or_default();
    let actor = Actor::new(&context, &headers, token, &body)?;
    check_version(Some(id), input.expected_version)?;
    if let Some(reason) = &input.reason {
        text(reason, 1000)?;
    }
    check(!body["reason"].is_null() || body.get("reason").is_none())?;
    run_idempotent(&state.pool,actor.scope(operation,&id.to_string()),StatusCode::OK,async |tx| {
        let row=read(tx,id,true).await?;
        if row.requester_account_id!=actor.account || (actor.account.is_none() && (!(16..=128).contains(&token.len()) || row.withdraw_token_hash!=Some(sha256_hex(token.as_bytes())))) {
            return Err(AppError::Forbidden("无权撤回此异议".into()));
        }
        check(actor.account.is_none() || body.get("withdraw_token").is_none())?;
        row.submitted(input.expected_version)?;
        sqlx::query("UPDATE privacy_requests SET status='withdrawn',withdraw_token_hash=NULL,version=version+1,decided_at=now() WHERE public_id=$1").bind(id).execute(&mut **tx).await.map_err(db)?;
        actor.audit(tx,operation,id,row.version,input.reason.as_deref()).await?;
        Ok(read(tx,id,false).await?.view)
    }).await
}

pub async fn decide_privacy_request(
    admin: AdminWrite,
    Id(id): Id,
    StrictJson(input, body): StrictJson<Decision>,
) -> Reply {
    let operation = "decide_privacy_request";
    text(&input.reason, 1000)?;
    check_version(Some(id), input.expected_version)?;
    check(input.patch.is_some() == body.get("patch").is_some())?;
    admin.run(operation,Some(id),&body,async |tx| {
        let row=read(tx,id,true).await?;
        row.submitted(input.expected_version)?;
        ensure_not_same_account(admin.actor,row.requester_account_id)?;
        let scholar:Value=sqlx::query_scalar("SELECT to_jsonb(s) FROM scholars s WHERE public_id=$1 FOR UPDATE").bind(row.scholar).fetch_one(&mut **tx).await.map_err(db)?;
        recuse(tx,admin.actor,row.scholar).await?;
        let status=input.status(&row.request_type)?;
        let mut former_owner=None;
        if status=="approved" {
            if matches!(scholar["publication_status"].as_str(),Some("merged"|"rejected")){return Err(conflict());}
            if row.request_type=="hide_portal" {
                former_owner=admin.state.tx_services.binding.revoke_for_privacy_hide(tx,ScholarId(row.scholar)).await?;
                sqlx::query("UPDATE scholars SET publication_status='hidden',version=version+1,updated_at=now() WHERE public_id=$1").bind(row.scholar).execute(&mut **tx).await.map_err(db)?;
                emit(tx,Target::Scholar,row.scholar,PRIORITY_VISIBILITY_TIGHTEN,true).await?;
            } else if let Some(patches)=&input.patch {
                Correction{kind:Target::Scholar,id:row.scholar,row:scholar,admin:&admin,reason:&input.reason}.patch(tx,patches).await?;
            }
        }
        sqlx::query("UPDATE privacy_requests SET status=$2,decision=$3,applied_patch=$4,reviewer_account_id=$5,review_comment=$6,
            withdraw_token_hash=NULL,version=version+1,decided_at=now() WHERE public_id=$1")
            .bind(id).bind(status).bind(&input.decision).bind(body.get("patch")).bind(admin.actor).bind(&input.reason).execute(&mut **tx).await.map_err(db)?;
        let event=admin.audit(tx,operation,("privacy_request",id),row.version,&input.reason,json!({"decision":input.decision,"scholar_id":row.scholar,"type":row.request_type})).await?;
        if let Some(account)=row.requester {notify(tx,&admin.state,id,event,AccountId(account),false).await?;}
        if let Some(owner)=former_owner.filter(|owner|Some(owner.0)!=row.requester){notify(tx,&admin.state,id,event,owner,false).await?;}
        Ok(read(tx,id,false).await?.view)
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_approved_corrections_accept_a_nonempty_patch() {
        let mut decision: Decision = serde_json::from_value(
            json!({"decision":"approve","reason":"核实","expected_version":1}),
        )
        .unwrap();
        assert!(decision.status("correct_profile").is_err());
        assert_eq!(decision.status("other").unwrap(), "approved");
        decision.patch = Some(vec![]);
        assert!(decision.status("correct_profile").is_err());
        assert!(decision.status("hide_portal").is_err());
        decision.decision = "reject".into();
        assert!(decision.status("correct_profile").is_err());
        decision.patch = None;
        assert_eq!(decision.status("correct_profile").unwrap(), "rejected");
    }

    #[test]
    fn strict_privacy_fields_and_contact() {
        assert!(
            serde_json::from_value::<Withdraw>(json!({"expected_version":1,"requester_id":1}))
                .is_err()
        );
        assert_eq!(
            contact_email("Name@Example.org").unwrap(),
            "name@example.org"
        );
        for bad in [
            "@example.org",
            "a@b@c.org",
            "a..b@example.org",
            "a b@example.org",
            "a@.org",
        ] {
            assert!(contact_email(bad).is_err());
        }
    }

    #[test]
    fn guest_privacy_rate_limit_ignores_spoofed_headers_and_fails_closed() {
        let mut headers = HeaderMap::new();
        let peer: std::net::IpAddr = "198.51.100.42".parse().unwrap();
        // When trust_proxy_headers is false, rotating X-Real-IP must NOT bypass peer IP bucket.
        for i in 0..10 {
            headers.insert("x-real-ip", format!("203.0.113.{i}").parse().unwrap());
            assert!(check_guest_privacy_rate_limit(&headers, Some(peer), false).is_ok());
        }
        headers.insert("x-real-ip", "203.0.113.99".parse().unwrap());
        assert!(matches!(
            check_guest_privacy_rate_limit(&headers, Some(peer), false),
            Err(AppError::RateLimited { .. })
        ));

        // Missing IP must fail closed into the shared "unknown" bucket instead of bypassing.
        let empty = HeaderMap::new();
        for _ in 0..10 {
            assert!(check_guest_privacy_rate_limit(&empty, None, false).is_ok());
        }
        assert!(matches!(
            check_guest_privacy_rate_limit(&empty, None, false),
            Err(AppError::RateLimited { .. })
        ));
    }
}
