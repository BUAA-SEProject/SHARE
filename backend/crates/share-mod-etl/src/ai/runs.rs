//! Web 与命令行共用的任务状态和进度。
use crate::scholar_tx::{Result, conflict, db, invalid};
use serde::Deserialize;
use serde_json::{Value, json};
use share_core::AppError;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

const TASKS: [&str; 3] = ["contribution_link", "scholar_merge", "review_cases"];

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    pub mode: Option<String>,
    pub scope_type: Option<String>,
    pub organization_id: Option<Uuid>,
    pub tasks: Option<Vec<String>>,
    pub min_confidence: Option<f32>,
    pub max_items: Option<i32>,
}

impl Create {
    fn validate(&mut self) -> Result<()> {
        let scope = if self.organization_id.is_some() {
            "organization"
        } else {
            "all_active_orgs"
        };
        if self.scope_type.as_deref().is_some_and(|s| s != scope) {
            return Err(invalid("任务范围与机构编号不一致"));
        }
        self.scope_type = Some(scope.into());
        let confidence = *self.min_confidence.get_or_insert(0.90);
        let tasks = self
            .tasks
            .get_or_insert_with(|| TASKS.map(str::to_owned).into());
        if !matches!(
            self.mode.get_or_insert_with(|| "dry_run".into()).as_str(),
            "apply" | "dry_run"
        ) || !(confidence > 0.0 && confidence <= 1.0)
            || !(1..=20000).contains(self.max_items.get_or_insert(500))
            || tasks.is_empty()
            || tasks.iter().any(|t| !TASKS.contains(&t.as_str()))
        {
            return Err(invalid("任务模式、类型、置信度或处理数量无效"));
        }
        Ok(())
    }
}

// 迁移未定义活动任务的唯一索引，创建和重试共用同一个事务锁。
async fn reserve(conn: &mut PgConnection, org: Option<Uuid>) -> Result<Option<i64>> {
    sqlx::query("SELECT pg_advisory_xact_lock(7391006)")
        .execute(&mut *conn)
        .await
        .map_err(db)?;
    let key = if let Some(id) = org {
        Some(
            sqlx::query_scalar::<_, i64>(
                "SELECT id FROM organizations WHERE status='active' AND public_id=$1 FOR SHARE",
            )
            .bind(id)
            .fetch_one(&mut *conn)
            .await
            .map_err(db)?,
        )
    } else {
        None
    };
    let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM ai_governance_runs WHERE status IN ('queued','running') AND organization_id IS NOT DISTINCT FROM $1)")
        .bind(key).fetch_one(conn).await.map_err(db)?;
    if active {
        return Err(AppError::Conflict {
            code: "AI_RUN_ACTIVE",
            message: "该范围已有运行中的任务".into(),
        });
    }
    Ok(key)
}

pub(crate) async fn create(pool: &PgPool, mut input: Create, actor: Option<i64>) -> Result<Value> {
    input.validate()?;
    let mut tx = pool.begin().await.map_err(db)?;
    let key = reserve(&mut tx, input.organization_id).await?;
    let (source, label) = if actor.is_some() {
        ("web", "管理员")
    } else {
        ("cli", "命令行")
    };
    let id=sqlx::query_scalar("INSERT INTO ai_governance_runs(mode,scope_type,organization_id,tasks,min_confidence,max_items,trigger_source,triggered_by_account_id,operator_label)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING public_id")
        .bind(input.mode).bind(input.scope_type).bind(key).bind(input.tasks).bind(input.min_confidence).bind(input.max_items)
        .bind(source).bind(actor).bind(label).fetch_one(&mut *tx).await.map_err(db)?;
    let result = detail(&mut tx, id).await?;
    tx.commit().await.map_err(db)?;
    Ok(result)
}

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

pub(super) async fn cancel_pending(conn: &mut PgConnection, run: i64) -> Result<()> {
    sqlx::query("UPDATE ai_governance_items SET status='cancelled',updated_at=now(),lease_owner=NULL,lease_expires_at=NULL WHERE run_id=$1 AND status IN ('pending','processing')")
        .bind(run).execute(conn).await.map_err(db)?;
    Ok(())
}

