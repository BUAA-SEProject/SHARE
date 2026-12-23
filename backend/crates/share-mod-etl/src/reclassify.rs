//! DI15. Governance verifies the requested mapping id and version, owns the
//! achievement version, review queue and outbox, and commits or rolls back.
//! The frozen handoff carries a topic UUID and an opaque edition string only.
use serde_json::json;
use share_core::{AppError, tx_handoffs::ClassificationTxWriter};
use share_domain::AuditResult;
use share_storage::{AuditLogInput, PgTx, StorageError, record_audit_in_tx, sha256_hex};
use uuid::Uuid;

pub(crate) struct Writer;

fn conflict(message: &str) -> AppError {
    AppError::Conflict {
        code: "VERSION_OR_STATE_CONFLICT",
        message: message.into(),
    }
}

#[derive(sqlx::FromRow)]
struct Target {
    id: i64,
    public_id: Uuid,
    topic_id: i64,
}

async fn approved_target(tx: &mut PgTx<'_>, topic: Uuid) -> Result<Target, AppError> {
    // Several source codes may map to one topic. The handoff cannot
    // disambiguate them, even if one happens to match an existing row.
    // Lock the FK target before listing mappings. Concurrent inserts must
    // wait, as must approvals of existing drafts for this topic.
    let (topic_id, edition): (i64, String) = sqlx::query_as(
        "SELECT id,system_version FROM topics WHERE public_id=$1 AND active FOR UPDATE",
    )
    .bind(topic)
    .fetch_optional(&mut **tx)
    .await
    .map_err(StorageError::from)?
    .ok_or_else(|| conflict("inactive or missing topic"))?;
    let mut matches: Vec<Target> = sqlx::query_as(
        "WITH candidates AS MATERIALIZED (
             SELECT id,public_id,target_topic_id,target_system_version,status,approved_at,retired_at
             FROM classification_mappings WHERE target_topic_id=$1 ORDER BY id FOR SHARE
         )
         SELECT id,public_id,target_topic_id AS topic_id FROM candidates
         WHERE target_system_version=$2 AND status='approved'
           AND approved_at<=now() AND retired_at IS NULL",
    )
    .bind(topic_id)
    .bind(edition)
    .fetch_all(&mut **tx)
    .await
    .map_err(StorageError::from)?;
    if matches.len() != 1 {
        return Err(conflict(
            "expected one approved mapping for the active topic",
        ));
    }
    Ok(matches.remove(0))
}

#[derive(sqlx::FromRow)]
struct Classification {
    id: i64,
    topic: Uuid,
    mapping: Option<Uuid>,
    mapping_version: Option<String>,
    confirmed_by_human: bool,
}

async fn related(
    tx: &mut PgTx<'_>,
    achievement_id: i64,
    target: &Target,
) -> Result<Vec<Classification>, AppError> {
    // Match by provenance within one target taxonomy, never by a label.
    // Also lock a pre-existing target regardless of provenance so a manual
    // choice is protected and a collision cannot silently merge two sources.
    sqlx::query_as(
        "SELECT c.id,old.public_id AS topic,c.mapping_version,c.confirmed_by_human,
                CASE WHEN prev.target_topic_id=old.id AND prev.target_system_version=old.system_version
                     AND prev.approved_at<=now()
                     AND ((prev.status='approved' AND prev.retired_at IS NULL)
                       OR (prev.status='retired' AND prev.retired_at BETWEEN prev.approved_at AND now()))
                     THEN prev.public_id END AS mapping
         FROM classification_mappings m
         JOIN topics t ON t.id=m.target_topic_id
         JOIN achievement_classifications c ON c.achievement_id=$1
         JOIN topics old ON old.id=c.topic_id AND old.system=t.system
         LEFT JOIN classification_mappings prev ON prev.id=c.mapping_id
           AND (prev.source_system,prev.source_version,prev.source_code)
             = (m.source_system,m.source_version,m.source_code)
         WHERE m.id=$2 AND (prev.id IS NOT NULL OR c.topic_id=t.id)
         ORDER BY c.id FOR UPDATE OF c",
    )
    .bind(achievement_id)
    .bind(target.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| StorageError::from(e).into())
}

async fn protected(
    tx: &mut PgTx<'_>,
    achievement: Uuid,
    target: Uuid,
    rows: &[Classification],
) -> Result<bool, AppError> {
    if rows.iter().any(|c| c.confirmed_by_human) {
        return Ok(true);
    }
    // A completed removal can outlive the classification row itself.
    let mut topics = vec![target.to_string()];
    topics.extend(rows.iter().map(|c| c.topic.to_string()));
    sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM (
             SELECT COALESCE(decision_payload->'governance_proposal',proposal) AS p
             FROM review_cases WHERE target_type='achievement' AND target_public_id=$1
               AND status='resolved' AND decision='correct'
           ) decisions
           WHERE p->>'kind'='classification' AND p->>'action' IN ('add','remove')
             AND p->>'topic_id'=ANY($2::text[]))",
    )
    .bind(achievement)
    .bind(topics)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| StorageError::from(e).into())
}

