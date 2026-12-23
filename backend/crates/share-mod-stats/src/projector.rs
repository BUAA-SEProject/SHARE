use std::time::{Duration, Instant};

use share_core::AppError;
use share_domain::{
    OutboxConsumer,
    outbox_events::{PRIORITY_VISIBILITY_TIGHTEN, event_type},
};
use sqlx::{PgConnection, PgPool};

/// DI21 and AC33 give a takedown 60 seconds to reach a rebuilt view.
const REBUILD_TARGET: Duration = Duration::from_secs(60);

pub(crate) async fn run(pool: &PgPool) -> Result<usize, AppError> {
    let started = Instant::now();
    let backlog = Backlog::load(pool).await.map_err(internal)?;
    if backlog.rebuild_due {
        // A fresh import has no planner statistics until autovacuum gets to it,
        // and the rebuild then takes minutes instead of seconds. Running outside
        // the rebuild transaction keeps the table locks short.
        let analyzed = sqlx::query(
            "ANALYZE achievements, contributions, scholars, organizations, topics,
                     achievement_organizations, achievement_classifications",
        )
        .execute(pool)
        .await;
        if let Err(error) = analyzed {
            // A slow rebuild still reopens the view, so carry on without them.
            tracing::warn!(%error, "planner statistics were not refreshed before the rebuild");
        }
    }
    let result = refresh(pool).await.map_err(internal);
    // Report late recoveries as well as takedowns that are still waiting.
    backlog.alert_if_overdue(started.elapsed());
    result
}

/// The answer for a view whose projection still lags behind a takedown. Readers
/// also raise the alert, because the projector cannot report its own absence.
pub(crate) async fn view_rebuilding(pool: &PgPool) -> AppError {
    match Backlog::load(pool).await {
        Ok(backlog) => backlog.alert_if_overdue(Duration::ZERO),
        Err(error) => return internal(error),
    }
    AppError::Unavailable {
        code: "VIEW_REBUILDING",
        message: "the requested view is being rebuilt".into(),
        retryable: true,
    }
}

fn internal(error: impl std::fmt::Display) -> AppError {
    AppError::Internal(error.to_string())
}

#[derive(sqlx::FromRow)]
struct Backlog {
    rebuild_due: bool,
    takedowns: i64,
    oldest_takedown_seconds: Option<f64>,
}

impl Backlog {
    async fn load(pool: &PgPool) -> Result<Self, sqlx::Error> {
        sqlx::query_as(
            "SELECT count(*) FILTER (WHERE d.status = 'pending' AND d.available_at <= CURRENT_TIMESTAMP
                        AND (e.event_type <> $3 OR e.priority = $2)) > 0
                    OR NOT EXISTS (
                        SELECT 1 FROM stat_summary_meta WHERE summary_key = 'stats:mixed'
                    ) AS rebuild_due,
                    count(*) FILTER (WHERE e.priority = $2) AS takedowns,
                    EXTRACT(EPOCH FROM clock_timestamp() - min(e.created_at) FILTER (WHERE e.priority = $2))::float8
                        AS oldest_takedown_seconds
             FROM outbox_consumer_deliveries d JOIN outbox_events e ON e.id = d.outbox_event_id
             WHERE d.consumer_name = $1 AND d.status <> 'succeeded'
               AND NOT EXISTS (
                   SELECT 1 FROM stat_summary_meta receipt WHERE receipt.summary_key = 'stats:event:' || e.id
               )",
        )
        .bind(OutboxConsumer::StatsProjector.as_str())
        .bind(PRIORITY_VISIBILITY_TIGHTEN)
        .bind(event_type::SCHOLAR_UPSERTED)
        .fetch_one(pool)
        .await
    }

    fn alert_if_overdue(&self, since_loaded: Duration) {
        let Some(age) = self.oldest_takedown_seconds else {
            return;
        };
        let waited_seconds = age + since_loaded.as_secs_f64();
        if waited_seconds > REBUILD_TARGET.as_secs_f64() {
            tracing::error!(
                alert = "stats_rebuild_overdue",
                waited_seconds,
                takedowns = self.takedowns,
                "a takedown exceeded the 60 second rebuild target"
            );
        }
    }
}