pub(crate) async fn change(pool: &PgPool, id: Uuid, retry: bool) -> Result<Value> {
    let mut tx = pool.begin().await.map_err(db)?;
    let (run,status,org,scope):(i64,String,Option<Uuid>,String)=sqlx::query_as(
        "SELECT r.id,r.status,o.public_id,r.scope_type FROM ai_governance_runs r LEFT JOIN organizations o ON o.id=r.organization_id WHERE r.public_id=$1 FOR UPDATE OF r")
        .bind(id).fetch_one(&mut *tx).await.map_err(db)?;
    let active = matches!(status.as_str(), "queued" | "running");
    if retry {
        if active || (scope == "organization" && org.is_none()) {
            return Err(conflict());
        }
        reserve(&mut tx, org).await?;
        let reset=sqlx::query("UPDATE ai_governance_items SET status='pending',decision=NULL,confidence=NULL,used_llm=false,
            rationale='',model_name=NULL,result_payload='{}',error_message=NULL,lease_owner=NULL,lease_expires_at=NULL,updated_at=now() WHERE run_id=$1 AND status='failed'")
            .bind(run).execute(&mut *tx).await.map_err(db)?;
        if reset.rows_affected() == 0 {
            return Err(conflict());
        }
        sqlx::query("UPDATE ai_governance_runs SET status='queued',current_phase='retry',cancel_requested=false,
            processed_total=processed_total-failed_total,failed_total=0,error_message=NULL,finished_at=NULL,updated_at=now() WHERE id=$1")
            .bind(run).execute(&mut *tx).await.map_err(db)?;
    } else {
        if !active {
            return Err(conflict());
        }
        sqlx::query("UPDATE ai_governance_runs SET cancel_requested=true WHERE id=$1")
            .bind(run)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        cancel_pending(&mut tx, run).await?;
        progress(&mut tx, run).await?;
    }
    let result = detail(&mut tx, id).await?;
    tx.commit().await.map_err(db)?;
    Ok(result)
}

// 调用方持有任务行锁。计数与当前项在同一事务提交，重试后不会重复累加。
pub(super) async fn progress(conn: &mut PgConnection, run: i64) -> Result<()> {
    sqlx::query("WITH totals AS (
        SELECT count(*) n,count(*) FILTER(WHERE status NOT IN ('pending','processing','cancelled')) done,
        count(*) FILTER(WHERE status IN ('pending','processing')) remaining,
        count(*) FILTER(WHERE status='applied') applied,count(*) FILTER(WHERE status='dismissed') dismissed,
        count(*) FILTER(WHERE status='manual_review') manual,count(*) FILTER(WHERE status='failed') failed,
        coalesce(sum((result_payload->>'linked')::int),0) linked,coalesce(sum((result_payload->>'merged')::int),0) merged,
        coalesce(sum((result_payload->>'resolved')::int),0) resolved FROM ai_governance_items WHERE run_id=$1
    ), result AS (SELECT totals.*,CASE WHEN cancel_requested THEN 'cancelled' WHEN remaining>0 THEN 'running'
        WHEN failed>0 AND failed=done THEN 'failed' WHEN failed>0 THEN 'completed_with_errors' ELSE 'completed' END final_status
        FROM totals,ai_governance_runs WHERE id=$1)
    UPDATE ai_governance_runs SET discovered_total=n,processed_total=done,applied_total=applied,dismissed_total=dismissed,
        manual_remaining=manual,failed_total=failed,linked_contributions=linked,merged_scholars=merged,resolved_review_cases=resolved,
        status=final_status,current_phase=CASE WHEN final_status='running' THEN 'processing' ELSE final_status END,
        error_message=CASE WHEN failed>0 THEN failed::text||' 项处理失败，请查看明细' END,
        finished_at=CASE WHEN final_status<>'running' THEN now() END,updated_at=now() FROM result WHERE id=$1")
        .bind(run).execute(conn).await.map_err(db)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_and_limits() {
        let mut input = Create::default();
        input.validate().unwrap();
        assert_eq!(input.scope_type.as_deref(), Some("all_active_orgs"));
        assert_eq!(input.mode.as_deref(), Some("dry_run"));
        for v in [
            json!({"scope_type":"organization"}),
            json!({"min_confidence":0}),
            json!({"max_items":20001}),
            json!({"tasks":["bad"]}),
            json!({"tasks":[]}),
        ] {
            assert!(
                serde_json::from_value::<Create>(v)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
        assert!(serde_json::from_value::<Create>(json!({"extra":1})).is_err());
    }
}
