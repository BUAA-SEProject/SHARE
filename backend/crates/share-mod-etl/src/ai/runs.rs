//! Web 与命令行共用的任务状态和进度。
use crate::scholar_tx::{Result, db};
use serde::Deserialize;
use serde_json::{Value, json};

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

const SUMMARY:&str="SELECT (to_jsonb(r)-'id'-'organization_id'-'triggered_by_account_id') ||
    jsonb_build_object('id',r.public_id,'organization_id',o.public_id,'organization_name',o.canonical_name)
    FROM ai_governance_runs r LEFT JOIN organizations o ON o.id=r.organization_id";

pub(crate) async fn detail(conn: &mut PgConnection, id: Uuid) -> Result<Value> {
    sqlx::query_scalar(&format!("{SUMMARY} WHERE r.public_id=$1"))
        .bind(id)
        .fetch_one(conn)
        .await
        .map_err(db)
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    limit: Option<i64>,
    offset: Option<i64>,
    status: Option<String>,
    item_kind: Option<String>,
}

pub(crate) async fn page(pool: &PgPool, id: Option<Uuid>, query: Page) -> Result<Value> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let mut conn = pool.acquire().await.map_err(db)?;
    let (total, items): (i64, Vec<Value>) = if let Some(id) = id {
        let run: i64 = sqlx::query_scalar("SELECT id FROM ai_governance_runs WHERE public_id=$1")
            .bind(id)
            .fetch_one(&mut *conn)
            .await
            .map_err(db)?;
        let filter="FROM ai_governance_items i LEFT JOIN organizations o ON o.id=i.organization_id
            WHERE i.run_id=$1 AND ($2::text IS NULL OR i.status=$2) AND ($3::text IS NULL OR i.item_kind=$3)";
        let total = sqlx::query_scalar(&format!("SELECT count(*) {filter}"))
            .bind(run)
            .bind(&query.status)
            .bind(&query.item_kind)
            .fetch_one(&mut *conn)
            .await
            .map_err(db)?;
        let items = sqlx::query_scalar(&format!(
            "SELECT (to_jsonb(i)-'id'-'run_id'-'organization_id'-'lease_owner') ||
            jsonb_build_object('id',i.public_id,'run_id',$6::uuid,'organization_id',o.public_id,
            'organization_name',o.canonical_name,'candidates',i.candidate_payload->'candidates')
            {filter} ORDER BY i.id LIMIT $4 OFFSET $5"
        ))
        .bind(run)
        .bind(query.status)
        .bind(query.item_kind)
        .bind(limit)
        .bind(offset)
        .bind(id)
        .fetch_all(&mut *conn)
        .await
        .map_err(db)?;
        (total, items)
    } else {
        let total = sqlx::query_scalar("SELECT count(*) FROM ai_governance_runs")
            .fetch_one(&mut *conn)
            .await
            .map_err(db)?;
        let items = sqlx::query_scalar(&format!(
            "{SUMMARY} ORDER BY r.created_at DESC,r.id DESC LIMIT $1 OFFSET $2"
        ))
        .bind(limit)
        .bind(offset)
        .fetch_all(&mut *conn)
        .await
        .map_err(db)?;
        (total, items)
    };
    Ok(json!({"total":total,"items":items,"limit":limit,"offset":offset}))
}

// 复核单要求自动裁决关联真实任务。按日累计已提交的决定，历史任务保持只读。
pub(super) async fn ensure_daily_run(pool: &PgPool) -> Result<i64> {
    if let Some(id) = sqlx::query_scalar::<_, i64>(
        "SELECT id FROM ai_governance_runs WHERE policy_version='v5' AND trigger_source='system'
         AND created_at>=current_date AND processed_total<max_items ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(db)?
    {
        return Ok(id);
    }
    let mut tx = pool.begin().await.map_err(db)?;
    sqlx::query("SELECT pg_advisory_xact_lock(482004)")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let id = sqlx::query_scalar(
        "WITH prior AS (
            SELECT id FROM ai_governance_runs WHERE policy_version='v5' AND trigger_source='system'
              AND created_at>=current_date AND processed_total<max_items ORDER BY id DESC LIMIT 1
        ), added AS (
            INSERT INTO ai_governance_runs(mode,status,current_phase,policy_version,trigger_source,started_at,finished_at,
              processed_total,discovered_total,applied_total,linked_contributions,merged_scholars,resolved_review_cases,max_items)
            SELECT 'apply','completed','completed','v5','system',now(),now(),0,0,0,0,0,0,20000
            WHERE NOT EXISTS(SELECT FROM prior) RETURNING id
        )
        SELECT id FROM prior UNION ALL SELECT id FROM added",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(id)
}

pub(super) async fn record_counts(
    pool: &PgPool,
    run_id: i64,
    decisions: i32,
    linked: i32,
    merged: i32,
    resolved: i32,
) -> Result<()> {
    if decisions == 0 && linked == 0 && merged == 0 && resolved == 0 {
        return Ok(());
    }
    sqlx::query(
        "UPDATE ai_governance_runs SET processed_total=processed_total+$2,discovered_total=discovered_total+$2,
          applied_total=applied_total+$2,linked_contributions=linked_contributions+$3,merged_scholars=merged_scholars+$4,
          resolved_review_cases=resolved_review_cases+$5,updated_at=now(),finished_at=now() WHERE id=$1",
    )
    .bind(run_id)
    .bind(decisions)
    .bind(linked)
    .bind(merged)
    .bind(resolved)
    .execute(pool)
    .await
    .map_err(db)?;
    Ok(())
}

pub(super) async fn progress(
    conn: &mut PgConnection,
    linked: i32,
    merged: i32,
    resolved: i32,
) -> Result<i64> {
    sqlx::query("SELECT pg_advisory_xact_lock(482004)")
        .execute(&mut *conn)
        .await
        .map_err(db)?;
    sqlx::query_scalar("WITH prior AS (
        UPDATE ai_governance_runs SET processed_total=processed_total+1,discovered_total=discovered_total+1,
          applied_total=applied_total+1,linked_contributions=linked_contributions+$1,merged_scholars=merged_scholars+$2,
          resolved_review_cases=resolved_review_cases+$3,updated_at=now(),finished_at=now()
        WHERE id=(SELECT id FROM ai_governance_runs WHERE policy_version='v5' AND trigger_source='system'
          AND created_at>=current_date AND processed_total<max_items ORDER BY id DESC LIMIT 1) RETURNING id
    ), added AS (
        INSERT INTO ai_governance_runs(mode,status,current_phase,policy_version,trigger_source,started_at,finished_at,
          processed_total,discovered_total,applied_total,linked_contributions,merged_scholars,resolved_review_cases,max_items)
        SELECT 'apply','completed','completed','v5','system',now(),now(),1,1,1,$1,$2,$3,20000
        WHERE NOT EXISTS(SELECT FROM prior) RETURNING id)
    SELECT id FROM prior UNION ALL SELECT id FROM added").bind(linked).bind(merged).bind(resolved)
        .fetch_one(conn).await.map_err(db)
}
