use async_trait::async_trait;
use share_core::{
    AppError, AppState,
    tx_handoffs::{BindingTxWriter, NotificationEnqueueInput},
};
use share_domain::{AccountId, ScholarId, outbox_events::object_kind};
use share_storage::{PgTx, StorageError};
use uuid::Uuid;

use crate::claims::expire_proofs;

pub(crate) struct PrivacyBindingWriter;

#[async_trait]
impl BindingTxWriter for PrivacyBindingWriter {
    async fn revoke_for_privacy_hide(
        &self,
        tx: &mut PgTx<'_>,
        scholar_id: ScholarId,
    ) -> Result<Option<AccountId>, AppError> {
        let scholar =
            sqlx::query_scalar::<_, i64>("SELECT id FROM scholars WHERE public_id=$1 FOR UPDATE")
                .bind(scholar_id.0)
                .fetch_optional(&mut **tx)
                .await
                .map_err(StorageError::from)?;
        let Some(scholar) = scholar else {
            return Ok(None);
        };
        let owner = sqlx::query_scalar::<_,Uuid>(
            "UPDATE ownership_bindings binding
             SET status='revoked', revoke_reason='privacy_hidden', revoked_at=statement_timestamp(), version=binding.version+1
             FROM accounts owner
             WHERE binding.scholar_id=$1 AND binding.status='active'
               AND owner.id=binding.account_id
             RETURNING owner.public_id"
        ).bind(scholar).fetch_optional(&mut **tx).await.map_err(StorageError::from)?;
        Ok(owner.map(AccountId))
    }
}

pub async fn run_claim_maintenance_tick(state: &AppState) -> Result<usize, AppError> {
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let expired = expire_proofs(&mut tx, None, None).await?;
    tx.commit().await.map_err(StorageError::from)?;

    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let claims = sqlx::query_scalar::<_, i64>(include_str!("reminder_candidates.sql"))
        .fetch_all(&mut *tx)
        .await
        .map_err(StorageError::from)?;
    let mut sent = 0;
    for claim in claims {
        let recipients: Vec<(Uuid, Uuid, Uuid, bool)> =
            sqlx::query_as(include_str!("reminder_recipients.sql"))
                .bind(claim)
                .fetch_all(&mut *tx)
                .await
                .map_err(StorageError::from)?;
        for (recipient, claim_id, event_id, enqueue_email) in recipients {
            state
                .tx_services
                .notification
                .enqueue_in_app_and_email(
                    &mut tx,
                    NotificationEnqueueInput {
                        recipient_account_id: AccountId(recipient),
                        event_id,
                        template_code: "claim_proof_expiring".into(),
                        target_kind: Some(object_kind::CLAIM.into()),
                        target_public_id: Some(claim_id),
                        summary: "认领申请的控制证明将在 24 小时内到期".into(),
                        enqueue_email,
                    },
                )
                .await?;
            sent += 1;
        }
    }
    tx.commit().await.map_err(StorageError::from)?;
    let mut tx = state.pool.begin().await.map_err(StorageError::from)?;
    let checked_at: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT statement_timestamp()")
            .fetch_one(&mut *tx)
            .await
            .map_err(StorageError::from)?;
    let overdue: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(include_str!("review_reminders.sql"))
        .bind(checked_at)
        .fetch_all(&mut *tx)
        .await
        .map_err(StorageError::from)?;
    for (reviewer, claim, event_id) in overdue {
        state
            .tx_services
            .notification
            .enqueue_in_app_and_email(
                &mut tx,
                NotificationEnqueueInput {
                    recipient_account_id: AccountId(reviewer),
                    event_id,
                    template_code: "claim_review_overdue".into(),
                    target_kind: Some(object_kind::CLAIM.into()),
                    target_public_id: Some(claim),
                    summary: "认领申请已待审一个工作日，请审核".into(),
                    enqueue_email: true,
                },
            )
            .await?;
        sent += 1;
    }
    tx.commit().await.map_err(StorageError::from)?;
    Ok(expired + sent)
}
