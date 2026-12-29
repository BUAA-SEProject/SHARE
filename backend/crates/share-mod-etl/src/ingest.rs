//! One verified observation within process_batch. The caller owns the batch
//! transaction, review writer, receipt and event delivery.
#[path = "matching.rs"]
mod matching;
use crate::source::{PreparedSource, SaveError};
use crate::{
    affiliations, contributor,
    details::{self, Draft},
    evidence::{self, Change},
    source::{self, Cleaned, Quality, Saved},
};
use matching::{Choices, Current, title_key};
use serde_json::{Value, json};
use share_core::tx_handoffs::AutoReviewCaseInput;
use share_domain::AuditResult;
use share_domain::{AchievementId, ScholarId, TaskId};
use share_storage::{AuditLogInput, record_audit_in_tx};
use share_storage::{PgTx, StorageError};
use sqlx::Acquire;
use uuid::Uuid;

#[derive(Debug)]
pub enum IngestError {
    Source(SaveError),
    Storage(StorageError),
    InvalidState,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Disposition {
    New,
    Updated,
    Duplicate,
    Quarantined,
}
#[derive(Clone, Copy)]
pub(crate) struct VerifiedLink<'a> {
    pub batch: &'a affiliations::BatchContext,
    pub work: i64,
    pub target: Uuid,
    pub content_version: i32,
}

pub struct Outcome {
    pub(crate) wake_work: Option<i64>,
    pub(crate) achievement_meta: Option<(String, String, Option<i16>)>,
    pub(crate) before_statistical_year: Option<Option<i16>>,
    pub source_id: Uuid,
    pub published: bool,
    pub disposition: Disposition,
    pub achievement: Option<(AchievementId, i64)>,
    pub reviews: Vec<AutoReviewCaseInput>,
    pub published_scholars: Vec<(ScholarId, i64)>,
    pub scholars: u64,
    pub organizations: u64,
    pub contributions: u64,
    pub classifications: u64,
    pub reason: Option<&'static str>,
}

impl From<sqlx::Error> for IngestError {
    fn from(e: sqlx::Error) -> Self {
        Self::Storage(e.into())
    }
}
impl Outcome {
    fn initial(saved: &Saved) -> Self {
        Self {
            wake_work: None,
            achievement_meta: None,
            before_statistical_year: None,
            source_id: saved.public_id,
            published: false,
            disposition: if saved.duplicate {
                Disposition::Duplicate
            } else {
                Disposition::Quarantined
            },
            achievement: None,
            reviews: vec![],
            published_scholars: vec![],
            scholars: 0,
            organizations: 0,
            contributions: 0,
            classifications: 0,
            reason: None,
        }
    }

    fn review(
        &mut self,
        case: &str,
        reason: &'static str,
        target: Option<Uuid>,
        candidates: Vec<Value>,
    ) {
        self.reviews.push(AutoReviewCaseInput {
            case_type: case.into(),
            severity: match case {
                "possible_duplicate" | "identifier_conflict" => "S1",
                _ => "S2",
            }
            .into(),
            target_type: target.map(|_| "achievement".into()),
            target_public_id: target,
            source_record_ids: vec![self.source_id],
            quarantine_reason: Some(reason.into()),
            candidates: Value::Array(candidates),
        })
    }

    async fn quarantine(
        mut self,
        tx: &mut PgTx<'_>,
        reason: &'static str,
        old: Option<&Current>,
        candidates: Vec<Value>,
    ) -> Result<Self, IngestError> {
        let row = sqlx::query(
            "UPDATE source_records SET quality_status='quarantined',quarantine_reason=$2
              WHERE public_id=$1 AND achievement_id IS NULL AND quality_status='normalized'",
        )
        .bind(self.source_id)
        .bind(reason)
        .execute(&mut **tx)
        .await?;
        if row.rows_affected() != 1 {
            return Err(IngestError::InvalidState);
        }
        self.reason = Some(reason);
        self.review(
            if old.is_some() {
                "identifier_conflict"
            } else {
                "identity_unknown"
            },
            reason,
            old.map(|r| r.public_id),
            candidates,
        );
        Ok(self)
    }
}

