use crate::input::{
    CreateClaim, Email, ManualProof, Material, SupplementClaim, Validate, Withdraw,
};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::Sha256;
use share_core::{AppError, AppState, RequestContext, tx_handoffs::NotificationEnqueueInput};
use share_domain::{AuditResult, ClaimId, ClaimStatus, ControlChannel, outbox_events::object_kind};
use share_storage::{AuditLogInput, PgTx, StorageError, VerifiedSession, record_audit_in_tx};
use sqlx::FromRow;
use uuid::Uuid;

mod decision;
mod email;
mod portal;
pub(crate) use portal::publish_unclaimed;

const VIEW: &str = include_str!("claim_view.sql");
const OPEN: [&str; 4] = [
    "submitted",
    "verifying",
    "pending_review",
    "needs_supplement",
];

#[derive(FromRow, Serialize, Debug)]
pub struct ClaimView {
    pub id: Uuid,
    pub account_id: Uuid,
    pub scholar_id: Uuid,
    pub scholar_name: String,
    pub scholar_organization_name: Option<String>,
    pub applicant_username: String,
    pub applicant_display_name: String,
    pub applicant_email_masked: String,
    pub verification_channel: String,
    pub claim_status: String,
    pub control_status: String,
    pub version: i64,
    pub evidence_version: i64,
    pub control_channel: String,
    pub materials: Value,
    pub proof_expires_at: Option<DateTime<Utc>>,
    pub reason: Option<String>,
    pub multi_portal_reason: Option<String>,
    pub ownership_conflict: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub manual_verification_requested_at: Option<DateTime<Utc>>,
    pub manual_verification_requested_by: Option<Uuid>,
}

#[derive(Debug)]
pub enum WriteResult<T = Box<ClaimView>> {
    Applied(T),
    Conflict { code: &'static str, details: Value },
}

impl<T: Serialize> WriteResult<T> {
    pub(crate) fn into_json(self) -> WriteResult<Value> {
        match self {
            Self::Applied(item) => WriteResult::Applied(json!(item)),
            Self::Conflict { code, details } => WriteResult::Conflict { code, details },
        }
    }
}

impl From<ClaimView> for WriteResult {
    fn from(view: ClaimView) -> Self {
        Self::Applied(Box::new(view))
    }
}

fn db(error: sqlx::Error) -> AppError {
    StorageError::from(error).into()
}
fn missing() -> AppError {
    AppError::NotFound("认领申请不可见".into())
}
fn channel_name(channel: ControlChannel) -> &'static str {
    match channel {
        ControlChannel::Email => "email",
        ControlChannel::Manual => "manual",
        ControlChannel::Orcid => "orcid",
    }
}

