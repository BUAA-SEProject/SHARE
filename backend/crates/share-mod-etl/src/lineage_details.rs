//! Move evidence within the governance transaction, preserving the row and
//! public ID already on the survivor when identical observations coalesce.
use crate::lineage::{conflict, db_error};
use serde_json::Value;
use share_core::AppError;
use share_storage::PgTx;
use std::collections::HashMap;
use uuid::Uuid;
#[path = "lineage_detail_history.rs"]
mod history;

#[derive(Clone, sqlx::FromRow)]
struct Detail {
    id: i64,
    public_id: Uuid,
    achievement_id: i64,
    source_record_id: i64,
    // Office + full publication number, or fiscal year + external grant ID.
    scope: String,
    number: Option<String>,
    // Compare every remaining business field, including NULLs. PostgreSQL's
    // numeric text retains the exact cents even at the numeric(18,2) limit.
    facts: Vec<Option<String>>,
}

pub(crate) async fn migrate(
    tx: &mut PgTx<'_>,
    kind: &str,
    participants: &[i64],
    moves: &HashMap<i64, (i64, i64)>,
) -> Result<Value, AppError> {
    // Both foreign keys matter: a row on an unrelated achievement could
    // reference a participating source, or the reverse. Lock in ID order.
    let sources: Vec<_> = moves.keys().copied().collect();
    let patents: Vec<Detail> = sqlx::query_as(
        "SELECT id,public_id,achievement_id,source_record_id,office AS scope,publication_number AS number,
                ARRAY[kind_code::text,(published_on - DATE '2000-01-01')::text,date_precision::text,is_grant::text] AS facts
         FROM patent_publication_versions
         WHERE achievement_id=ANY($1) OR source_record_id=ANY($2) ORDER BY id FOR UPDATE")
        .bind(participants).bind(&sources).fetch_all(&mut **tx).await.map_err(db_error)?;
    let fundings: Vec<Detail> = sqlx::query_as(
        "SELECT id,public_id,achievement_id,source_record_id,fiscal_year::text AS scope,external_grant_id AS number,
                ARRAY[amount::text,currency::text] AS facts
         FROM project_annual_fundings
         WHERE achievement_id=ANY($1) OR source_record_id=ANY($2) ORDER BY id FOR UPDATE")
        .bind(participants).bind(&sources).fetch_all(&mut **tx).await.map_err(db_error)?;

    if !matches!(kind, "patent" | "project") && patents.is_empty() && fundings.is_empty() {
        return Ok(serde_json::json!({}));
    }
    let (mut rows, limit, restore, delete, update) = match kind {
        "patent" if fundings.is_empty() => (
            patents,30,
            "INSERT INTO patent_publication_versions(public_id,achievement_id,source_record_id,
                office,publication_number,kind_code,published_on,date_precision,is_grant)
             SELECT m.original,m.target,m.source,d.office,d.publication_number,d.kind_code,d.published_on,d.date_precision,d.is_grant
             FROM unnest($1::bigint[],$2::uuid[],$3::bigint[],$4::bigint[]) AS m(template,original,target,source)
             JOIN patent_publication_versions d ON d.id=m.template
             ON CONFLICT DO NOTHING",
            "DELETE FROM patent_publication_versions WHERE id=ANY($1)",
            "UPDATE patent_publication_versions d SET achievement_id=m.target
             FROM unnest($1::bigint[],$2::bigint[]) AS m(id,target) WHERE d.id=m.id",
        ),
        "project" if patents.is_empty() => (
            fundings,100,
            "INSERT INTO project_annual_fundings(public_id,achievement_id,source_record_id,
                fiscal_year,external_grant_id,amount,currency)
             SELECT m.original,m.target,m.source,d.fiscal_year,d.external_grant_id,d.amount,d.currency
             FROM unnest($1::bigint[],$2::uuid[],$3::bigint[],$4::bigint[]) AS m(template,original,target,source)
             JOIN project_annual_fundings d ON d.id=m.template
             ON CONFLICT DO NOTHING",
            "DELETE FROM project_annual_fundings WHERE id=ANY($1)",
            "UPDATE project_annual_fundings d SET achievement_id=m.target
             FROM unnest($1::bigint[],$2::bigint[]) AS m(id,target) WHERE d.id=m.id",
        ),
        _ => return Err(conflict()),
    };

    // Stable sort keeps the earliest ID among equivalent incoming rows.
    rows.sort_by_key(|row| {
        moves
            .get(&row.source_record_id)
            .is_some_and(|(from, to)| from != to)
    });
    let physical = rows.len();
    let mut history = history::History::load(tx, kind, participants, &sources, &mut rows).await?;
    let mut templates = Vec::new();
    let mut originals = Vec::new();
    let mut destinations = Vec::new();
    let mut restored_sources = Vec::new();
    let mut seen: HashMap<_, &Detail> = HashMap::new();
    let mut counts = HashMap::new();
    let mut duplicates = Vec::new();
    let mut moved = Vec::new();
    let mut targets = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let &(from, to) = moves.get(&row.source_record_id).ok_or_else(conflict)?;
        if from != row.achievement_id {
            return Err(conflict());
        }
        // A missing grant number cannot identify a funding event, even
        // if two records in the same year happen to have the same amount.
        let number = row.number.as_deref().filter(|n| !n.trim().is_empty());
        if kind == "patent" && (number.is_none() || row.scope.trim().is_empty()) {
            return Err(conflict());
        }
        if let Some(number) = number
            && let Some(&prior) = seen.get(&(to, &row.scope, number))
        {
            if prior.facts != row.facts {
                return Err(conflict());
            }
            history.remember(kind, to, prior, row)?;
            if index < physical {
                duplicates.push(row.id);
            }
            continue;
        }
        if let Some(number) = number {
            seen.insert((to, &row.scope, number), row);
        }
        let count = counts.entry(to).or_insert(0);
        *count += 1;
        if *count > limit {
            return Err(conflict());
        }
        if index >= physical {
            templates.push(row.id);
            originals.push(row.public_id);
            destinations.push(to);
            restored_sources.push(row.source_record_id);
        } else if from != to {
            moved.push(row.id);
            targets.push(to);
        }
    }

    // All conflicts are checked before touching the unique publication key.
    // Recovered observations only need physical rows when a split
    // routes them to distinct, empty destinations. Copy from the verified
    // template before removing or redirecting any original row.
    if !templates.is_empty() {
        let result = sqlx::query(restore)
            .bind(&templates)
            .bind(&originals)
            .bind(&destinations)
            .bind(&restored_sources)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        if result.rows_affected() != templates.len() as u64 {
            return Err(conflict());
        }
    }
    if !duplicates.is_empty() {
        let result = sqlx::query(delete)
            .bind(&duplicates)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        if result.rows_affected() != duplicates.len() as u64 {
            return Err(conflict());
        }
    }
    if !moved.is_empty() {
        let result = sqlx::query(update)
            .bind(&moved)
            .bind(&targets)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        if result.rows_affected() != moved.len() as u64 {
            return Err(conflict());
        }
    }
    history.snapshot()
}