fn candidate(
    source: &Saved,
    id: Uuid,
    version: i64,
    title: &str,
    matched: &[&str],
    conflicts: Value,
) -> Value {
    json!({"target_type":"achievement","target_id":id,"version":version,"display_name":title,
        "matched_fields":matched,"conflicting_fields":conflicts,
        "evidence":[{"kind":"source_record","source_record_id":source.public_id,
          "source_version":source.content_version,"explanation":"SP02 来源版本与候选成果逐字段比对"}]})
}

fn conflict(source: &Saved, row: &Current, fields: Value) -> Value {
    let matched = if row.same_key {
        &["source_record_key"][..]
    } else if fields
        .as_array()
        .is_some_and(|v| v.contains(&json!("primary_identifier")))
    {
        &[]
    } else {
        &["primary_identifier"][..]
    };
    candidate(
        source,
        row.public_id,
        row.version,
        &row.title,
        matched,
        fields,
    )
}

#[derive(sqlx::FromRow)]
struct Written {
    id: i64,
    public_id: Uuid,
    version: i64,
}

async fn persist(
    tx: &mut PgTx<'_>,
    old: Option<&Current>,
    scope: &str,
    d: &Draft,
    published: bool,
) -> Result<Written, IngestError> {
    let normalized = title_key(&d.title);
    let row = if let Some(old) = old {
        sqlx::query_as(
            "UPDATE achievements SET title=$1,normalized_title=left($2,500),statistical_year=$3,
           date_precision=$4,venue=$5,keywords=$6,type_details=$7,version=version+1,updated_at=now()
           WHERE id=$8 AND version=$9 AND publication_status='published' AND data_scope=$10
           RETURNING id,public_id,version",
        )
        .bind(&d.title)
        .bind(normalized)
        .bind(d.year)
        .bind(d.precision)
        .bind(&d.venue)
        .bind(&d.keywords)
        .bind(&d.details)
        .bind(old.id)
        .bind(old.version)
        .bind(scope)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        sqlx::query_as("INSERT INTO achievements (type,title,normalized_title,statistical_year,date_precision,
           primary_identifier,doi,venue,keywords,type_details,data_scope,publication_status,published_at)
           VALUES ($1,$2,left($3,500),$4,$5,$6,$7,$8,$9,$10,$11,
               CASE WHEN $12 THEN 'published' ELSE 'pending_review' END,CASE WHEN $12 THEN now() END)
           ON CONFLICT DO NOTHING RETURNING id,public_id,version")
          .bind(d.kind).bind(&d.title).bind(normalized).bind(d.year).bind(d.precision).bind(&d.primary)
          .bind(&d.doi).bind(&d.venue).bind(&d.keywords).bind(&d.details).bind(scope).bind(published)
          .fetch_optional(&mut **tx).await?
    };
    // A concurrent first insert or lost optimistic update must abort the
    // batch. A retry resolves the identity against the newly committed row.
    row.ok_or(IngestError::InvalidState)
}

async fn link(
    tx: &mut PgTx<'_>,
    source: Uuid,
    row: &Written,
    cleaned: &Cleaned,
) -> Result<Change, IngestError> {
    let update = sqlx::query(
        "UPDATE source_records SET achievement_id=$1 WHERE public_id=$2
       AND quality_status='normalized' AND achievement_id IS NULL",
    )
    .bind(row.id)
    .bind(source)
    .execute(&mut **tx)
    .await?;
    if update.rows_affected() != 1 {
        return Err(IngestError::InvalidState);
    }
    Ok(match cleaned {
        Cleaned::Patent(p) => evidence::save_publication(tx, source, p).await?,
        Cleaned::Project(p) => evidence::save_fundings(tx, source, p).await?,
        _ => Change::Unchanged,
    })
}