pub(crate) async fn expire_proofs(
    tx: &mut PgTx<'_>,
    actor: Option<&VerifiedSession>,
    id: Option<ClaimId>,
) -> Result<usize, AppError> {
    let has_expired: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM claim_applications AS claim
            WHERE claim.claim_status='pending_review' AND ($1::uuid IS NULL OR claim.public_id=$1)
              AND ($3::bigint IS NULL OR CASE WHEN $2 AND $1::uuid IS NULL THEN claim.applicant_account_id<>$3 ELSE $2 OR claim.applicant_account_id=$3 END)
              AND NOT EXISTS (SELECT 1 FROM control_proofs proof WHERE proof.claim_id=claim.id
                  AND proof.account_id=claim.applicant_account_id AND proof.evidence_version=claim.evidence_version
                  AND proof.invalidated_at IS NULL AND proof.expires_at>statement_timestamp())
         )",
    )
    .bind(id.map(|claim| claim.0))
    .bind(actor.is_some_and(|session| session.is_admin))
    .bind(actor.map(|session| session.account_db_id))
    .fetch_one(&mut **tx)
    .await
    .map_err(db)?;
    if !has_expired {
        return Ok(0);
    }
    let expired: Vec<(Uuid,i64)> = sqlx::query_as(
        "UPDATE claim_applications AS claim
         SET claim_status='needs_supplement', control_status='expired', reason='控制证明已过期，请重新验证', version=version+1, updated_at=statement_timestamp()
         WHERE claim_status='pending_review' AND ($1::uuid IS NULL OR public_id=$1)
           AND ($3::bigint IS NULL OR CASE WHEN $2 AND $1::uuid IS NULL THEN applicant_account_id<>$3 ELSE $2 OR applicant_account_id=$3 END)
           AND NOT EXISTS (SELECT 1 FROM control_proofs proof WHERE proof.claim_id=claim.id
               AND proof.account_id=claim.applicant_account_id AND proof.evidence_version=claim.evidence_version
               AND proof.invalidated_at IS NULL AND proof.expires_at>statement_timestamp())
         RETURNING public_id, version"
    ).bind(id.map(|claim| claim.0)).bind(actor.is_some_and(|session| session.is_admin)).bind(actor.map(|session| session.account_db_id)).fetch_all(&mut **tx).await.map_err(db)?;
    let count = expired.len();
    let request_id = Uuid::new_v4().to_string();
    for (target, version) in expired {
        record_audit_in_tx(
            tx,
            AuditLogInput {
                actor_kind: "system",
                actor_account_db_id: None,
                operator_id: None,
                operation_id: "expire_claim_proof",
                target_kind: object_kind::CLAIM,
                target_public_id: Some(target),
                result: AuditResult::Succeeded,
                before_version: Some(version - 1),
                after_version: Some(version),
                reason: Some("CONTROL_PROOF_EXPIRED"),
                request_id: &request_id,
                details: json!({}),
            },
        )
        .await?;
    }
    Ok(count)
}

pub async fn get(
    tx: &mut PgTx<'_>,
    actor: &VerifiedSession,
    id: ClaimId,
) -> Result<ClaimView, AppError> {
    expire_proofs(tx, Some(actor), Some(id)).await?;
    sqlx::query_as(&format!(
        "{VIEW} WHERE claim.public_id=$1 AND (claim.applicant_account_id=$2 OR $3)"
    ))
    .bind(id.0)
    .bind(actor.account_db_id)
    .bind(actor.is_admin)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)?
    .ok_or_else(missing)
}

#[derive(serde::Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PagePosition {
    pub created_at: DateTime<Utc>,
    pub id: Uuid,
    pub first_page_total: i64,
}

pub struct ClaimPage {
    pub items: Vec<ClaimView>,
    pub next: Option<PagePosition>,
    pub total: i64,
}

pub async fn list(
    tx: &mut PgTx<'_>,
    actor: &VerifiedSession,
    status: Option<ClaimStatus>,
    size: u8,
    after: Option<PagePosition>,
) -> Result<ClaimPage, AppError> {
    if !(1..=50).contains(&size) {
        return Err(AppError::Unprocessable {
            code: "INVALID_INPUT",
            message: "分页大小须为 1 至 50".into(),
        });
    }
    let status = status.map(|status| json!(status));
    expire_proofs(tx, Some(actor), None).await?;
    let filter = " WHERE ((NOT $2 AND visible.account_id=$1) OR ($2 AND visible.account_id<>$1)) AND ($3::text IS NULL OR visible.claim_status=$3)";
    let status = status.as_ref().and_then(Value::as_str);
    let first_page_total = after.as_ref().map(|pos| pos.first_page_total);
    let computed_total = if let Some(total) = first_page_total {
        total
    } else {
        sqlx::query_scalar(
            "SELECT count(*) FROM claim_applications
             WHERE ((NOT $2 AND applicant_account_id=$1) OR ($2 AND applicant_account_id<>$1))
               AND ($3::text IS NULL OR claim_status=$3)",
        )
        .bind(actor.account_db_id)
        .bind(actor.is_admin)
        .bind(status)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?
    };
    let mut items: Vec<ClaimView> = sqlx::query_as(&format!("SELECT visible.* FROM ({VIEW}) visible {filter}
        AND ($4::timestamptz IS NULL OR visible.created_at<$4 OR (visible.created_at=$4 AND visible.id>$5))
        ORDER BY visible.created_at DESC,visible.id ASC LIMIT $6"))
        .bind(actor.account_public_id.0).bind(actor.is_admin).bind(status).bind(after.as_ref().map(|pos| pos.created_at)).bind(after.map(|pos| pos.id)).bind(i64::from(size)+1).fetch_all(&mut **tx).await.map_err(db)?;
    let total = computed_total;
    let next = if items.len() > usize::from(size) {
        items.pop();
        items.last().map(|item| PagePosition {
            created_at: item.created_at,
            id: item.id,
            first_page_total: total,
        })
    } else {
        None
    };
    Ok(ClaimPage { items, total, next })
}

#[derive(FromRow)]
struct LockedClaim {
    id: i64,
    applicant_account_id: i64,
    version: i64,
    evidence_version: i64,
    claim_status: String,
    control_channel: String,
    materials: Value,
    multi_portal_reason: Option<String>,
}

struct Change<'a> {
    operation: &'static str,
    target_kind: &'static str,
    target: Uuid,
    before: Option<i64>,
    after: Option<i64>,
    failure: Option<&'a str>,
    details: Value,
}

pub struct ClaimWriter<'a> {
    state: &'a AppState,
    actor: &'a VerifiedSession,
    request_id: &'a str,
}

