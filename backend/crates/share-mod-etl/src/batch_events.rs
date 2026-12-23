//! ADR03. Publish each observation while its version is still current in
//! the batch transaction. Later rows may change the same object's metadata.
use crate::ingest::{Disposition, Outcome};
use serde_json::json;
use share_domain::{
    OutboxConsumer,
    outbox_events::{PRIORITY_NORMAL, event_type, object_kind},
};
use share_storage::{OutboxEventInput, PgTx, StorageError, publish_outbox_in_tx};
use std::collections::HashMap;
use uuid::Uuid;

const CONSUMERS: &[OutboxConsumer] = &[
    OutboxConsumer::SearchProjector,
    OutboxConsumer::StatsProjector,
];

/// Check the newest version of each touched scholar against the locked row.
/// Multiple confirmed contributions in one observation can advance a scholar
/// more than once. All intermediate versions belong to this transaction.
async fn claimed_scholars(
    tx: &mut PgTx<'_>,
    out: &Outcome,
    scope: &str,
) -> Result<HashMap<Uuid, bool>, StorageError> {
    if out.published_scholars.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<_> = out
        .published_scholars
        .iter()
        .map(|(id, _)| id.into_inner())
        .collect();
    let rows: Vec<(Uuid, i64, bool)> = sqlx::query_as(
        "SELECT s.public_id,s.version,EXISTS(
             SELECT 1 FROM ownership_bindings b WHERE b.scholar_id=s.id AND b.status='active')
         FROM scholars s WHERE s.public_id=ANY($1) AND s.data_scope=$2
           AND s.publication_status='published' FOR SHARE OF s",
    )
    .bind(ids)
    .bind(scope)
    .fetch_all(&mut **tx)
    .await?;
    let mut expected = HashMap::new();
    let mut claimed = HashMap::new();
    for (id, version, active) in rows {
        expected.insert(id, version);
        claimed.insert(id, active);
    }
    for (id, version) in out.published_scholars.iter().rev() {
        let current = expected
            .get_mut(&id.into_inner())
            .ok_or(sqlx::Error::RowNotFound)?;
        if *version < 1 || *version != *current {
            return Err(sqlx::Error::RowNotFound.into());
        }
        *current -= 1;
    }
    Ok(claimed)
}

pub(super) async fn publish(tx: &mut PgTx<'_>, out: &Outcome) -> Result<i64, StorageError> {
    if !out.published || !matches!(out.disposition, Disposition::New | Disposition::Updated) {
        return Ok(0);
    }
    let (achievement, version) = out.achievement.ok_or(sqlx::Error::RowNotFound)?;
    let (scope, kind, year): (String, String, Option<i16>) = sqlx::query_as(
        "SELECT data_scope,type,statistical_year FROM achievements
         WHERE public_id=$1 AND version=$2 AND publication_status='published' FOR SHARE",
    )
    .bind(achievement.into_inner())
    .bind(version)
    .fetch_one(&mut **tx)
    .await?;
    let claimed = claimed_scholars(tx, out, &scope).await?;
    publish_outbox_in_tx(
        tx,
        OutboxEventInput {
            object_kind: object_kind::ACHIEVEMENT,
            object_public_id: achievement.into_inner(),
            object_version: version,
            event_type: event_type::ACHIEVEMENT_UPSERTED,
            priority: PRIORITY_NORMAL,
            payload: json!({"data_scope":scope,"achievement_type":kind,"statistical_year":year}),
            consumers: CONSUMERS,
        },
    )
    .await?;
    let mut count = 1;
    for (id, version) in &out.published_scholars {
        let state = if claimed[&id.into_inner()] {
            "claimed"
        } else {
            "unclaimed"
        };
        publish_outbox_in_tx(
            tx,
            OutboxEventInput {
                object_kind: object_kind::SCHOLAR,
                object_public_id: id.into_inner(),
                object_version: *version,
                event_type: event_type::SCHOLAR_UPSERTED,
                priority: PRIORITY_NORMAL,
                payload: json!({"data_scope":scope,"claim_state":state}),
                consumers: CONSUMERS,
            },
        )
        .await?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
#[path = "batch_events_tests.rs"]
mod tests;
