//! Gives database-backed tests a throwaway database.

use std::future::Future;

use share_storage::AppConfig;
use sqlx::PgPool;
use sqlx::postgres::PgConnectOptions;
use uuid::Uuid;

/// Runs `check` on a new database on the `DATABASE_URL` server, then drops that database.
/// The role must be allowed to create databases. As in the foundation tests, the check is
/// skipped when `DATABASE_URL` is not set.
pub async fn with_scratch_database<F>(check: impl FnOnce(PgPool) -> F)
where
    F: Future<Output = ()> + 'static,
{
    let _ = AppConfig::from_env(); // Loads `.env`.
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("skipping live DB test: DATABASE_URL not set");
        return;
    };
    let server: PgConnectOptions = url.parse().unwrap();
    let scratch = format!("share_stats_test_{}", Uuid::new_v4().simple());
    let admin = PgPool::connect_with(server.clone()).await.unwrap();
    sqlx::query(&format!("CREATE DATABASE {scratch}"))
        .execute(&admin)
        .await
        .unwrap();
    let pool = PgPool::connect_with(server.database(&scratch))
        .await
        .unwrap();
    share_storage::ensure_initial_schema(&pool).await.unwrap();

    sqlx::raw_sql(include_str!(
        "../../../../../infra/postgres/migrations/0020_keyword_insights_and_org_topic_stats.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();

    // Run the check as a task so that the database is dropped even if it panics.
    let local = tokio::task::LocalSet::new();
    let task = local.spawn_local(check(pool.clone()));
    let outcome = local.run_until(task).await;
    pool.close().await;
    sqlx::query(&format!("DROP DATABASE {scratch} WITH (FORCE)"))
        .execute(&admin)
        .await
        .unwrap();
    outcome.unwrap();
}