async fn audit(
    tx: &mut PgTx<'_>,
    task: TaskId,
    saved: &Saved,
    row: &Written,
    choices: &Choices,
    weak: bool,
) -> Result<(), IngestError> {
    record_audit_in_tx(tx,AuditLogInput{
        actor_kind:"system",actor_account_db_id:None,operator_id:None,
        operation_id:"process_batch",target_kind:"achievement",target_public_id:Some(row.public_id),
        result:AuditResult::Succeeded,before_version:(row.version>1).then_some(row.version-1),
        after_version:Some(row.version),reason:None,request_id:&task.into_inner().to_string(),
        details:json!({"actor":"source_worker","source_record_id":saved.public_id,
            "source_version":saved.content_version,"fields":choices.selected,"rule_version":"sp02-v1",
            "duplicate_risk":weak})
    }).await.map_err(IngestError::Storage)?;
    Ok(())
}

/// A business conflict keeps only the new source observation for review.
/// On an error the caller must roll back the batch, including that observation.
pub async fn ingest(
    tx: &mut PgTx<'_>,
    task: TaskId,
    source: PreparedSource,
    object_key: &str,
) -> Result<Outcome, IngestError> {
    ingest_in_batch(tx, task, source, object_key, None).await
}

pub(crate) async fn ingest_in_batch(
    tx: &mut PgTx<'_>,
    task: TaskId,
    source: PreparedSource,
    object_key: &str,
    mut ctx: Option<&mut affiliations::BatchContext>,
) -> Result<Outcome, IngestError> {
    let quality = source.quality();
    let raw = source.raw_record().map_err(|_| IngestError::InvalidState)?;
    let saved = match ctx.as_deref_mut() {
        Some(batch) => source::store::save_in_batch(tx, source, object_key, batch)
            .await
            .map_err(IngestError::Source)?,
        None => source::save(tx, task, source, object_key)
            .await
            .map_err(IngestError::Source)?,
    };
    let mut out = Outcome::initial(&saved);
    if saved.duplicate {
        return Ok(out);
    }
    let Some(cleaned) = saved.cleaned.as_ref() else {
        let reason = quality.columns().1.ok_or(IngestError::InvalidState)?;
        out.reason = Some(reason);
        if !matches!(quality, Quality::OutOfScope | Quality::MissingProjectTitle) {
            let case = match quality {
                Quality::RejectedLine(_) => "source_format_changed",
                Quality::MissingIdentity | Quality::MissingApplication => "identity_unknown",
                _ => "field_missing",
            };
            out.review(case, reason, None, vec![]);
        }
        return Ok(out);
    };
    let raw = raw.ok_or(IngestError::InvalidState)?;
    let scope = evidence::scope_name(raw.data_scope);
    let mut d = details::project(cleaned);
    let skip_strong = ctx.as_deref().is_some_and(|batch| {
        saved.previous_id.is_none()
            && d.kind != "award"
            && !d.doi.as_deref().is_some_and(|v| batch.existing_dois.contains(v))
            && !d.primary.as_deref().is_some_and(|p| {
                batch
                    .existing_primaries
                    .contains(&(d.kind.to_owned(), p.to_owned()))
            })
    });
    let rows = if skip_strong {
        Vec::new()
    } else {
        let Some(rows) = matching::strong(tx, saved.previous_id, &d, scope).await? else {
            return out.quarantine(tx, "ambiguous_identity", None, vec![]).await;
        };
        rows
    };
    let old = rows.first();
    if rows.len() > 1 {
        let candidates = rows
            .iter()
            .map(|r| conflict(&saved, r, json!(["primary_identifier"])))
            .collect();
        return out
            .quarantine(tx, "ambiguous_identity", old, candidates)
            .await;
    }
    if old.is_none() && d.supplement {
        return out.quarantine(tx, "orphan_supplement", None, vec![]).await;
    }
    let choices = if let Some(row) = old {
        if let Some(batch) = ctx.as_deref_mut() {
            batch.flush_audits(tx).await?;
        }
        let choices = matching::merge(tx, row, saved.public_id, &mut d).await?;
        if !choices.conflicts.is_empty() || (d.review.is_some() && d.kind != "patent") {
            let candidate = conflict(&saved, row, json!(choices.conflicts));
            return out
                .quarantine(
                    tx,
                    d.review.unwrap_or("field_conflict"),
                    old,
                    vec![candidate],
                )
                .await;
        }
        choices
    } else {
        Choices::new(&d)
    };

    // 仅专利与项目存在证据冲突回滚（link 返回 ReviewRequired）；论文与奖项直接复用外层事务，
    // 消除每批 200 次 SAVEPOINT 引发的 PostgreSQL 64-SubXid 溢出与 SubtransSLRULock 争用。
    let needs_savepoint = matches!(cleaned, Cleaned::Patent(_) | Cleaned::Project(_));
    let outcome = if needs_savepoint {
        let mut sp = tx.begin().await?;
        match persist_and_attach(
            &mut sp,
            task,
            &saved,
            cleaned,
            &raw,
            scope,
            old,
            &d,
            &choices,
            ctx.as_deref_mut(),
            &mut out,
        )
        .await?
        {
            AttachOutcome::Committed(written, published) => {
                sp.commit().await?;
                AttachOutcome::Committed(written, published)
            }
            AttachOutcome::ReviewRequired => {
                sp.rollback().await?;
                AttachOutcome::ReviewRequired
            }
        }
    } else {
        persist_and_attach(
            tx,
            task,
            &saved,
            cleaned,
            &raw,
            scope,
            old,
            &d,
            &choices,
            ctx.as_deref_mut(),
            &mut out,
        )
        .await?
    };

    let (row, published) = match outcome {
        AttachOutcome::Committed(row, published) => (row, published),
        AttachOutcome::ReviewRequired => {
            let conflicts = old
                .iter()
                .map(|r| {
                    conflict(
                        &saved,
                        r,
                        if d.kind == "project" {
                            json!(["funding_events"])
                        } else {
                            json!(["publication_numbers"])
                        },
                    )
                })
                .collect();
            return out
                .quarantine(tx, "evidence_conflict", old, conflicts)
                .await;
        }
    };
    if old.is_none()
        && let Some(batch) = ctx
    {
        if let Some(doi) = &d.doi {
            batch.existing_dois.insert(doi.clone());
        }
        if let Some(primary) = &d.primary {
            batch
                .existing_primaries
                .insert((d.kind.to_owned(), primary.clone()));
        }
    }
    out.disposition = if old.is_some() {
        Disposition::Updated
    } else {
        Disposition::New
    };
    out.before_statistical_year = old.map(|prev| prev.year.and_then(|y| i16::try_from(y).ok()));
    out.published = published;
    out.achievement = Some((AchievementId(row.public_id), row.version));
    out.achievement_meta = Some((
        scope.to_owned(),
        d.kind.to_owned(),
        d.year.and_then(|y| i16::try_from(y).ok()),
    ));
    Ok(out)
}