impl<'a> ClaimWriter<'a> {
    pub fn new(state: &'a AppState, context: &'a RequestContext) -> Result<Self, AppError> {
        Ok(Self {
            state,
            actor: context.require_session()?,
            request_id: &context.request_id,
        })
    }

    async fn audit(&self, tx: &mut PgTx<'_>, mut change: Change<'_>) -> Result<(), AppError> {
        change.details["actor_role"] = json!(if self.actor.is_admin { "admin" } else { "user" });
        record_audit_in_tx(
            tx,
            AuditLogInput {
                actor_kind: "account",
                actor_account_db_id: Some(self.actor.account_db_id),
                operator_id: None,
                operation_id: change.operation,
                target_kind: change.target_kind,
                target_public_id: Some(change.target),
                result: if change.failure.is_some() {
                    AuditResult::Failed
                } else {
                    AuditResult::Succeeded
                },
                before_version: change.before,
                after_version: change.after,
                reason: change.failure,
                request_id: self.request_id,
                details: change.details,
            },
        )
        .await?;
        Ok(())
    }

    async fn notify(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        template: &str,
        summary: &str,
    ) -> Result<(), AppError> {
        self.state
            .tx_services
            .notification
            .enqueue_in_app_and_email(
                tx,
                NotificationEnqueueInput {
                    recipient_account_id: self.actor.account_public_id,
                    event_id: Uuid::new_v4(),
                    template_code: template.to_owned(),
                    target_kind: Some(object_kind::CLAIM.into()),
                    target_public_id: Some(id.0),
                    summary: summary.to_owned(),
                    enqueue_email: true,
                },
            )
            .await?;
        Ok(())
    }

    fn email_tag(
        &self,
        id: ClaimId,
        channel: ControlChannel,
        email: Option<&Email>,
    ) -> Option<String> {
        let email = email.filter(|_| channel == ControlChannel::Email)?;
        let mut mac = Hmac::<Sha256>::new_from_slice(self.state.config.app_secret.as_bytes())
            .expect("HMAC accepts any key length");
        mac.update(b"claim-email-v1\0");
        mac.update(id.0.as_bytes());
        mac.update(email.as_str().as_bytes());
        Some(hex::encode(mac.finalize().into_bytes()))
    }