// Commit refreshed projections and shared delivery acknowledgements together.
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

    let consumer = OutboxConsumer::StatsProjector;
    // A delivery with a legacy receipt only needs its shared status updated.
    let pending: Vec<(i64, Option<String>, String, uuid::Uuid, String)> =
        sqlx::query_as(include_str!("projector_pending.sql"))
            .bind(consumer.as_str())
            .bind(PRIORITY_VISIBILITY_TIGHTEN)
            .bind(event_type::SCHOLAR_UPSERTED)
            .fetch_all(&mut *tx)
            .await?;
    let dirty = |scope: &str| {
        pending
            .iter()
            .any(|(_, rebuild_scope, _, _, _)| rebuild_scope.as_deref() == Some(scope))
    };
    let both = current_version.is_none() || dirty("mixed");
    let scopes: Vec<_> = ["real", "simulated"]
        .into_iter()
        .filter(|scope| both || dirty(scope))
        .collect();
    if !scopes.is_empty() {
        let version = current_version.unwrap_or(0).saturating_add(1);
        let dirty_events: Vec<_> = pending
            .iter()
            .filter(|(_, rebuild_scope, _, _, _)| rebuild_scope.is_some())
            .collect();
        let has_existing_edges: bool = if current_version.is_some() {
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM coauthor_edge_evidences WHERE data_scope = ANY($1))",
            )
            .bind(&scopes)
            .fetch_one(&mut *tx)
            .await?
        } else {
            false
        };
        let incremental_ids: Option<Vec<uuid::Uuid>> = if has_existing_edges
            && !dirty_events.is_empty()
            && dirty_events.iter().all(|(_, _, kind, _, ev)| {
                kind == "achievement" && ev.as_str() == event_type::ACHIEVEMENT_UPSERTED
            }) {
            let mut ids: Vec<uuid::Uuid> = dirty_events.iter().map(|(_, _, _, id, _)| *id).collect();
            ids.sort_unstable();
            ids.dedup();
            (ids.len() <= 2000).then_some(ids)
        } else {
            None
        };
        rebuild(&mut tx, scopes, version, incremental_ids.as_deref()).await?;
    }

    let delivery_ids: Vec<_> = pending.into_iter().map(|(id, _, _, _, _)| id).collect();
    if !delivery_ids.is_empty() {
        // The frozen share-storage crate has no acknowledgement helper, so this
        // module updates its own delivery rows, as its proposal allows.
        let acknowledged = sqlx::query(
            "UPDATE outbox_consumer_deliveries
             SET status = 'succeeded', processed_at = clock_timestamp(),
                 last_error_code = NULL, last_error_message = NULL
             WHERE consumer_name = $1 AND status = 'pending' AND id = ANY($2)",
        )
        .bind(consumer.as_str())
        .bind(&delivery_ids)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if acknowledged != delivery_ids.len() as u64 {
            return Err(sqlx::Error::Protocol(
                "outbox acknowledgement count mismatch".into(),
            ));
        }
    }
    tx.commit().await?;
    Ok(delivery_ids.len())
}

async fn rebuild(
    tx: &mut PgConnection,
    mut scopes: Vec<&str>,
    version: i64,
    incremental_achievements: Option<&[uuid::Uuid]>,
) -> Result<(), sqlx::Error> {
    for delete in [
        "DELETE FROM stat_org_yearly WHERE data_scope = ANY($1)",
        "DELETE FROM stat_topic_yearly WHERE data_scope = ANY($1)",
        "DELETE FROM stat_keyword_yearly WHERE data_scope = ANY($1)",
    ] {
        sqlx::query(delete).bind(&scopes).execute(&mut *tx).await?;
    }
    if let Some(ids) = incremental_achievements {
        sqlx::query(include_str!("rebuild_stats_only.sql"))
            .bind(&scopes)
            .bind(version)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM coauthor_edge_evidences
             WHERE achievement_id IN (SELECT id FROM achievements WHERE public_id = ANY($1))",
        )
        .bind(ids)
        .execute(&mut *tx)
        .await?;
        sqlx::query(include_str!("rebuild_coauthor_subset.sql"))
            .bind(&scopes)
            .bind(ids)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("DELETE FROM coauthor_edge_evidences WHERE data_scope = ANY($1)")
            .bind(&scopes)
            .execute(&mut *tx)
            .await?;
        sqlx::query(include_str!("rebuild_projection.sql"))
            .bind(&scopes)
            .bind(version)
            .execute(&mut *tx)
            .await?;
    }

    scopes.push("mixed");
    sqlx::query(
        "INSERT INTO stat_summary_meta (summary_key, data_scope, data_version, status, cutoff_at, generated_at)
         SELECT 'stats:' || scope, scope, $2, 'ready', CURRENT_TIMESTAMP, clock_timestamp()
         FROM unnest($1::text[]) refreshed(scope)
         ON CONFLICT (summary_key) DO UPDATE
         SET data_version = EXCLUDED.data_version, status = 'ready',
             cutoff_at = EXCLUDED.cutoff_at, generated_at = EXCLUDED.generated_at",
    ).bind(&scopes).bind(version).execute(&mut *tx).await?;
    Ok(())
}
