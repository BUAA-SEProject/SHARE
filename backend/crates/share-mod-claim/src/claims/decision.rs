use super::*;
use crate::input::{ClaimDecision, DecideClaim};
use share_domain::{
    AccountId, OutboxConsumer,
    outbox_events::{PRIORITY_NORMAL, event_type},
};
use share_storage::{OutboxEventInput, publish_outbox_in_tx};
use sqlx::Acquire;

impl ClaimDecision {
    fn allowed_states(&self) -> &'static [&'static str] {
        match self {
            Self::Approve => &["pending_review"],
            Self::Reject => &OPEN,
            Self::RequestSupplement => &["submitted", "verifying", "pending_review"],
        }
    }
}

impl ClaimWriter<'_> {
    pub(crate) async fn audit_denied_review(
        &self,
        operation: &'static str,
        target: Option<Uuid>,
        reason: &'static str,
    ) -> Result<(), AppError> {
        let mut tx = self.state.pool.begin().await.map_err(db)?;
        share_storage::record_audit_in_tx(
            &mut tx,
            AuditLogInput {
                actor_kind: "account",
                actor_account_db_id: Some(self.actor.account_db_id),
                operator_id: None,
                operation_id: operation,
                target_kind: object_kind::CLAIM,
                target_public_id: target,
                result: AuditResult::Failed,
                before_version: None,
                after_version: None,
                reason: Some(reason),
                request_id: self.request_id,
                details: json!({"actor_role":if self.actor.is_admin {"admin"} else {"user"}}),
            },
        )
        .await?;
        tx.commit().await.map_err(db)
    }
    async fn decision_conflict(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        version: i64,
        code: &'static str,
    ) -> Result<WriteResult, AppError> {
        self.audit(
            tx,
            Change {
                operation: "decide_claim",
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: Some(version),
                after: Some(version),
                failure: Some(code),
                details: json!({}),
            },
        )
        .await?;
        Ok(WriteResult::Conflict {
            code,
            details: json!({"current_version":version}),
        })
    }

    pub async fn decide(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        input: &DecideClaim,
    ) -> Result<WriteResult, AppError> {
        if !self.actor.is_admin {
            return Err(AppError::Forbidden("需要管理员权限".into()));
        }
        let (scholar, published):(i64,bool) = sqlx::query_as("SELECT s.id,s.publication_status='published' FROM scholars s JOIN claim_applications c ON c.scholar_id=s.id WHERE c.public_id=$1 FOR UPDATE OF s")
            .bind(id.0).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(missing)?;
        let row:LockedClaim=sqlx::query_as("SELECT id,applicant_account_id,version,evidence_version,claim_status,control_channel,materials,multi_portal_reason FROM claim_applications WHERE public_id=$1 FOR UPDATE")
            .bind(id.0).fetch_one(&mut **tx).await.map_err(db)?;
        if row.applicant_account_id == self.actor.account_db_id {
            return Err(AppError::Forbidden("申请须由其他管理员处理".into()));
        }
        input.validate()?;
        if let Some(conflict) = self
            .guard(
                tx,
                id,
                &row,
                input.expected_version,
                "decide_claim",
                input.decision.allowed_states(),
            )
            .await?
        {
            return Ok(conflict);
        }
        let (owner, active): (Uuid, bool) =
            sqlx::query_as("SELECT public_id,status='active' FROM accounts WHERE id=$1 FOR UPDATE")
                .bind(row.applicant_account_id)
                .fetch_one(&mut **tx)
                .await
                .map_err(db)?;
        let (status, template, summary) = match input.decision {
            ClaimDecision::Approve => {
                if !active || !published {
                    return self
                        .decision_conflict(tx, id, row.version, "STATE_CONFLICT")
                        .await;
                }
                let missing_reason:bool=sqlx::query_scalar("SELECT multi_portal_reason IS NULL AND EXISTS(SELECT 1 FROM ownership_bindings WHERE account_id=$2 AND status='active' AND scholar_id<>$3) FROM claim_applications WHERE id=$1").bind(row.id).bind(row.applicant_account_id).bind(scholar).fetch_one(&mut **tx).await.map_err(db)?;
                if missing_reason {
                    return self
                        .decision_conflict(tx, id, row.version, "MULTI_PORTAL_REASON_REQUIRED")
                        .await;
                }
                let mut savepoint = tx.begin().await.map_err(db)?;
                let inserted=sqlx::query("INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) SELECT $1,$2,$3 WHERE EXISTS(SELECT 1 FROM control_proofs WHERE claim_id=$3 AND account_id=$2 AND evidence_version=$4 AND invalidated_at IS NULL AND expires_at>clock_timestamp())")
                    .bind(scholar).bind(row.applicant_account_id).bind(row.id).bind(row.evidence_version).execute(&mut *savepoint).await;
                match inserted {
                    Ok(done) if done.rows_affected() == 0 => {
                        savepoint.rollback().await.map_err(db)?;
                        expire_proofs(tx, Some(self.actor), Some(id)).await?;
                        return self
                            .decision_conflict(tx, id, row.version + 1, "CONTROL_NOT_VERIFIED")
                            .await;
                    }
                    Err(sqlx::Error::Database(error))
                        if error.constraint() == Some("ux_ownership_bindings_one_active") =>
                    {
                        savepoint.rollback().await.map_err(db)?;
                        sqlx::query("UPDATE claim_applications SET ownership_conflict=true,updated_at=statement_timestamp() WHERE id=$1 AND NOT ownership_conflict").bind(row.id).execute(&mut **tx).await.map_err(db)?;
                        return self
                            .decision_conflict(tx, id, row.version, "PORTAL_ALREADY_CLAIMED")
                            .await;
                    }
                    Err(error) => return Err(db(error)),
                    Ok(_) => savepoint.commit().await.map_err(db)?,
                }
                let (public_id,version,scope):(Uuid,i64,String)=sqlx::query_as("UPDATE scholars SET version=version+1,updated_at=statement_timestamp() WHERE id=$1 RETURNING public_id,version,data_scope").bind(scholar).fetch_one(&mut **tx).await.map_err(db)?;
                publish_outbox_in_tx(
                    tx,
                    OutboxEventInput {
                        object_kind: object_kind::SCHOLAR,
                        object_public_id: public_id,
                        object_version: version,
                        event_type: event_type::SCHOLAR_UPSERTED,
                        priority: PRIORITY_NORMAL,
                        payload: json!({"data_scope":scope,"claim_state":"claimed","change_kind":"claim_approved"}),
                        consumers: &[
                            OutboxConsumer::SearchProjector,
                            OutboxConsumer::StatsProjector,
                        ],
                    },
                )
                .await?;
                ("approved", "claim_approved", "认领申请已通过")
            }
            ClaimDecision::Reject => ("rejected", "claim_rejected", "认领申请已驳回"),
            ClaimDecision::RequestSupplement => (
                "needs_supplement",
                "claim_needs_supplement",
                "认领申请需要补充材料",
            ),
        };
        if !matches!(input.decision, ClaimDecision::Approve) {
            invalidate_challenges(tx, row.id).await?;
        }
        sqlx::query("UPDATE claim_applications SET claim_status=$2, reason=$3,review_comment=$3,reviewer_account_id=CASE WHEN $2 IN ('approved','rejected') THEN $4::bigint END,reviewed_at=CASE WHEN $2 IN ('approved','rejected') THEN statement_timestamp() END,version=version+1,updated_at=statement_timestamp() WHERE id=$1")
            .bind(row.id).bind(status).bind(&input.reason).bind(self.actor.account_db_id).execute(&mut **tx).await.map_err(db)?;
        self.audit(tx,Change{operation:"decide_claim",target_kind:object_kind::CLAIM,target:id.0,before:Some(row.version),after:Some(row.version+1),failure:None,details:json!({"decision":input.decision,"reason":input.reason,"evidence_version":row.evidence_version})}).await?;
        self.state
            .tx_services
            .notification
            .enqueue_in_app_and_email(
                tx,
                NotificationEnqueueInput {
                    recipient_account_id: AccountId(owner),
                    event_id: Uuid::new_v4(),
                    template_code: template.into(),
                    target_kind: Some(object_kind::CLAIM.into()),
                    target_public_id: Some(id.0),
                    summary: summary.into(),
                    enqueue_email: active,
                },
            )
            .await?;
        get(tx, self.actor, id).await.map(WriteResult::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_decisions_preserve_approval_and_terminal_guards() {
        for state in OPEN {
            assert!(ClaimDecision::Reject.allowed_states().contains(&state));
            assert_eq!(
                ClaimDecision::Approve.allowed_states().contains(&state),
                state == "pending_review"
            );
            assert_eq!(
                ClaimDecision::RequestSupplement
                    .allowed_states()
                    .contains(&state),
                state != "needs_supplement"
            );
        }
        for decision in [
            ClaimDecision::Approve,
            ClaimDecision::RequestSupplement,
            ClaimDecision::Reject,
        ] {
            for state in ["withdrawn", "approved", "rejected"] {
                assert!(!decision.allowed_states().contains(&state));
            }
        }
    }
}
