use share_core::AppError;
use share_domain::OutboxConsumer;
use sqlx::PgPool;

// One transaction covers input discovery, replacement of owned projections and
// the module's receipts. A failed or interrupted refresh has no visible writes.
pub(crate) async fn run(pool: &PgPool) -> Result<usize, AppError> {
    refresh(pool)
        .await
        .map_err(|error| AppError::Internal(error.to_string()))
}

async fn refresh(pool: &PgPool) -> Result<usize, sqlx::Error> {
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

    // The frozen storage layer has no acknowledgement helper. The sidecar
    // receipts live in the module's own metadata table and are committed with
    // the refreshed data. Shared deliveries retain their original status.
    let pending = include_str!("projector_pending.sql");
    let scopes_sql = format!(
        "SELECT DISTINCT CASE WHEN pending.scope IN ('real','simulated')
                 THEN pending.scope ELSE 'mixed' END FROM ({pending}) pending"
    );
    let consumer = OutboxConsumer::StatsProjector.as_str();
    let dirty: Vec<String> = sqlx::query_scalar(&scopes_sql)
        .bind(consumer)
        .fetch_all(&mut *tx)
        .await?;
    if dirty.is_empty() && current_version.is_some() {
        tx.commit().await?;
        return Ok(0);
    }
    let both = current_version.is_none() || dirty.iter().any(|scope| scope == "mixed");
    let scopes: Vec<&str> = if both {
        vec!["real", "simulated"]
    } else {
        dirty.iter().map(String::as_str).collect()
    };
    let version = current_version.unwrap_or(0).saturating_add(1);
    for delete in [
        "DELETE FROM stat_org_yearly WHERE data_scope = ANY($1)",
        "DELETE FROM stat_topic_yearly WHERE data_scope = ANY($1)",
        "DELETE FROM stat_keyword_yearly WHERE data_scope = ANY($1)",
        "DELETE FROM coauthor_edge_evidences WHERE data_scope = ANY($1)",
    ] {
        sqlx::query(delete).bind(&scopes).execute(&mut *tx).await?;
    }
    sqlx::query(include_str!("rebuild_projection.sql"))
        .bind(&scopes)
        .bind(version)
        .execute(&mut *tx)
        .await?;

    let mut refreshed = scopes;
    refreshed.push("mixed");
    sqlx::query(
        "INSERT INTO stat_summary_meta (summary_key, data_scope, data_version, status, cutoff_at, generated_at)
         SELECT 'stats:' || scope, scope, $2, 'ready', CURRENT_TIMESTAMP, clock_timestamp()
         FROM unnest($1::text[]) refreshed(scope)
         ON CONFLICT (summary_key) DO UPDATE
         SET data_version = EXCLUDED.data_version, status = 'ready',
             cutoff_at = EXCLUDED.cutoff_at, generated_at = EXCLUDED.generated_at",
    ).bind(&refreshed).bind(version).execute(&mut *tx).await?;

    let receipts_sql = format!(
        "INSERT INTO stat_summary_meta (summary_key, data_scope, data_version)
         SELECT 'stats:event:' || pending.event_id, 'mixed', $2 FROM ({pending}) pending
         ON CONFLICT (summary_key) DO NOTHING"
    );
    let receipts = sqlx::query(&receipts_sql)
        .bind(consumer)
        .bind(version)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(receipts.rows_affected() as usize)
}
