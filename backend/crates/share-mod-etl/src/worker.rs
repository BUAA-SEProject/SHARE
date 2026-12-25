//! Only 02 dispatches and renews tasks. Each pass processes at most one page
//! per active source. A source lock spans the fetch, without an open SQL
//! transaction. The batch transaction rechecks both lease and input snapshot.
use crate::{
    batch::{self, Batch, BatchFailure, Execution, InputStamp, storage_error},
    source::PreparedSource,
    transport::FetchError,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use share_core::{AppError, AppState};
use share_domain::{DataScope, TaskId};
use share_storage::sha256_hex;
use sqlx::{Either, PgConnection, postgres::PgAdvisoryLock};
use uuid::Uuid;

#[path = "worker_api.rs"]
pub(crate) mod api;
#[path = "worker_files.rs"]
mod files;
#[path = "worker_pdf.rs"]
mod pdf;
#[path = "worker_store.rs"]
mod store;
pub use store::S3Archive;

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;

struct Page {
    rows: Vec<PreparedSource>,
    cursor: Option<String>,
    last: bool,
    pub total_count: Option<usize>,
}

trait RawStore {
    async fn get(&self, key: &str, size: usize) -> Result<Vec<u8>, Failure>;
    async fn get_shared(
        &self,
        key: &str,
        size: usize,
    ) -> Result<std::sync::Arc<Vec<u8>>, Failure> {
        self.get(key, size).await.map(std::sync::Arc::new)
    }
    async fn put(&self, key: &str, body: Vec<u8>) -> Result<(), Failure>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    InvalidInput,
    InvalidCursor,
    Storage,
    Unrecognized,
    Limit,
    Scope,
    Integrity,
    Mapping,
    Configuration,
    Fetch(FetchError),
}

impl Failure {
    fn report(self, now: DateTime<Utc>) -> BatchFailure {
        let mut next_allowed_at = None;
        let code = match self {
            Self::InvalidInput => "INVALID_INPUT",
            Self::InvalidCursor => "INVALID_CURSOR",
            Self::Storage => "STORAGE_FAILURE",
            Self::Unrecognized => "UNRECOGNIZED_FILE",
            Self::Limit => "IMPORT_LIMIT_EXCEEDED",
            Self::Scope => "SOURCE_SCOPE_MISMATCH",
            Self::Integrity => "IMPORT_INTEGRITY_MISMATCH",
            Self::Mapping => "MAPPING_VERSION_MISMATCH",
            Self::Configuration => "STORAGE_UNCONFIGURED",
            Self::Fetch(error) => match error {
                FetchError::RateLimited(wait) => {
                    next_allowed_at = Some(
                        chrono::Duration::from_std(wait)
                            .ok()
                            .and_then(|d| now.checked_add_signed(d))
                            .unwrap_or(DateTime::<Utc>::MAX_UTC),
                    );
                    "SOURCE_RATE_LIMITED"
                }
                FetchError::Unconfigured => "SOURCE_UNCONFIGURED",
                FetchError::Unregistered => "SOURCE_UNREGISTERED",
                FetchError::InvalidWindow => "INVALID_WINDOW",
                FetchError::Authorization => "SOURCE_AUTHORIZATION_FAILED",
                FetchError::Transient => "SOURCE_RETRIES_EXHAUSTED",
                FetchError::CursorExpired | FetchError::Rejected(410) => "CURSOR_EXPIRED",
                FetchError::Rejected(_) => "SOURCE_REJECTED",
                FetchError::InvalidResponse | FetchError::PagingUnverified => {
                    "SOURCE_STRUCTURE_CHANGED"
                }
            },
        };
        // 瞬时故障已在适配器内完成重试。限流由调度器统一计数。
        BatchFailure {
            code,
            retryable: self == Self::Storage
                || matches!(self, Self::Fetch(FetchError::RateLimited(d)) if d <= std::time::Duration::from_secs(900)),
            next_allowed_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct Task {
    #[sqlx(flatten)]
    stamp: InputStamp,
    #[sqlx(flatten)]
    registration: crate::registration::Registration,
    use_basis: String,
    allowed_types: Vec<String>,
    seq: i64,
    cursor_matches: bool,
}

// The second read is deliberate: a competing tick can complete a page
// between candidate discovery and acquisition of the per-source lock.
async fn snapshot(
    conn: &mut PgConnection,
    execution: Execution,
    source_id: i64,
) -> Result<Option<Task>, AppError> {
    sqlx::query_as(
        "SELECT t.source_id,d.version AS source_version,t.data_scope,t.scope_params,
        t.mapping_version,d.mapping_version AS source_mapping,t.parent_task_id,
        t.preview_id,t.cursor_state,t.batch_size,
        d.source_code,d.name,d.acquisition_method,d.use_basis,d.allowed_types,d.allowed_hosts,d.entrypoints,
        COALESCE(prev.batch_seq::bigint,0)+1 AS seq,
        (prev.batch_seq IS NULL OR (prev.committed_cursor IS NOT NULL
          AND prev.committed_cursor IS NOT DISTINCT FROM t.cursor_state)) AS cursor_matches
        FROM collection_tasks t JOIN data_sources d ON d.id=t.source_id
        LEFT JOIN LATERAL (SELECT batch_seq,committed_cursor FROM collection_batch_receipts
            WHERE task_id=t.id ORDER BY batch_seq DESC LIMIT 1) prev ON true
        WHERE t.public_id=$1 AND t.execution_version=$2 AND t.lease_token=$3 AND t.source_id=$4
        AND t.status='running' AND d.status='enabled' AND t.lease_until>clock_timestamp()")
        .bind(execution.task_id.into_inner()).bind(execution.execution_version)
        .bind(execution.lease_token).bind(source_id)
        .fetch_optional(&mut *conn).await.map_err(|_|storage_error())
}

#[derive(sqlx::FromRow)]
struct Upload {
    file_ref: Uuid,
    object_key: String,
    declared_format: String,
    sha256: String,
    byte_size: i64,
}

impl Upload {
    fn check_scope(&self, params: &serde_json::Value) -> Result<(), Failure> {
        let fields = params.as_object().ok_or(Failure::InvalidInput)?;
        for (key, value) in fields {
            match key.as_str() {
                "file_ref" if *value == serde_json::json!(self.file_ref) => (),
                "sha256" | "file_sha256" if *value == self.sha256 => (),
                "file_ref" | "sha256" | "file_sha256" => return Err(Failure::Integrity),
                "kind" | "year" | "years" | "allowed_types" => (),
                _ => return Err(Failure::InvalidInput),
            }
        }
        Ok(())
    }
}

// A recovery task cannot consume the unique preview twice. Follow its
// same-source ancestors to the task that originally consumed the preview.
// UNION also terminates on a malformed parent cycle. Expiry checks belong
// to preview consumption: a retained, referenced original may be older.
async fn original(conn: &mut PgConnection, id: TaskId) -> Result<Option<Upload>, Failure> {
    sqlx::query_as(
        "WITH RECURSIVE lineage AS (
            SELECT id,parent_task_id,source_id,data_scope,mapping_version,preview_id,created_by,scope_params
            FROM collection_tasks WHERE public_id=$1
            UNION
            SELECT p.id,p.parent_task_id,p.source_id,p.data_scope,p.mapping_version,p.preview_id,p.created_by,p.scope_params
            FROM lineage c JOIN collection_tasks p ON p.id=c.parent_task_id
             AND p.source_id=c.source_id AND p.data_scope=c.data_scope
             AND p.mapping_version=c.mapping_version AND p.scope_params=c.scope_params
             AND c.preview_id IS NULL
        )
        SELECT f.public_id AS file_ref,f.object_key,f.declared_format,f.sha256,f.byte_size
        FROM lineage l JOIN data_sources d ON d.id=l.source_id
        JOIN import_previews p ON p.id=l.preview_id AND p.source_id=l.source_id
          AND p.source_version=d.version AND p.mapping_version=l.mapping_version
          AND p.data_scope=l.data_scope AND p.uploader_account_id=l.created_by
          AND p.consumed_at IS NOT NULL
        JOIN stored_import_files f ON f.id=p.import_file_id
          AND f.uploader_account_id=p.uploader_account_id AND f.sha256=p.file_sha256
        WHERE l.parent_task_id IS NULL")
        .bind(id.into_inner()).fetch_optional(&mut *conn).await.map_err(|_|Failure::Storage)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dataset {
    dataset_name: String,
    data_scope: Option<DataScope>,
}

impl Dataset {
    fn parse(params: &serde_json::Value, scope: DataScope) -> Result<Self, Failure> {
        let dataset: Self =
            serde_json::from_value(params.clone()).map_err(|_| Failure::InvalidInput)?;
        if dataset.data_scope.is_some_and(|value| value != scope) {
            return Err(Failure::Scope);
        }
        Ok(dataset)
    }
}

fn cursor_value(stamp: &InputStamp, seq: i64) -> Result<Option<&str>, Failure> {
    let Some(cursor) = stamp.cursor_state.as_ref() else {
        return Ok(None);
    };
    if let Some(value) = cursor.as_str().filter(|v| !v.is_empty()) {
        return Ok(Some(value));
    }
    // AC35 的旧恢复标记只在子任务首批有效。当前适配器可从原查询的开头重拉。
    if seq == 1
        && stamp.parent_task_id.is_some()
        && let Some(fields) = cursor.as_object()
    {
        let start = cursor["offset"] == 0
            || cursor["from"]
                .as_str()
                .is_some_and(|s| s.parse::<DateTime<Utc>>().is_ok());
        if start
            && fields
                .keys()
                .all(|k| matches!(k.as_str(), "offset" | "from" | "shard"))
        {
            return Ok(None);
        }
    }
    Err(Failure::InvalidCursor)
}

/// 按内容哈希两级前缀分桶（256×256），避免 RustFS/对象存储单目录膨胀至数十万子目录。
pub(super) fn envelope_key(bytes: &[u8]) -> String {
    let digest = sha256_hex(bytes);
    format!("etl/envelopes/{}/{}/{}.json", &digest[..2], &digest[2..4], digest)
}

/// 兼容校验新分桶路径与历史扁平路径 `etl/envelopes/<sha256>.json`。
pub(super) fn is_valid_envelope_key(key: &str, bytes: &[u8]) -> bool {
    let digest = sha256_hex(bytes);
    key == format!("etl/envelopes/{}/{}/{}.json", &digest[..2], &digest[2..4], digest)
        || key == format!("etl/envelopes/{digest}.json")
}

async fn archive_row(
    raw: &impl RawStore,
    row: &PreparedSource,
) -> Result<(String, usize), Failure> {
    let bytes = row.private_bytes();
    let key = envelope_key(&bytes);
    let size = bytes.len();
    raw.put(&key, bytes).await?;
    Ok((key, size))
}

async fn archive_keys(
    raw: &impl RawStore,
    rows: &[PreparedSource],
) -> Result<Vec<String>, Failure> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    // 16 路连续流式归档，严格遵守并行上限 16、消除分块同步栅栏尾延迟并保留批次行序。
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = tokio::sync::Mutex::new(vec![String::new(); rows.len()]);
    let worker = || async {
        loop {
            let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(row) = rows.get(idx) else {
                return Ok::<(), Failure>(());
            };
            let (key, _) = archive_row(raw, row).await?;
            results.lock().await[idx] = key;
        }
    };
    let eight = || async {
        tokio::try_join!(
            worker(),
            worker(),
            worker(),
            worker(),
            worker(),
            worker(),
            worker(),
            worker()
        )?;
        Ok::<(), Failure>(())
    };
    tokio::try_join!(eight(), eight())?;
    Ok(results.into_inner())
}

impl Task {
    fn cursor(&self) -> Result<Option<&str>, Failure> {
        if self.stamp.mapping_version != self.stamp.source_mapping {
            return Err(Failure::Mapping);
        }
        if !self.cursor_matches {
            return Err(Failure::InvalidCursor);
        }
        cursor_value(&self.stamp, self.seq)
    }

    async fn read(
        &self,
        state: &AppState,
        conn: &mut PgConnection,
        id: TaskId,
        raw: &impl RawStore,
    ) -> Result<Page, Failure> {
        let cursor = self.cursor()?;
        if self.registration.acquisition_method == "api" && self.stamp.preview_id.is_none() {
            return api::read(state, self, cursor, raw).await;
        }
        if self.registration.acquisition_method != "file" {
            return Err(Failure::InvalidInput);
        }
        let scope = match self.stamp.data_scope.as_str() {
            "real" => DataScope::Real,
            "simulated" => DataScope::Simulated,
            _ => return Err(Failure::Scope),
        };
        let size = self.stamp.batch_size as usize;
        let basis = self.use_basis.clone();
        let cursor = cursor.map(str::to_owned);
        let at = Utc::now();
        if self.stamp.preview_id.is_none() && self.stamp.scope_params.get("dataset_name").is_some()
        {
            let dataset = Dataset::parse(&self.stamp.scope_params, scope)?;
            // Only controlled internal datasets may use this mode. A recovery
            // can never relabel a consumed upload as a trusted seed.
            if self.stamp.parent_task_id.is_some() {
                let internal: bool = sqlx::query_scalar(
                    "WITH RECURSIVE chain AS (
                        SELECT id,parent_task_id,source_id,scope_params,data_scope,mapping_version,preview_id
                        FROM collection_tasks WHERE public_id=$1
                        UNION
                        SELECT p.id,p.parent_task_id,p.source_id,p.scope_params,p.data_scope,p.mapping_version,p.preview_id
                        FROM chain c JOIN collection_tasks p ON p.id=c.parent_task_id
                        AND p.source_id=c.source_id AND p.scope_params=c.scope_params AND p.data_scope=c.data_scope
                        AND p.mapping_version=c.mapping_version AND c.preview_id IS NULL)
                     SELECT EXISTS(SELECT 1 FROM chain WHERE parent_task_id IS NULL AND preview_id IS NULL)")
                    .bind(id.into_inner()).fetch_one(&mut *conn).await.map_err(|_|Failure::Storage)?;
                if !internal {
                    return Err(Failure::Integrity);
                }
            }
            return tokio::task::spawn_blocking(move || {
                files::dataset(
                    &dataset.dataset_name,
                    scope,
                    cursor.as_deref(),
                    size,
                    &basis,
                    at,
                )
            })
            .await
            .map_err(|_| Failure::Storage)?;
        }
        let upload = original(conn, id).await?.ok_or(Failure::Integrity)?;
        upload.check_scope(&self.stamp.scope_params)?;
        let len = usize::try_from(upload.byte_size).map_err(|_| Failure::Limit)?;
        if !(1..=20 * 1024 * 1024).contains(&len) {
            return Err(Failure::Limit);
        }
        let is_pdf = upload.declared_format == "pdf";
        if is_pdf && (scope != DataScope::Real || self.registration.adapter() != "cie_award") {
            return Err(Failure::Scope);
        }
        let bytes = raw.get_shared(&upload.object_key, len).await?;
        tokio::task::spawn_blocking(move || {
            if bytes.len() != len || sha256_hex(&bytes) != upload.sha256 {
                return Err(Failure::Integrity);
            }
            if is_pdf {
                pdf::read(&bytes, cursor.as_deref(), size, &basis, at)
            } else if upload.declared_format == "jsonl" {
                files::upload_with_hash(
                    &bytes,
                    &upload.sha256,
                    scope,
                    cursor.as_deref(),
                    size,
                    &basis,
                    at,
                )
            } else {
                Err(Failure::Unrecognized)
            }
        })
        .await
        .map_err(|_| Failure::Storage)?
    }

    async fn archive(&self, raw: &impl RawStore, page: Page, seq: i32) -> Result<Batch, Failure> {
        if page
            .rows
            .iter()
            .filter_map(PreparedSource::kind_name)
            .any(|kind| !self.allowed_types.iter().any(|v| v == kind))
        {
            return Err(Failure::Scope);
        }
        let mut source_envelopes = Vec::with_capacity(page.rows.len());
        let mut pending = api::pending_lens(self).into_iter();
        let mut unarchived = Vec::new();
        for row in page.rows {
            match pending.next() {
                Some((key, _)) => source_envelopes.push((row, key)),
                None => unarchived.push(row),
            }
        }
        // 并行归档原始信封以降低对象存储往返延迟，同时保持批次内原始行序。
        let keys = archive_keys(raw, &unarchived).await?;
        source_envelopes.extend(unarchived.into_iter().zip(keys));
        Ok(Batch {
            batch_seq: seq,
            source_envelopes,
            cursor: page.cursor,
            last: page.last,
        })
    }
}

// 上游总数覆盖整条续跑链。当前任务的已处理量包含刚写入的批次，不能再从总数中扣除。
pub(crate) async fn fill_estimated_total(
    tx: &mut share_storage::PgTx<'_>,
    task_id: i64,
    total: usize,
) -> Result<(), AppError> {
    sqlx::query(
        "WITH RECURSIVE ancestors AS (
            SELECT p.id,p.parent_task_id,p.processed_count
            FROM collection_tasks t JOIN collection_tasks p ON p.id=t.parent_task_id
            WHERE t.id=$1
            UNION
            SELECT p.id,p.parent_task_id,p.processed_count
            FROM ancestors a JOIN collection_tasks p ON p.id=a.parent_task_id
         )
         UPDATE collection_tasks
         SET estimated_total=GREATEST(processed_count,
             $2::bigint - (SELECT COALESCE(sum(processed_count),0) FROM ancestors))
         WHERE id=$1 AND estimated_total IS NULL",
    )
    .bind(task_id)
    .bind(i64::try_from(total).map_err(|_| storage_error())?)
    .execute(&mut **tx)
    .await
    .map_err(|_| storage_error())?;
    Ok(())
}

// 按来源最近一次提交的回执限速，切换任务或重启后仍然有效。OpenAlex 持 Key 允许 10 req/s，
// 剩余冷却 <=250ms 时直接原地短等，避免返回 0 触发主循环 WORKER_POLL_MS=1000ms 空睡。
async fn cooldown_remaining(
    conn: &mut PgConnection,
    source: i64,
    adapter: &str,
) -> Result<std::time::Duration, AppError> {
    let ms: f64 = sqlx::query_scalar(
        "SELECT COALESCE(GREATEST(0, EXTRACT(EPOCH FROM (
            MAX(r.committed_at) + CASE
                WHEN $2='lens_patents' THEN interval '6500 milliseconds'
                WHEN $2 IN ('openalex','openalex_awards') THEN interval '200 milliseconds'
                ELSE interval '1 second' END
            - clock_timestamp())) * 1000.0), 0)::float8
         FROM collection_tasks t JOIN collection_batch_receipts r ON r.task_id=t.id
         WHERE t.source_id=$1
           AND r.committed_at > clock_timestamp() - interval '10 seconds'",
    )
    .bind(source)
    .bind(adapter)
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| storage_error())?;
    Ok(std::time::Duration::from_millis(ms.ceil() as u64))
}

