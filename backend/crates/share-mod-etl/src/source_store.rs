//! Save a reference to an already archived private envelope. All SQL runs
//! in the batch owner's transaction. Task progress is never updated here.
use super::*;
use crate::evidence::scope_name;
use share_domain::TaskId;
use share_storage::PgTx;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct TaskSource {
    task_id: i64,
    source_id: i64,
    #[sqlx(flatten)]
    registration: crate::registration::Registration,
}

const RULE_VERSION: &str = "sp01-v1";

#[derive(Debug)]
pub enum SaveError {
    InvalidObjectKey,
    TaskMismatch,
    VersionOverflow,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for SaveError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

pub struct Saved {
    pub public_id: Uuid,
    pub content_version: i32,
    /// The prior version to check before linking an update to an achievement.
    pub previous_id: Option<Uuid>,
    pub duplicate: bool,
    /// Only a fresh, normalized row can proceed to identity resolution.
    pub cleaned: Option<Cleaned>,
}

impl Quality {
    pub(crate) fn columns(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::RejectedLine(reason) => (
                "quarantined",
                Some(match reason {
                    LineReason::Malformed => "malformed_json",
                    LineReason::InvalidEnvelope => "invalid_envelope",
                    LineReason::Oversize => "oversized_line",
                    LineReason::ScopeMismatch => "scope_mismatch",
                }),
            ),
            Self::Normalized => ("normalized", None),
            Self::MissingIdentity => ("pending_link", Some("missing_source_identity")),
            Self::MissingApplication => ("pending_link", Some("missing_application_number")),
            Self::OutOfScope => ("out_of_scope", Some("out_of_scope")),
            Self::InvalidPaper => ("quarantined", Some("invalid_paper")),
            Self::MissingProjectTitle => ("quarantined", Some("missing_project_title")),
            Self::InvalidProject => ("quarantined", Some("invalid_project")),
            Self::InvalidPatent => ("quarantined", Some("invalid_patent")),
            Self::InvalidAward => ("quarantined", Some("invalid_award")),
        }
    }
}

pub(crate) fn valid_object_key(key: &str) -> bool {
    key.len() <= 1024
        && key.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        })
}

impl PreparedSource {
    pub(crate) fn kind_name(&self) -> Option<&'static str> {
        self.kind.map(|kind| match kind {
            AchievementType::Paper => "paper",
            AchievementType::Project => "project",
            AchievementType::Patent => "patent",
            AchievementType::Award => "award",
        })
    }

    pub(crate) fn db_key(&self, registered: &str) -> String {
        let e = &self.envelope;
        if matches!(self.quality, Quality::RejectedLine(_)) {
            return e.source_record_key.clone();
        }
        if self.quality == Quality::MissingIdentity {
            // This namespace cannot be selected even by a literal external
            // ID equal to the missing-identity envelope's generated key.
            return format!(
                "~etl:unlinked:{}:{}",
                scope_name(e.data_scope),
                e.content_hash
            );
        }
        storage_key(registered, &self.origin, e.data_scope, &e.source_record_key)
    }
}

impl Cleaned {
    // Downstream evidence writes verify the exact persisted locator. The
    // full adapter key remains available in the immutable private envelope.
    fn set_stored_key(&mut self, key: String) {
        let target = match self {
            Self::Paper(v) => &mut v.source_record_key,
            Self::Patent(v) => &mut v.source_record_key,
            Self::Project(v) => &mut v.source_record_key,
            Self::Award(v) => &mut v.source_record_key,
        };
        *target = key;
    }
}

/// The collector supplies the opaque private object key, never a user URL.
/// Replays of any prior identical payload keep the original provenance and
/// cannot reopen a superseded version. A changed payload starts unlinked.
pub async fn save(
    tx: &mut PgTx<'_>,
    task: TaskId,
    source: PreparedSource,
    object_key: &str,
) -> Result<Saved, SaveError> {
    if !valid_object_key(object_key) {
        return Err(SaveError::InvalidObjectKey);
    }
    let e = &source.envelope;
    let scope = scope_name(e.data_scope);
    let kind = source.kind_name();
    // DI09 permits one active worker per source. A transaction-scoped lock
    // also serializes competing first inserts, where there is no row to lock.
    // Read the history in a separate statement after acquiring the lock.
    let TaskSource {task_id, source_id, registration} = sqlx::query_as(
        "SELECT t.id AS task_id,d.id AS source_id,d.source_code,d.name,d.acquisition_method,d.entrypoints,d.allowed_hosts,
                pg_advisory_xact_lock(hashtextextended('share-mod-etl:source:'||d.id::text,0))
         FROM collection_tasks t JOIN data_sources d ON d.id=t.source_id
         WHERE t.public_id=$1 AND t.status='running' AND d.status='enabled'
           AND t.data_scope=$2 AND d.use_basis=$3
           AND ($4=ANY(d.allowed_types) OR ($4::text IS NULL AND d.acquisition_method='file'))",
    )
    .bind(task.into_inner())
    .bind(scope)
    .bind(&e.use_basis)
    .bind(kind)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(SaveError::TaskMismatch)?;
    let matches = match registration.acquisition_method.as_str() {
        "file" => true,
        "api" => registration.adapter() == source.origin,
        _ => registration.source_code == source.origin,
    };
    if !matches {
        return Err(SaveError::TaskMismatch);
    }
    let key = source.db_key(&registration.source_code);
    save_inner(tx, task_id, source_id, scope, source, key, object_key, true).await
}