enum AttachOutcome {
    Committed(Written, bool),
    ReviewRequired,
}

#[allow(clippy::too_many_arguments)]
async fn persist_and_attach(
    tx: &mut PgTx<'_>,
    task: TaskId,
    saved: &Saved,
    cleaned: &Cleaned,
    raw: &crate::envelope::SourceRecord,
    scope: &str,
    old: Option<&Current>,
    d: &Draft,
    choices: &Choices,
    mut ctx: Option<&mut affiliations::BatchContext>,
    out: &mut Outcome,
) -> Result<AttachOutcome, IngestError> {
    let mut identities = None;
    let mut candidates = vec![];
    if old.is_none() && d.primary.is_none() && d.kind == "paper" && d.year.is_some() {
        let authors = if let Some(batch) = ctx.as_deref_mut() {
            let (authors, loaded) =
                contributor::mapped_in_batch(tx, saved, cleaned, raw, batch).await?;
            identities = Some(loaded);
            authors
        } else {
            contributor::mapped_authors(tx, saved.public_id, cleaned, raw).await?
        };
        for r in matching::weak(tx, scope, d, &authors).await? {
            candidates.push(candidate(
                saved,
                r.public_id,
                r.version,
                &r.title,
                &["title", "statistical_year", "author"],
                json!([]),
            ));
        }
    }

    let published = old.is_some() || (d.review.is_none() && candidates.is_empty());
    let row = persist(tx, old, scope, d, published).await?;
    if link(tx, saved.public_id, &row, cleaned).await? == Change::ReviewRequired {
        return Ok(AttachOutcome::ReviewRequired);
    }
    if !candidates.is_empty() {
        out.review(
            "possible_duplicate",
            "weak_match",
            Some(row.public_id),
            candidates,
        );
    }
    if !choices.frozen_conflicts.is_empty() {
        let candidate = candidate(
            saved,
            row.public_id,
            row.version,
            &d.title,
            &["type"],
            json!(choices.frozen_conflicts),
        );
        out.review(
            "identifier_conflict",
            "manual_field",
            Some(row.public_id),
            vec![candidate],
        );
    }
    if let Some(reason) = d.review
        && !d.supplement
    {
        out.reason = Some(reason);
        out.review("field_missing", reason, Some(row.public_id), vec![]);
    }
    if !d.supplement {
        let (relations, authors) = if let Some(batch) = ctx.as_deref_mut() {
            let relations = {
                let link = VerifiedLink {
                    batch,
                    work: row.id,
                    target: row.public_id,
                    content_version: saved.content_version,
                };
                affiliations::save_with_ctx(
                    tx,
                    saved.public_id,
                    cleaned,
                    raw,
                    Some(link),
                    old.is_none(),
                )
                .await?
            };
            let authors = contributor::save_with_ctx(
                tx,
                saved.public_id,
                cleaned,
                raw,
                Some((row.id, saved.content_version, published)),
                Some(batch),
                old.is_none(),
                identities,
            )
            .await?;
            if authors.contributions > 0 || !authors.published.is_empty() {
                out.wake_work = Some(row.id);
            }
            (relations, authors)
        } else {
            let relations = affiliations::save(tx, saved.public_id, cleaned, raw).await?;
            let authors = contributor::save(tx, saved.public_id, cleaned, raw).await?;
            (relations, authors)
        };
        out.organizations = relations.organizations;
        out.classifications = relations.classifications;
        out.contributions = authors.contributions;
        out.scholars = authors.scholars;
        out.published_scholars = authors.published;
        out.reviews.extend(relations.reviews);
        out.reviews.extend(authors.reviews);
    }
    if let Some(batch) = ctx {
        batch.pending_audits.push(affiliations::PendingAudit {
            target_public_id: row.public_id,
            before_version: (row.version > 1).then_some(row.version - 1),
            after_version: row.version,
            request_id: task.into_inner().to_string(),
            details: json!({"actor":"source_worker","source_record_id":saved.public_id,
                "source_version":saved.content_version,"fields":choices.selected,"rule_version":"sp02-v1",
                "duplicate_risk":d.primary.is_none()}),
        });
    } else {
        audit(tx, task, saved, &row, choices, d.primary.is_none()).await?;
    }
    Ok(AttachOutcome::Committed(row, published))
}

#[cfg(test)]
#[path = "ingest_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "ingest_evidence_tests.rs"]
mod evidence_tests;
