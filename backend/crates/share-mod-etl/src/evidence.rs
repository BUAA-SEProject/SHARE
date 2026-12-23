//! Additional evidence inside the caller's batch transaction. No commits here.
use crate::{
    envelope::SourceRecord,
    patent::{Patent, PatentError, office_and_application},
    project::Project,
};
use chrono::NaiveDate;
use share_domain::DataScope;
use share_storage::PgTx;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Applied,
    Unchanged,
    ReviewRequired,
}

type Outcome = Result<Change, sqlx::Error>;

#[derive(sqlx::FromRow)]
struct StoredFunding {
    id: i64,
    fiscal_year: i16,
    external_grant_id: Option<String>,
    cents: Option<i64>,
    currency: Option<String>,
}

pub(crate) fn scope_name(scope: DataScope) -> &'static str {
    match scope {
        DataScope::Real => "real",
        DataScope::Simulated => "simulated",
        DataScope::Mixed => "mixed",
    }
}

// The caller first matches the achievement and links this source version.
// Lock its parent before checking events. Schema v2 does not have a unique
// index on annual funding, and two different sources may share a project.
async fn locked_parent(
    tx: &mut PgTx<'_>,
    source: Uuid,
    kind: &str,
    key: &str,
    scope: DataScope,
    source_key: &str,
) -> Result<Option<(i64, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.id,r.id FROM achievements a JOIN source_records r ON r.achievement_id=a.id
         WHERE r.public_id=$1 AND a.type=$2 AND a.primary_identifier=$3
           AND a.data_scope=$4 AND r.data_scope=a.data_scope AND r.source_record_key=$5
           AND a.publication_status IN ('published','pending_review')
           AND r.quality_status='normalized'
           AND NOT EXISTS (SELECT 1 FROM source_records n WHERE n.source_id=r.source_id
               AND n.source_record_key=r.source_record_key AND n.content_version>r.content_version)
         FOR UPDATE OF a,r",
    )
    .bind(source)
    .bind(kind)
    .bind(key)
    .bind(scope_name(scope))
    .bind(source_key)
    .fetch_optional(&mut **tx)
    .await
}

/// Returns ReviewRequired without applying any part of a conflicting set.
/// The batch owner makes the review decision and handles versioning/outbox.
pub async fn save_fundings(tx: &mut PgTx<'_>, source: Uuid, project: &Project) -> Outcome {
    let Some((aid, sid)) = locked_parent(
        tx,
        source,
        "project",
        &project.primary_identifier,
        project.data_scope,
        &project.source_record_key,
    )
    .await?
    else {
        return Ok(Change::ReviewRequired);
    };
    let existing: Vec<StoredFunding> = sqlx::query_as(
        "SELECT id,fiscal_year,external_grant_id,(amount*100)::bigint AS cents,currency
         FROM project_annual_fundings WHERE achievement_id=$1 LIMIT 101",
    )
    .bind(aid)
    .fetch_all(&mut **tx)
    .await?;
    let mut writes = Vec::new();
    let mut size = existing.len();
    for e in &project.fundings {
        let mut found = existing.iter().filter(|old| {
            old.fiscal_year == e.fiscal_year
                && old.external_grant_id.as_ref() == Some(&e.external_grant_id)
        });
        if let Some(stored) = found.next() {
            if found.next().is_some() {
                return Ok(Change::ReviewRequired);
            }
            if let Some(amount) = &e.amount {
                if let Some(old) = stored.cents {
                    if old != amount.cents || stored.currency.as_ref() != Some(&amount.currency) {
                        return Ok(Change::ReviewRequired);
                    }
                } else {
                    writes.push((Some(stored.id), e));
                }
            }
        } else {
            size += 1;
            writes.push((None, e));
        }
    }
    if size > 100 {
        return Ok(Change::ReviewRequired);
    }
    if writes.is_empty() {
        return Ok(Change::Unchanged);
    }
    for (id, e) in writes {
        let cents = e.amount.as_ref().map(|a| a.cents);
        let unit = e.amount.as_ref().map(|a| a.currency.as_str());
        if let Some(id) = id {
            sqlx::query("UPDATE project_annual_fundings SET amount=$1::bigint * 0.01,currency=$2,source_record_id=$3 WHERE id=$4")
                .bind(cents).bind(unit).bind(sid).bind(id).execute(&mut **tx).await?;
        } else {
            sqlx::query(
                "INSERT INTO project_annual_fundings
                   (achievement_id,fiscal_year,external_grant_id,amount,currency,source_record_id)
                 VALUES ($1,$2,$3,$4::bigint * 0.01,$5,$6)",
            )
            .bind(aid)
            .bind(e.fiscal_year)
            .bind(&e.external_grant_id)
            .bind(cents)
            .bind(unit)
            .bind(sid)
            .execute(&mut **tx)
            .await?;
        }
    }
    Ok(Change::Applied)
}