    pub async fn create(
        &self,
        tx: &mut PgTx<'_>,
        input: &CreateClaim,
    ) -> Result<WriteResult, AppError> {
        input.validate()?;
        let scholar: i64 = sqlx::query_scalar("SELECT id FROM scholars WHERE public_id=$1 AND publication_status='published' FOR UPDATE")
            .bind(input.scholar_id.0).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(|| AppError::NotFound("学者门户不可见".into()))?;
        let bound: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM ownership_bindings WHERE scholar_id=$1 AND status='active')").bind(scholar).fetch_one(&mut **tx).await.map_err(db)?;
        let existing: Option<Uuid> = sqlx::query_scalar("SELECT public_id FROM claim_applications WHERE scholar_id=$1 AND applicant_account_id=$2 AND claim_status=ANY($3)")
            .bind(scholar).bind(self.actor.account_db_id).bind(&OPEN[..]).fetch_optional(&mut **tx).await.map_err(db)?;
        let conflict = if bound {
            Some((
                "PORTAL_ALREADY_CLAIMED",
                json!({"scholar_id":input.scholar_id,"operation_id":"create_ownership_dispute"}),
            ))
        } else {
            existing.map(|id| ("EXISTING_PENDING_CLAIM", json!({"claim_id":id})))
        };
        if let Some((code, details)) = conflict {
            self.audit(
                tx,
                Change {
                    operation: "create_claim",
                    target_kind: object_kind::SCHOLAR,
                    target: input.scholar_id.0,
                    before: None,
                    after: None,
                    failure: Some(code),
                    details: json!({}),
                },
            )
            .await?;
            return Ok(WriteResult::Conflict { code, details });
        }
        if input.multi_portal_reason.is_none() && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM ownership_bindings WHERE account_id=$1 AND status='active')").bind(self.actor.account_db_id).fetch_one(&mut **tx).await.map_err(db)? {
            return Err(AppError::Unprocessable { code:"MISSING_MULTI_PORTAL_REASON",message:"已有有效绑定，请说明认领另一门户的理由".into() });
        }
        let id = ClaimId(sqlx::query_scalar("INSERT INTO claim_applications (scholar_id,applicant_account_id,control_channel,materials,multi_portal_reason) VALUES ($1,$2,$3,$4,$5) RETURNING public_id")
            .bind(scholar).bind(self.actor.account_db_id).bind(channel_name(input.control_channel)).bind(json!(input.materials)).bind(&input.multi_portal_reason).fetch_one(&mut **tx).await.map_err(db)?);
        let details = self.evidence_details(id, 1, input.control_channel, input.email.as_ref());
        self.audit(
            tx,
            Change {
                operation: "create_claim",
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: None,
                after: Some(1),
                failure: None,
                details,
            },
        )
        .await?;
        self.notify(tx, id, "claim_created", "认领申请已提交")
            .await?;
        get(tx, self.actor, id).await.map(WriteResult::from)
    }

    fn evidence_details(
        &self,
        id: ClaimId,
        version: i64,
        channel: ControlChannel,
        email: Option<&Email>,
    ) -> Value {
        let mut details = json!({"evidence_version":version});
        if let Some(tag) = self.email_tag(id, channel, email) {
            details["email_tag"] = json!(tag);
        }
        details
    }

    async fn lock_owned(&self, tx: &mut PgTx<'_>, id: ClaimId) -> Result<LockedClaim, AppError> {
        sqlx::query_as("SELECT id,applicant_account_id,version,evidence_version,claim_status,control_channel,materials,multi_portal_reason FROM claim_applications WHERE public_id=$1 AND applicant_account_id=$2 FOR UPDATE")
            .bind(id.0).bind(self.actor.account_db_id).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(missing)
    }

    async fn guard(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        row: &LockedClaim,
        expected: i64,
        operation: &'static str,
        states: &[&str],
    ) -> Result<Option<WriteResult>, AppError> {
        let code = if row.version != expected {
            "VERSION_CONFLICT"
        } else if !states.contains(&row.claim_status.as_str()) {
            "STATE_CONFLICT"
        } else {
            return Ok(None);
        };
        self.audit(
            tx,
            Change {
                operation,
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: Some(row.version),
                after: Some(row.version),
                failure: Some(code),
                details: json!({}),
            },
        )
        .await?;
        Ok(Some(WriteResult::Conflict {
            code,
            details: json!({"current_version":row.version}),
        }))
    }

    async fn same_evidence(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        row: &LockedClaim,
        channel: ControlChannel,
        items: &[Material],
        email: Option<&Email>,
    ) -> Result<bool, AppError> {
        if row.control_channel != channel_name(channel) || row.materials != json!(items) {
            return Ok(false);
        }
        let Some(tag) = self.email_tag(id, channel, email) else {
            return Ok(true);
        };
        self.matches_email_tag(tx, id, row, &tag).await
    }

    async fn matches_email_tag(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        row: &LockedClaim,
        tag: &str,
    ) -> Result<bool, AppError> {
        let stored: Option<String> = sqlx::query_scalar("SELECT details->>'email_tag' FROM audit_logs WHERE target_kind='claim' AND target_public_id=$1 AND operation_id IN ('create_claim','supplement_claim') AND result='succeeded' AND details->>'evidence_version'=$2 AND details ? 'email_tag' ORDER BY id DESC LIMIT 1")
            .bind(id.0).bind(row.evidence_version.to_string()).fetch_optional(&mut **tx).await.map_err(db)?;
        Ok(stored.as_deref() == Some(tag))
    }

    pub async fn record_manual_proof(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        input: &ManualProof,
    ) -> Result<WriteResult, AppError> {
        if !self.actor.is_admin {
            return Err(AppError::Forbidden("需要管理员权限".into()));
        }
        let row: LockedClaim = sqlx::query_as("SELECT id,applicant_account_id,version,evidence_version,claim_status,control_channel,materials,multi_portal_reason FROM claim_applications WHERE public_id=$1 FOR UPDATE")
            .bind(id.0).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(missing)?;
        if row.applicant_account_id == self.actor.account_db_id {
            return Err(AppError::Forbidden("申请人须由其他管理员核实".into()));
        }
        let verified_at: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
        input.validate_at(verified_at)?;
        if let Some(conflict) = self
            .guard(
                tx,
                id,
                &row,
                input.expected_version,
                "record_manual_proof",
                &["submitted", "verifying", "needs_supplement"],
            )
            .await?
        {
            return Ok(conflict);
        }
        if row.evidence_version != input.evidence_version {
            let details = json!({"current_evidence_version":row.evidence_version});
            self.audit(
                tx,
                Change {
                    operation: "record_manual_proof",
                    target_kind: object_kind::CLAIM,
                    target: id.0,
                    before: Some(row.version),
                    after: Some(row.version),
                    failure: Some("VERSION_CONFLICT"),
                    details: details.clone(),
                },
            )
            .await?;
            return Ok(WriteResult::Conflict {
                code: "VERSION_CONFLICT",
                details,
            });
        }
        let materials: Vec<Material> =
            serde_json::from_value(row.materials).map_err(|_| AppError::Unprocessable {
                code: "INVALID_INPUT",
                message: "申请材料不完整".into(),
            })?;
        crate::input::materials(&materials)?;
        let summary = json!({"contact_method":input.contact_method,"public_source_url":input.public_source_url,"checked_at":input.checked_at,"note":input.note});
        sqlx::query("INSERT INTO control_proofs(claim_id,account_id,evidence_version,channel,summary,verifier_account_id,verified_at,expires_at) VALUES($1,$2,$3,'manual',$4,$5,$6,$6::timestamptz+interval '168 hours')")
            .bind(row.id).bind(row.applicant_account_id).bind(row.evidence_version).bind(summary).bind(self.actor.account_db_id).bind(verified_at).execute(&mut **tx).await.map_err(db)?;
        sqlx::query("UPDATE claim_applications SET claim_status='pending_review',control_status='manual_verified',manual_requested_at=$2,manual_requested_by=$3,reason=NULL,updated_at=$2,version=version+1 WHERE id=$1")
            .bind(row.id).bind(verified_at).bind(self.actor.account_db_id).execute(&mut **tx).await.map_err(db)?;
        self.audit(
            tx,
            Change {
                operation: "record_manual_proof",
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: Some(row.version),
                after: Some(row.version + 1),
                failure: None,
                details: json!({"evidence_version":row.evidence_version}),
            },
        )
        .await?;
        get(tx, self.actor, id).await.map(WriteResult::from)
    }

    pub async fn supplement(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        input: &SupplementClaim,
    ) -> Result<WriteResult, AppError> {
        let row = self.lock_owned(tx, id).await?;
        input.validate()?;
        if let Some(conflict) = self
            .guard(
                tx,
                id,
                &row,
                input.expected_version,
                "supplement_claim",
                &OPEN,
            )
            .await?
        {
            return Ok(conflict);
        }
        let reason_changed = input
            .multi_portal_reason
            .as_ref()
            .is_some_and(|reason| Some(reason) != row.multi_portal_reason.as_ref());
        let same_evidence = self
            .same_evidence(
                tx,
                id,
                &row,
                input.control_channel,
                &input.materials,
                input.email.as_ref(),
            )
            .await?;
        if same_evidence && !reason_changed {
            return get(tx, self.actor, id).await.map(WriteResult::from);
        }
        if same_evidence {
            // 只补充多门户理由时，保留仍在有效期内的控制证明。
            sqlx::query(
                "UPDATE claim_applications c SET multi_portal_reason=$2,version=version+1,
                    updated_at=clock_timestamp(),
                    claim_status=CASE WHEN claim_status='needs_supplement' AND EXISTS (
                        SELECT FROM control_proofs p WHERE p.claim_id=c.id
                        AND p.account_id=c.applicant_account_id AND p.evidence_version=c.evidence_version
                        AND p.invalidated_at IS NULL AND p.expires_at>clock_timestamp()
                    ) THEN 'pending_review' ELSE claim_status END WHERE c.id=$1",
            )
            .bind(row.id)
            .bind(&input.multi_portal_reason)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        } else {
            invalidate(tx, row.id).await?;
            sqlx::query(
                "UPDATE claim_applications SET materials=$2,control_channel=$3,
                    multi_portal_reason=coalesce($4,multi_portal_reason),
                    claim_status='verifying',control_status='unverified',
                    manual_requested_at=NULL,manual_requested_by=NULL,
                    evidence_version=evidence_version+1,version=version+1,updated_at=clock_timestamp()
                 WHERE id=$1",
            )
            .bind(row.id)
            .bind(json!(input.materials))
            .bind(channel_name(input.control_channel))
            .bind(&input.multi_portal_reason)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        }
        let details = self.evidence_details(
            id,
            row.evidence_version + i64::from(!same_evidence),
            input.control_channel,
            input.email.as_ref(),
        );
        self.audit(
            tx,
            Change {
                operation: "supplement_claim",
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: Some(row.version),
                after: Some(row.version + 1),
                failure: None,
                details,
            },
        )
        .await?;
        get(tx, self.actor, id).await.map(WriteResult::from)
    }

    pub async fn withdraw(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        input: &Withdraw,
    ) -> Result<WriteResult, AppError> {
        let row = self.lock_owned(tx, id).await?;
        input.validate()?;
        if let Some(conflict) = self
            .guard(
                tx,
                id,
                &row,
                input.expected_version,
                "withdraw_claim",
                &OPEN,
            )
            .await?
        {
            return Ok(conflict);
        }
        invalidate(tx, row.id).await?;
        sqlx::query("UPDATE claim_applications SET claim_status='withdrawn',control_status='unverified',version=version+1,updated_at=clock_timestamp() WHERE id=$1").bind(row.id).execute(&mut **tx).await.map_err(db)?;
        self.audit(
            tx,
            Change {
                operation: "withdraw_claim",
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: Some(row.version),
                after: Some(row.version + 1),
                failure: None,
                details: json!({}),
            },
        )
        .await?;
        self.notify(tx, id, "claim_withdrawn", "认领申请已撤回")
            .await?;
        get(tx, self.actor, id).await.map(WriteResult::from)
    }
}

async fn invalidate(tx: &mut PgTx<'_>, claim: i64) -> Result<(), AppError> {
    invalidate_challenges(tx, claim).await?;
    sqlx::query("UPDATE control_proofs SET invalidated_at=clock_timestamp() WHERE claim_id=$1 AND invalidated_at IS NULL")
        .bind(claim).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

async fn invalidate_challenges(tx: &mut PgTx<'_>, claim: i64) -> Result<(), AppError> {
    for statement in [
        "UPDATE claim_email_challenges SET invalidated_at=clock_timestamp() WHERE claim_id=$1 AND invalidated_at IS NULL AND consumed_at IS NULL",
        "UPDATE orcid_oauth_states SET status='failed',updated_at=clock_timestamp() WHERE claim_id=$1 AND status IN ('unused','exchanging')",
    ] {
        sqlx::query(statement)
            .bind(claim)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
    }
    Ok(())
}
