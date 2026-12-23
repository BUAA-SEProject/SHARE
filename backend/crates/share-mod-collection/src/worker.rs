use super::*;
use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use share_core::tx_handoffs::{BatchProgressUpdate, TaskFailureUpdate};
use share_domain::{SourceId, TaskId};

pub(super) struct Writer;
#[async_trait]
impl ManualSourceTxWriter for Writer {
    async fn ensure_manual_public_source(
        &self,
        tx: &mut PgTx<'_>,
        basis: &str,
    ) -> Result<SourceId> {
        ensure(valid(basis, 2000))?;
        let code = format!("manual_{}", &sha256_hex(basis.trim().as_bytes())[..56]);
        let id=sqlx::query_scalar("INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,use_basis,mapping_version) VALUES($1,'公开材料补录','manual_public',ARRAY['paper','project','patent','award'],$2,'manual-v1') ON CONFLICT(source_code) DO UPDATE SET source_code=excluded.source_code RETURNING public_id").bind(code).bind(basis.trim()).fetch_one(&mut **tx).await.map_err(db)?;
        Ok(SourceId(id))
    }
}
fn add(mut base: Value, delta: &Value) -> Result<Value> {
    let fields = delta.as_object().ok_or_else(|| invalid("计数必须是对象"))?;
    for (k, v) in fields {
        let n = v
            .as_i64()
            .filter(|n| *n >= 0)
            .ok_or_else(|| invalid("无效计数"))?;
        let prev = base
            .get(k)
            .map_or(Some(0), Value::as_i64)
            .ok_or_else(conflict)?;
        base[k] = json!(prev.checked_add(n).ok_or_else(conflict)?);
    }
    Ok(base)
}
async fn leased(tx: &mut PgTx<'_>, id: TaskId, ver: i64, token: Uuid) -> Result<PgRow> {
    sqlx::query("SELECT * FROM collection_tasks WHERE public_id=$1 AND execution_version=$2 AND lease_token=$3 AND status='running' AND lease_until>clock_timestamp() FOR UPDATE").bind(id.0).bind(ver).bind(token).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(conflict)
}
fn changed(n: u64) -> Result<()> {
    if n == 1 { Ok(()) } else { Err(conflict()) }
}
fn backoff(
    code: &str,
    message: &str,
    retryable: bool,
    count: i16,
    now: DateTime<Utc>,
) -> (bool, DateTime<Utc>) {
    let limit = if matches!(code, "SOURCE_RATE_LIMITED" | "RATE_LIMITED") || code.contains("429") {
        let value = message.trim().trim_start_matches("Retry-After:").trim();
        value.parse::<DateTime<Utc>>().ok().or_else(|| {
            let seconds = value.parse::<u32>().ok()?;
            now.checked_add_signed(Duration::seconds(i64::from(seconds)))
        })
    } else {
        None
    };
    let earliest = limit.unwrap_or(now).max(now);
    let retry = retryable
        && count < 3
        && earliest <= now + Duration::seconds(900)
        && ![
            "401",
            "403",
            "CAPTCHA",
            "STRUCTURE",
            "CURSOR_EXPIRED",
            "FORBIDDEN",
            "UNAUTHORIZED",
        ]
        .iter()
        .any(|s| code.contains(s));
    if retry {
        (true, earliest.max(now + Duration::seconds(2 << count)))
    } else {
        (false, earliest)
    }
}