async fn run(
    state: &AppState,
    raw: &impl RawStore,
    exec: Execution,
    source: i64,
    source_public: Uuid,
) -> Result<usize, AppError> {
    let conn = state.pool.acquire().await.map_err(|_| storage_error())?;
    let lock = PgAdvisoryLock::new(format!("share-mod-etl:worker:{source_public}"));
    let Either::Left(mut conn) = lock.try_acquire(conn).await.map_err(|_| storage_error())? else {
        return Ok(0);
    };
    let Some(task) = snapshot(&mut conn, exec, source).await? else {
        return Ok(0);
    };
    if task.registration.acquisition_method == "api" && api::pending_lens(&task).is_empty() {
        let wait = cooldown_remaining(&mut conn, source, task.registration.adapter()).await?;
        if wait > std::time::Duration::from_millis(250) {
            return Ok(0);
        }
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
    let seq = i32::try_from(task.seq).map_err(|_| storage_error())?;
    let input = match task.read(state, &mut conn, exec.task_id, raw).await {
        Ok(page) => {
            let total = page.total_count;
            task.archive(raw, page, seq)
                .await
                .map(|batch| (batch, total))
        }
        Err(e) => Err(e),
    };
    match input {
        Ok((batch, total)) => {
            batch::process_on(&mut conn, state, exec, batch, Some(&task.stamp), total).await?
        }
        Err(failure) => {
            batch::fail_on(
                &mut conn,
                state,
                exec,
                seq,
                Some(&task.stamp),
                failure.report(Utc::now()),
            )
            .await?
        }
    };
    Ok(1)
}

async fn tick_with(state: &AppState, raw: &impl RawStore) -> Result<usize, AppError> {
    let candidates: Vec<(Uuid, i64, Uuid, i64, Uuid)> = sqlx::query_as(
        "SELECT t.public_id,t.execution_version,t.lease_token,t.source_id,d.public_id
        FROM collection_tasks t JOIN data_sources d ON d.id=t.source_id
        WHERE t.status='running' AND t.lease_until>clock_timestamp() AND d.status='enabled'
        ORDER BY t.id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| storage_error())?;
    if candidates.len() <= 1 {
        let mut total = 0;
        let mut first_error = None;
        for (id, execution_version, lease_token, source, source_public) in candidates {
            let exec = Execution {
                task_id: TaskId(id),
                execution_version,
                lease_token,
            };
            match run(state, raw, exec, source, source_public).await {
                Ok(count) => total += count,
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        return first_error.map_or(Ok(total), Err);
    }
    // 多活跃数据源并行拉取与入库（各源持独立咨询锁，互不串行阻塞）。
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: tokio::sync::Mutex<Vec<Option<Result<usize, AppError>>>> =
        tokio::sync::Mutex::new((0..candidates.len()).map(|_| None).collect());
    let worker = || async {
        loop {
            let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(&(id, execution_version, lease_token, source, source_public)) =
                candidates.get(idx)
            else {
                return;
            };
            let exec = Execution {
                task_id: TaskId(id),
                execution_version,
                lease_token,
            };
            let outcome = run(state, raw, exec, source, source_public).await;
            results.lock().await[idx] = Some(outcome);
        }
    };
    tokio::join!(worker(), worker(), worker(), worker());
    let mut total = 0;
    let mut first_error = None;
    for outcome in results.into_inner().into_iter().flatten() {
        match outcome {
            Ok(count) => total += count,
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    first_error.map_or(Ok(total), Err)
}

pub(crate) async fn tick(state: &AppState) -> Result<usize, AppError> {
    let raw = store::Archive::new(&state.config).map_err(|_| storage_error())?;
    tick_with(state, &raw).await
}
