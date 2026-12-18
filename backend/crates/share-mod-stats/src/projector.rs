use share_core::AppError;
use share_domain::OutboxConsumer;
use share_storage::{PgTx, StorageError, acknowledge_outbox_deliveries_in_tx};
use sqlx::PgPool;

// Commit refreshed projections and shared delivery acknowledgements together.
pub(crate) async fn run(pool: &PgPool) -> Result<usize, AppError> {
    refresh(pool)
        .await
        .map_err(|error| AppError::Internal(error.to_string()))
}

async fn refresh(pool: &PgPool) -> Result<usize, StorageError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await?;
    let worker: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(30707, 1)")
        .fetch_one(&mut *tx)
        .await?;
    if !worker {
        return Ok(0);
    }

    let current_version: Option<i64> = sqlx::query_scalar(
        "SELECT data_version FROM stat_summary_meta WHERE summary_key = 'stats:mixed'",
    )
    .fetch_optional(&mut *tx)
    .await?;

    let consumer = OutboxConsumer::StatsProjector;
    // A delivery with a legacy receipt only needs its shared status updated.
    let pending: Vec<(i64, Option<String>)> = sqlx::query_as(include_str!("projector_pending.sql"))
        .bind(consumer.as_str())
        .fetch_all(&mut *tx)
        .await?;
    let dirty = |scope: &str| {
        pending
            .iter()
            .any(|(_, rebuild_scope)| rebuild_scope.as_deref() == Some(scope))
    };
    let both = current_version.is_none() || dirty("mixed");
    let scopes: Vec<_> = ["real", "simulated"]
        .into_iter()
        .filter(|scope| both || dirty(scope))
        .collect();
    if !scopes.is_empty() {
        let version = current_version.unwrap_or(0).saturating_add(1);
        rebuild(&mut tx, scopes, version).await?;
    }

    let delivery_ids: Vec<_> = pending.into_iter().map(|(id, _)| id).collect();
    if !delivery_ids.is_empty() {
        let acknowledged =
            acknowledge_outbox_deliveries_in_tx(&mut tx, consumer, &delivery_ids).await?;
        if acknowledged != delivery_ids.len() as u64 {
            return Err(
                sqlx::Error::Protocol("outbox acknowledgement count mismatch".into()).into(),
            );
        }
    }
    tx.commit().await?;
    Ok(delivery_ids.len())
}

async fn rebuild(
    tx: &mut PgTx<'_>,
    mut scopes: Vec<&str>,
    version: i64,
) -> Result<(), sqlx::Error> {
    for delete in [
        "DELETE FROM stat_org_yearly WHERE data_scope = ANY($1)",
        "DELETE FROM stat_topic_yearly WHERE data_scope = ANY($1)",
        "DELETE FROM stat_keyword_yearly WHERE data_scope = ANY($1)",
        "DELETE FROM coauthor_edge_evidences WHERE data_scope = ANY($1)",
    ] {
        sqlx::query(delete).bind(&scopes).execute(&mut **tx).await?;
    }
    sqlx::query(include_str!("rebuild_projection.sql"))
        .bind(&scopes)
        .bind(version)
        .execute(&mut **tx)
        .await?;

    scopes.push("mixed");
    sqlx::query(
        "INSERT INTO stat_summary_meta (summary_key, data_scope, data_version, status, cutoff_at, generated_at)
         SELECT 'stats:' || scope, scope, $2, 'ready', CURRENT_TIMESTAMP, clock_timestamp()
         FROM unnest($1::text[]) refreshed(scope)
         ON CONFLICT (summary_key) DO UPDATE
         SET data_version = EXCLUDED.data_version, status = 'ready',
             cutoff_at = EXCLUDED.cutoff_at, generated_at = EXCLUDED.generated_at",
    ).bind(&scopes).bind(version).execute(&mut **tx).await?;
    Ok(())
}