#[async_trait]
impl CollectionTaskTxWriter for Writer {
    async fn commit_batch_progress(&self, tx: &mut PgTx<'_>, v: BatchProgressUpdate) -> Result<()> {
        let vals = [
            v.new_delta,
            v.updated_delta,
            v.duplicate_delta,
            v.quarantined_delta,
        ];
        ensure(
            vals.iter().all(|n| *n >= 0)
                && vals.into_iter().try_fold(0i64, i64::checked_add) == Some(v.processed_delta),
        )?;
        let t = leased(tx, v.task_id, v.expected_execution_version, v.lease_token).await?;
        let reasons = add(
            t.get("quarantine_reason_counts"),
            &v.quarantine_reason_counts_delta,
        )?;
        let extra = add(
            t.get("auxiliary_entity_counts"),
            &v.auxiliary_entity_counts_delta,
        )?;
        changed(sqlx::query("UPDATE collection_tasks SET processed_count=processed_count+$2,new_count=new_count+$3,updated_count=updated_count+$4,duplicate_count=duplicate_count+$5,quarantined_count=quarantined_count+$6,
 quarantine_reason_counts=$7,auxiliary_entity_counts=$8,cursor_state=$9,retry_count=0,lease_until=clock_timestamp()+interval '5 minutes',version=version+1,updated_at=now(),failure_code=NULL,failure_message=NULL WHERE public_id=$1 AND lease_until>clock_timestamp()")
 .bind(v.task_id.0).bind(v.processed_delta).bind(v.new_delta).bind(v.updated_delta).bind(v.duplicate_delta).bind(v.quarantined_delta).bind(reasons).bind(extra).bind(v.next_cursor).execute(&mut **tx).await.map_err(db)?.rows_affected())
    }
    async fn mark_task_succeeded(
        &self,
        tx: &mut PgTx<'_>,
        id: TaskId,
        version: i64,
        token: Uuid,
    ) -> Result<()> {
        changed(sqlx::query("UPDATE collection_tasks SET status='succeeded',finished_at=now(),lease_token=NULL,lease_until=NULL,failure_code=NULL,failure_message=NULL,version=version+1,updated_at=now() WHERE public_id=$1 AND status='running' AND execution_version=$2 AND lease_token=$3 AND lease_until>clock_timestamp()").bind(id.0).bind(version).bind(token).execute(&mut **tx).await.map_err(db)?.rows_affected())
    }
    async fn mark_task_failed_or_retrying(
        &self,
        tx: &mut PgTx<'_>,
        v: TaskFailureUpdate,
    ) -> Result<()> {
        let row = leased(tx, v.task_id, v.expected_execution_version, v.lease_token).await?;
        let n = row.get::<i16, _>("retry_count");
        let code = v.error_code.to_ascii_uppercase();
        let code = if valid(&code, 64)
            && !sensitive(&code)
            && code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            code.as_str()
        } else {
            "COLLECTION_FAILED"
        };
        let (retry, next) = backoff(code, &v.error_message, v.retryable, n, Utc::now());
        changed(sqlx::query("UPDATE collection_tasks SET status=CASE WHEN $2 THEN 'retrying' ELSE 'failed' END,finished_at=CASE WHEN $2 THEN NULL ELSE now() END,
 retry_count=retry_count+CASE WHEN $2 THEN 1 ELSE 0 END,next_attempt_at=$3,lease_token=NULL,lease_until=NULL,failure_code=$4,failure_message=$5,version=version+1,updated_at=now() WHERE public_id=$1 AND lease_until>clock_timestamp()")
 .bind(v.task_id.0).bind(retry).bind(next).bind(code).bind(if retry{"等待重试"}else{"采集失败，请检查来源和配置"}).execute(&mut **tx).await.map_err(db)?.rows_affected())
    }
}
async fn schedule(tx: &mut PgTx<'_>, cfg: &AppConfig, s: &PgRow) -> Result<()> {
    let sid = s.get::<i64, _>("id");
    let recent=sqlx::query("SELECT * FROM collection_tasks WHERE source_id=$1 ORDER BY created_at DESC,id DESC LIMIT 3 FOR UPDATE").bind(sid).fetch_all(&mut **tx).await.map_err(db)?;
    let last = recent.first();
    let start = s.get::<DateTime<Utc>, _>("updated_at");
    let schedule = s.get::<Value, _>("schedule");
    let success: Option<DateTime<Utc>> = s.get("last_success");
    let overdue = sources::due(&schedule, success.unwrap_or(start).max(start))
        .is_some_and(|t| t + Duration::days(1) < Utc::now());
    let stale = overdue
        || (recent.len() == 3
            && recent
                .iter()
                .all(|r| r.get::<String, _>("status") == "failed"));
    if stale != s.get::<bool, _>("stale") {
        sqlx::query("UPDATE data_sources SET stale=$2 WHERE id=$1")
            .bind(sid)
            .bind(stale)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
    }
    if let Some(old) = last {
        match old.get::<String, _>("status").as_str() {
            "running" => {
                if old.get::<DateTime<Utc>, _>("lease_until") <= Utc::now() {
                    sqlx::query("UPDATE collection_tasks SET status='failed',finished_at=now(),updated_at=now(),lease_token=NULL,lease_until=NULL,execution_version=execution_version+1,version=version+1,failure_code='LEASE_EXPIRED' WHERE id=$1").bind(old.get::<i64,_>("id")).execute(&mut **tx).await.map_err(db)?;
                    if sources::ready(s, cfg).is_ok() {
                        tasks::child(tx, old, old.get("created_by")).await?;
                    }
                }
                return Ok(());
            }
            "queued" | "retrying" => return Ok(()),
            _ => (),
        }
    }
    if sources::ready(s, cfg).is_err()
        || s.get::<String, _>("acquisition_method") != "api"
        || last.is_some_and(|r| r.get::<DateTime<Utc>, _>("next_attempt_at") > Utc::now())
    {
        return Ok(());
    }
    let prev = last.map_or(start, |r| {
        r.get::<DateTime<Utc>, _>("created_at").max(start)
    });
    if sources::due(&schedule, prev).is_some_and(|t| t <= Utc::now()) {
        let scope = tasks::default_scope(s);
        let cursor = last
            .filter(|r| {
                r.get::<String, _>("mapping_version") == s.get::<String, _>("mapping_version")
                    && r.get::<String, _>("data_scope") == "real"
                    && r.get::<Value, _>("scope_params") == scope
                    && r.get::<Option<String>, _>("failure_code").as_deref()
                        != Some("CURSOR_EXPIRED")
            })
            .and_then(|r| r.get::<Option<Value>, _>("cursor_state"))
            .filter(Value::is_string);
        sqlx::query("INSERT INTO collection_tasks(source_id,data_scope,mapping_version,created_by,cursor_state,scope_params) SELECT $1,'real',$2,id,$3,$4 FROM accounts WHERE status='active' AND is_admin ORDER BY id LIMIT 1 ON CONFLICT DO NOTHING")
 .bind(sid).bind(s.get::<String,_>("mapping_version")).bind(cursor).bind(scope).execute(&mut **tx).await.map_err(db)?;
    }
    Ok(())
}
/// 单轮声明待执行任务，按来源先锁来源再锁任务，避免并发调度和停用相互覆盖。
pub async fn run_scheduler_tick(state: &AppState) -> Result<usize> {
    let mut tx = state.pool.begin().await.map_err(db)?;
    let rows = sqlx::query(&format!(
        "{} WHERE s.status='enabled' ORDER BY s.id FOR UPDATE OF s SKIP LOCKED",
        sources::SELECT
    ))
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    let mut total = 0;
    for s in rows {
        schedule(&mut tx, &state.config, &s).await?;
        if sources::ready(&s, &state.config).is_err() {
            continue;
        }
        total+=sqlx::query("UPDATE collection_tasks SET status='running',lease_token=gen_random_uuid(),lease_until=clock_timestamp()+interval '5 minutes',started_at=coalesce(started_at,now()),updated_at=now(),version=version+1 WHERE source_id=$1 AND status IN ('queued','retrying') AND next_attempt_at<=now()")
 .bind(s.get::<i64,_>("id")).execute(&mut *tx).await.map_err(db)?.rows_affected() as usize;
    }
    tx.commit().await.map_err(db)?;
    files::cleanup(state).await?;
    Ok(total)
}

#[test]
fn pipeline_rate_limit_uses_deadline_and_preserves_retry_budget() {
    let now = Utc::now();
    let backoff_at = |seconds, count, retryable| {
        let at = now + Duration::seconds(seconds);
        backoff(
            "SOURCE_RATE_LIMITED",
            &at.to_rfc3339(),
            retryable,
            count,
            now,
        )
    };
    assert_eq!(
        backoff_at(120, 1, true),
        (true, now + Duration::seconds(120))
    );
    assert_eq!(backoff_at(1, 2, true), (true, now + Duration::seconds(8)));
    assert_eq!(
        backoff_at(901, 0, false),
        (false, now + Duration::seconds(901))
    );
    assert_eq!(
        backoff_at(10, 3, true),
        (false, now + Duration::seconds(10))
    );
}