/// 批次内快速落库：已在 BatchContext::preload 持有按来源咨询锁并预取已有 source_record_key，
/// 省去逐条校验任务元数据及对新记录的 200 次 FOR UPDATE 历史查询。
pub(crate) async fn save_in_batch(
    tx: &mut PgTx<'_>,
    source: PreparedSource,
    object_key: &str,
    ctx: &mut crate::affiliations::BatchContext,
) -> Result<Saved, SaveError> {
    if !valid_object_key(object_key) {
        return Err(SaveError::InvalidObjectKey);
    }
    let e = &source.envelope;
    let scope = scope_name(e.data_scope);
    let kind = source.kind_name();
    let reg = &ctx.meta.registration;
    let allowed = match kind {
        Some(k) => ctx.source.allowed_types.iter().any(|v| v == k),
        None => reg.acquisition_method == "file",
    };
    if scope != ctx.source.data_scope || e.use_basis != ctx.source.use_basis || !allowed {
        return Err(SaveError::TaskMismatch);
    }
    let matches = match reg.acquisition_method.as_str() {
        "file" => true,
        "api" => reg.adapter() == source.origin,
        _ => reg.source_code == source.origin,
    };
    if !matches {
        return Err(SaveError::TaskMismatch);
    }
    let key = source.db_key(&reg.source_code);
    let check_prior = ctx.existing_source_keys.contains(&key);
    let saved = save_inner(
        tx,
        ctx.source.task_id,
        ctx.meta.source_id,
        scope,
        source,
        key.clone(),
        object_key,
        check_prior,
    )
    .await?;
    ctx.existing_source_keys.insert(key);
    Ok(saved)
}

#[allow(clippy::too_many_arguments)]
async fn save_inner(
    tx: &mut PgTx<'_>,
    task_id: i64,
    source_id: i64,
    scope: &str,
    mut source: PreparedSource,
    key: String,
    object_key: &str,
    check_prior: bool,
) -> Result<Saved, SaveError> {
    let e = &source.envelope;
    let prior: Option<(Uuid, i32, bool, String)> = if check_prior {
        sqlx::query_as(
            "SELECT public_id,content_version,payload_hash=$3 AS same,data_scope
             FROM source_records WHERE source_id=$1 AND source_record_key=$2
             ORDER BY same DESC,content_version DESC LIMIT 1 FOR UPDATE",
        )
        .bind(source_id)
        .bind(&key)
        .bind(&e.content_hash)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        None
    };
    let (content_version, previous_id) = match prior {
        Some((_, _, _, s)) if s != scope => return Err(SaveError::TaskMismatch),
        Some((public_id, content_version, true, _)) => {
            return Ok(Saved {
                public_id,
                content_version,
                previous_id: None,
                duplicate: true,
                cleaned: None,
            });
        }
        Some((id, version, false, _)) => (
            version.checked_add(1).ok_or(SaveError::VersionOverflow)?,
            Some(id),
        ),
        None => (1, None),
    };
    let (status, reason) = source.quality.columns();
    let public_id: Uuid = sqlx::query_scalar(
        "INSERT INTO source_records (source_id,source_record_key,content_version,payload_hash,
            raw_object_key,source_url,use_basis,data_scope,rule_version,quality_status,
            quarantine_reason,task_id,fetched_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) RETURNING public_id",
    )
    .bind(source_id)
    .bind(&key)
    .bind(content_version)
    .bind(&e.content_hash)
    .bind(object_key)
    .bind(&source.source_url)
    .bind(&e.use_basis)
    .bind(scope)
    .bind(RULE_VERSION)
    .bind(status)
    .bind(reason)
    .bind(task_id)
    .bind(e.captured_at)
    .fetch_one(&mut **tx)
    .await?;
    if let Some(cleaned) = &mut source.cleaned {
        cleaned.set_stored_key(key);
    }
    Ok(Saved {
        public_id,
        content_version,
        previous_id,
        duplicate: false,
        cleaned: source.cleaned,
    })
}

#[cfg(test)]
#[path = "source_store_tests.rs"]
pub(crate) mod db;