/// Store the full, kind-qualified number, so A and B remain separate
/// publications of the same application. Supplements cannot create versions.
pub async fn save_publication(tx: &mut PgTx<'_>, source: Uuid, patent: &Patent) -> Outcome {
    let Some((aid, sid)) = locked_parent(
        tx,
        source,
        "patent",
        &patent.primary_identifier,
        patent.data_scope,
        &patent.source_record_key,
    )
    .await?
    else {
        return Ok(Change::ReviewRequired);
    };
    let v = &patent.version;
    let prior: Option<(i64, Option<String>, Option<NaiveDate>, bool)> = sqlx::query_as(
        "SELECT id,kind_code,published_on,is_grant FROM patent_publication_versions
         WHERE achievement_id=$1 AND office=$2 AND publication_number=$3",
    )
    .bind(aid)
    .bind(&v.office)
    .bind(&v.publication_number)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((id, kind, day, grant)) = prior {
        if kind != v.kind_code || day.zip(v.published_on).is_some_and(|(a, b)| a != b) {
            return Ok(Change::ReviewRequired);
        }
        let adds_day = day.is_none() && v.published_on.is_some();
        let confirms_grant = !grant && patent.can_publish();
        if !adds_day && !confirms_grant {
            return Ok(Change::Unchanged);
        }
        // A less complete observation cannot replace the source proving a grant.
        if grant && !patent.can_publish() {
            return Ok(Change::ReviewRequired);
        }
        sqlx::query(
            "UPDATE patent_publication_versions
               SET published_on=COALESCE(published_on,$1),
                   date_precision=CASE WHEN $1::date IS NULL THEN date_precision ELSE 'day' END,
                   is_grant=is_grant OR $2,source_record_id=$3 WHERE id=$4",
        )
        .bind(v.published_on)
        .bind(confirms_grant)
        .bind(sid)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    } else {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM patent_publication_versions WHERE achievement_id=$1",
        )
        .bind(aid)
        .fetch_one(&mut **tx)
        .await?;
        if patent.supplement_only || count >= 30 {
            return Ok(Change::ReviewRequired);
        }
        sqlx::query("INSERT INTO patent_publication_versions
                (achievement_id,office,publication_number,kind_code,published_on,date_precision,is_grant,source_record_id)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(aid).bind(&v.office).bind(&v.publication_number).bind(&v.kind_code)
            .bind(v.published_on).bind(if v.published_on.is_some(){"day"}else{"unknown"})
            .bind(patent.can_publish()).bind(sid).execute(&mut **tx).await?;
    }
    Ok(Change::Applied)
}

/// Mark only the staged, unlinked source. Never detach a curated application
/// or reinterpret a previous source version as the current observation.
pub async fn mark_pending_patent(tx: &mut PgTx<'_>, source: Uuid, row: &SourceRecord) -> Outcome {
    if row.kind != share_domain::AchievementType::Patent
        || !matches!(office_and_application(row), Err(PatentError::PendingLink))
    {
        return Ok(Change::ReviewRequired);
    }
    let prior: Option<(i64, String, Option<String>)> = sqlx::query_as(
        "SELECT id,quality_status,quarantine_reason FROM source_records r
         WHERE r.public_id=$1 AND r.source_record_key=$2 AND r.data_scope=$3 AND r.achievement_id IS NULL
           AND NOT EXISTS (SELECT 1 FROM source_records n WHERE n.source_id=r.source_id
               AND n.source_record_key=r.source_record_key AND n.content_version>r.content_version)
         FOR UPDATE OF r")
        .bind(source).bind(&row.source_record_id).bind(scope_name(row.data_scope))
        .fetch_optional(&mut **tx).await?;
    match prior {
        Some((_, status, reason))
            if status == "pending_link"
                && reason.as_deref() == Some("missing_application_number") =>
        {
            Ok(Change::Unchanged)
        }
        Some((id, status, None)) if status == "quarantined" => {
            sqlx::query(
                "UPDATE source_records SET quality_status='pending_link',
                quarantine_reason='missing_application_number' WHERE id=$1",
            )
            .bind(id)
            .execute(&mut **tx)
            .await?;
            Ok(Change::Applied)
        }
        _ => Ok(Change::ReviewRequired),
    }
}

#[cfg(test)]
#[path = "evidence_tests.rs"]
mod tests;
