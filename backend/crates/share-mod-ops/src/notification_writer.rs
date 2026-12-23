use async_trait::async_trait;
use serde_json::json;
use share_core::{
    AppError,
    tx_handoffs::{NotificationEnqueueInput, NotificationTxWriter},
};
use share_domain::{
    OutboxConsumer,
    outbox_events::{PRIORITY_NORMAL, event_type, object_kind},
};
use share_storage::{OutboxEventInput, PgTx, StorageError, publish_outbox_in_tx};
use uuid::Uuid;

pub(crate) struct NotificationWriter;

#[async_trait]
impl NotificationTxWriter for NotificationWriter {
    async fn enqueue_in_app_and_email(
        &self,
        tx: &mut PgTx<'_>,
        input: NotificationEnqueueInput,
    ) -> Result<Uuid, AppError> {
        let recipient_db_id: i64 =
            sqlx::query_scalar("SELECT id FROM accounts WHERE public_id = $1")
                .bind(input.recipient_account_id.0)
                .fetch_optional(&mut **tx)
                .await
                .map_err(StorageError::Db)?
                .ok_or_else(|| AppError::NotFound("notification recipient not found".into()))?;

        let notification: Option<(i64, Uuid)> = sqlx::query_as(
            r#"
            INSERT INTO notifications
                (recipient_account_id, event_id, template_code, target_kind, target_public_id, summary)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (recipient_account_id, event_id) DO NOTHING
            RETURNING id, public_id
            "#,
        )
        .bind(recipient_db_id)
        .bind(input.event_id)
        .bind(&input.template_code)
        .bind(input.target_kind)
        .bind(input.target_public_id)
        .bind(input.summary)
        .fetch_optional(&mut **tx)
        .await
        .map_err(StorageError::Db)?;

        let Some((notification_db_id, notification_id)) = notification else {
            // A separate statement sees the row after a concurrent insert commits.
            return Ok(sqlx::query_scalar(
                "SELECT public_id FROM notifications WHERE recipient_account_id = $1 AND event_id = $2",
            )
            .bind(recipient_db_id)
            .bind(input.event_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(StorageError::Db)?);
        };

        if input.enqueue_email {
            let delivery_attempt_id: Uuid = sqlx::query_scalar(
                r#"
                INSERT INTO notification_delivery_attempts (notification_id, recipient_account_id)
                VALUES ($1, $2)
                RETURNING public_id
                "#,
            )
            .bind(notification_db_id)
            .bind(recipient_db_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(StorageError::Db)?;

            publish_outbox_in_tx(
                tx,
                OutboxEventInput {
                    object_kind: object_kind::NOTIFICATION,
                    object_public_id: notification_id,
                    object_version: 1,
                    event_type: event_type::NOTIFICATION_CREATED,
                    priority: PRIORITY_NORMAL,
                    payload: json!({
                        "notification_id": notification_id,
                        "delivery_attempt_id": delivery_attempt_id,
                        "template_code": input.template_code,
                    }),
                    consumers: &[OutboxConsumer::Notifier],
                },
            )
            .await?;
        }

        Ok(notification_id)
    }
}
