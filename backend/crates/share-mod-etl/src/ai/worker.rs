//! 短事务领取案件，外部请求期间释放连接，写入前重新核对租约和版本。
use super::{
    budget::Policy,
    cases, decisions,
    engine::{self, Case, Verdict},
    indexer,
};
use crate::scholar_tx::{Result, conflict, db};
use share_core::{AppError, AppState};
use sqlx::PgPool;
use uuid::Uuid;

async fn claim(pool: &PgPool) -> Result<Vec<Case>> {
    let mut tx = pool.begin().await.map_err(db)?;
    let limit:i32=sqlx::query_scalar("SELECT CASE WHEN auto_enabled THEN max_concurrency ELSE 0 END FROM ai_governance_policy WHERE id=1 FOR UPDATE")
        .fetch_one(&mut *tx).await.map_err(db)?;
    let rows=sqlx::query_as("UPDATE governance_cases SET lease_owner=$1,lease_until=now()+interval '10 minutes'
        WHERE id IN (SELECT g.id FROM governance_cases g WHERE g.state='unassessed' AND g.attempts<3
            AND (g.lease_until IS NULL OR g.lease_until<now())
            AND (g.case_kind<>'contribution_micro_cluster' OR NOT EXISTS (
                SELECT FROM governance_cases p WHERE p.case_kind='scholar_pair'
                AND p.state='unassessed' AND p.attempts<3 AND p.name_key=g.name_key
                AND p.organization_id IS NOT DISTINCT FROM g.organization_id))
            ORDER BY g.priority_score DESC,g.id
            LIMIT (SELECT greatest(0,$2::bigint-count(*)) FROM governance_cases WHERE state='unassessed' AND lease_until>=now())
            FOR UPDATE SKIP LOCKED) RETURNING *")
        .bind(Uuid::new_v4().to_string()).bind(i64::from(limit)).fetch_all(&mut *tx).await.map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(rows)
}

pub(super) fn automatic_action(pair: bool, v: &Verdict, threshold: f32) -> Option<&'static str> {
    if v.review {
        None
    } else if pair && v.separate {
        Some("keep_separate")
    } else if v.target.is_some() && v.confidence.is_some_and(|s| s >= threshold) {
        Some(if pair { "merge" } else { "link" })
    } else {
        None
    }
}

async fn process(pool: &PgPool, c: &Case, policy: &Policy) -> Result<()> {
    let mut verdict = engine::evaluate(pool, c, policy).await?;
    let mut tx = pool.begin().await.map_err(db)?;
    let current = decisions::lock(&mut tx, c.public_id).await?;
    if current.evidence_version!=c.evidence_version || current.lease_owner!=c.lease_owner ||
        !sqlx::query_scalar::<_,bool>("SELECT state='unassessed' AND lease_until>clock_timestamp() FROM governance_cases WHERE id=$1")
         .bind(c.id).fetch_one(&mut *tx).await.map_err(db)?{return Err(conflict())}
    let active: Policy = sqlx::query_as("SELECT * FROM ai_governance_policy WHERE id=1 FOR SHARE")
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
    if !active.auto_enabled {
        sqlx::query("UPDATE governance_cases SET lease_owner=NULL,lease_until=NULL WHERE id=$1")
            .bind(c.id)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        return tx.commit().await.map_err(db);
    }
    sqlx::query("UPDATE governance_cases SET candidate_payload=jsonb_set(candidate_payload,'{scores}',$2) WHERE id=$1")
        .bind(c.id).bind(&verdict.scores).execute(&mut *tx).await.map_err(db)?;
    let threshold = if c.pair() {
        active.auto_merge_min_confidence
    } else {
        active.auto_link_min_confidence
    };
    if let Some(action) = automatic_action(c.pair(), &verdict, threshold) {
        decisions::decide(
            &mut tx,
            c,
            action,
            if verdict.model.is_some() {
                "ai"
            } else {
                "rule"
            },
            None,
            &verdict,
        )
        .await?;
    } else {
        if verdict.target.is_some() {
            verdict.reason = "below_threshold".into();
        }
        decisions::wait(&mut tx, c.id, verdict.review, &verdict.reason).await?;
    }
    tx.commit().await.map_err(db)
}

async fn run(pool: &PgPool, c: Case, policy: Policy) -> Result<()> {
    if let Err(err) = process(pool, &c, &policy).await {
        let mut tx = pool.begin().await.map_err(db)?;
        let attempts: Option<i32> = sqlx::query_scalar(
            "UPDATE governance_cases SET attempts=attempts+1,lease_owner=NULL,lease_until=NULL,
             last_error=$4,updated_at=now()
             WHERE id=$1 AND lease_owner=$2 AND evidence_version=$3 AND state='unassessed'
             RETURNING attempts::int",
        )
        .bind(c.id)
        .bind(&c.lease_owner)
        .bind(c.evidence_version)
        .bind(err.to_response("").code)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?;
        if attempts.is_some_and(|n| n < 3) {
            indexer::enqueue_dirty_bucket(&mut tx, c.bucket_org(), &c.name_key, "retry")
                .await
                .map_err(db)?;
        }
        tx.commit().await.map_err(db)?;
    }
    Ok(())
}

pub async fn run_ai_governance_worker_tick(state: &AppState) -> Result<usize> {
    let pool = &state.pool;
    let ready: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM governance_cases WHERE state='unassessed' AND attempts<3",
    )
    .fetch_one(pool)
    .await
    .map_err(db)?;
    let n = if ready < 100 {
        cases::drain(pool, 16).await?
    } else {
        0
    };
    let policy = Policy::read(pool).await?;
    if !policy.auto_enabled {
        return Ok(n);
    }
    let cases = claim(pool).await?;
    let total = n + cases.len();
    let mut jobs = tokio::task::JoinSet::new();
    for c in cases {
        let pool = pool.clone();
        let policy = policy.clone();
        jobs.spawn(async move { run(&pool, c, policy).await });
    }
    while let Some(result) = jobs.join_next().await {
        result.map_err(|_| AppError::Internal("治理任务中断".into()))??;
    }
    Ok(total)
}
#[cfg(test)]
#[path = "legacy_tests.rs"]
mod legacy;
#[cfg(test)]
pub(super) use legacy::Plan;