async fn approved_target_by_id(
    tx: &mut PgTx<'_>,
    mapping_public_id: Uuid,
    topic: Uuid,
) -> Result<Target, AppError> {
    let (topic_id, edition): (i64, String) = sqlx::query_as(
        "SELECT id,system_version FROM topics WHERE public_id=$1 AND active FOR UPDATE",
    )
    .bind(topic)
    .fetch_optional(&mut **tx)
    .await
    .map_err(StorageError::from)?
    .ok_or_else(|| conflict("inactive or missing topic"))?;
    sqlx::query_as(
        "SELECT id,public_id,target_topic_id AS topic_id
         FROM classification_mappings
         WHERE public_id=$1 AND target_topic_id=$2 AND target_system_version=$3
           AND status='approved' AND approved_at<=now() AND retired_at IS NULL
         FOR SHARE",
    )
    .bind(mapping_public_id)
    .bind(topic_id)
    .bind(edition)
    .fetch_optional(&mut **tx)
    .await
    .map_err(StorageError::from)?
    .ok_or_else(|| conflict("approved mapping not found for active topic"))
}

async fn apply_with_target(
    tx: &mut PgTx<'_>,
    achievement_public_id: Uuid,
    target_topic_public_id: Uuid,
    target: Target,
    mapping_version: &str,
) -> Result<bool, AppError> {
    if mapping_version.trim().is_empty()
        || mapping_version.contains('\0')
        || mapping_version.chars().count() > 64
    {
        return Err(AppError::Unprocessable {
            code: "INVALID_INPUT",
            message: "invalid mapping version".into(),
        });
    }
    let (achievement_id, version): (i64, i64) = sqlx::query_as(
        "SELECT id,version FROM achievements WHERE public_id=$1
           AND publication_status IN ('pending_review','published','hidden') FOR UPDATE",
    )
    .bind(achievement_public_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(StorageError::from)?
    .ok_or_else(|| conflict("achievement unavailable for reclassification"))?;
    let rows = related(tx, achievement_id, &target).await?;
    if protected(tx, achievement_public_id, target_topic_public_id, &rows).await? {
        return Ok(false);
    }
    let [old] = rows.as_slice() else {
        return Err(conflict("expected one related classification"));
    };
    let previous = old
        .mapping
        .ok_or_else(|| conflict("classification provenance mismatch"))?;
    if old.topic == target_topic_public_id
        && previous == target.public_id
        && old.mapping_version.as_deref() == Some(mapping_version)
    {
        return Ok(true);
    }

    let change = sqlx::query(
        "UPDATE achievement_classifications
         SET topic_id=$2,mapping_id=$3,mapping_version=$4
         WHERE id=$1 AND NOT confirmed_by_human",
    )
    .bind(old.id)
    .bind(target.topic_id)
    .bind(target.id)
    .bind(mapping_version)
    .execute(&mut **tx)
    .await
    .map_err(StorageError::from)?;
    if change.rows_affected() != 1 {
        return Err(conflict("classification changed during reclassification"));
    }
    record_audit_in_tx(tx, AuditLogInput {
        actor_kind: "system",
        actor_account_db_id: None,
        operator_id: None,
        operation_id: "reclassify_records",
        target_kind: "achievement",
        target_public_id: Some(achievement_public_id),
        result: AuditResult::Succeeded,
        before_version: Some(version),
        after_version: Some(version),
        reason: None,
        request_id: &Uuid::new_v4().to_string(),
        details: json!({
            "before": {"topic_id": old.topic, "mapping_id": previous,
                "version_sha256": old.mapping_version.as_ref().map(|v| sha256_hex(v.as_bytes()))},
            "after": {"topic_id": target_topic_public_id, "mapping_id": target.public_id,
                "version_sha256": sha256_hex(mapping_version.as_bytes())}
        }),
    }).await?;
    Ok(true)
}

#[async_trait::async_trait]
impl ClassificationTxWriter for Writer {
    /// False tells governance to queue a protected manual decision for review.
    /// True includes an exact replay, which makes no second write or audit.
    async fn apply_reclassification(
        &self,
        tx: &mut PgTx<'_>,
        achievement_public_id: Uuid,
        target_topic_public_id: Uuid,
        mapping_version: &str,
    ) -> Result<bool, AppError> {
        let target = approved_target(tx, target_topic_public_id).await?;
        apply_with_target(
            tx,
            achievement_public_id,
            target_topic_public_id,
            target,
            mapping_version,
        )
        .await
    }

    async fn apply_reclassification_for_mapping(
        &self,
        tx: &mut PgTx<'_>,
        achievement_public_id: Uuid,
        mapping_public_id: Uuid,
        target_topic_public_id: Uuid,
        mapping_version: &str,
    ) -> Result<bool, AppError> {
        let target = approved_target_by_id(tx, mapping_public_id, target_topic_public_id).await?;
        apply_with_target(
            tx,
            achievement_public_id,
            target_topic_public_id,
            target,
            mapping_version,
        )
        .await
    }
}
