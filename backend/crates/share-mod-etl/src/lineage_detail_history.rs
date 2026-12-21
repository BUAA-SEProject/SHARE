//! A governance audit carries the latest duplicate set for each destination.
//! A later split must match both source versions and the retained observation
//! before copying evidence; no dates, identifiers or amounts are logged.
use super::Detail;
use crate::lineage::{conflict, db_error};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use share_core::AppError;
use share_storage::PgTx;
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Observation {
    detail_id: Uuid,
    source_record_id: Uuid,
    source_version: i32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Duplicate {
    kept: Observation,
    removed: Observation,
    facts_sha256: String,
}

pub(super) struct History {
    works: HashMap<i64, Uuid>,
    sources: HashMap<i64, (Uuid, i32)>,
    next: BTreeMap<Uuid, Vec<Duplicate>>,
}

fn digest(kind: &str, row: &Detail) -> Result<String, AppError> {
    let bytes =
        serde_json::to_vec(&(kind, &row.scope, &row.number, &row.facts)).map_err(|_| conflict())?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

impl History {
    fn observation(&self, row: &Detail) -> Result<Observation, AppError> {
        let &(source_record_id, source_version) = self
            .sources
            .get(&row.source_record_id)
            .ok_or_else(conflict)?;
        Ok(Observation {
            detail_id: row.public_id,
            source_record_id,
            source_version,
        })
    }

    pub(super) async fn load(
        tx: &mut PgTx<'_>,
        kind: &str,
        participants: &[i64],
        sources: &[i64],
        rows: &mut Vec<Detail>,
    ) -> Result<Self, AppError> {
        // Always select the latest operation first. An empty set supersedes
        // older duplicates when a split has already restored both originals.
        let records: Vec<(i64,Uuid,Option<Value>)> = sqlx::query_as(
            "SELECT a.id,a.public_id,last.details->'detail_history'->(a.public_id::text)
             FROM achievements a LEFT JOIN LATERAL (
                 SELECT details FROM audit_logs
                 WHERE actor_kind='system' AND result='succeeded' AND target_kind='achievement'
                   AND operation_id IN ('merge_achievements','split_achievement')
                   AND details->>'actor'='source_worker'
                   AND (target_public_id=a.public_id OR details->'related_achievement_ids' ? a.public_id::text)
                 ORDER BY id DESC LIMIT 1
             ) last ON true WHERE a.id=ANY($1) ORDER BY a.id")
            .bind(participants).fetch_all(&mut **tx).await.map_err(db_error)?;
        let versions: Vec<(i64, Uuid, i32)> = sqlx::query_as(
            "SELECT id,public_id,content_version FROM source_records WHERE id=ANY($1)",
        )
        .bind(sources)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        let history = Self {
            works: records
                .iter()
                .map(|(id, public, _)| (*id, *public))
                .collect(),
            sources: versions
                .iter()
                .map(|&(id, public, version)| (id, (public, version)))
                .collect(),
            next: BTreeMap::new(),
        };
        let source_ids: HashMap<_, _> = versions
            .into_iter()
            .map(|(id, public, _)| (public, id))
            .collect();
        let retained: HashMap<_, _> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.public_id, i))
            .collect();
        let mut claimed: HashSet<_> = retained.keys().copied().collect();
        for (owner, _, snapshot) in records {
            let Some(snapshot) = snapshot else { continue };
            let duplicates: Vec<Duplicate> =
                serde_json::from_value(snapshot).map_err(|_| conflict())?;
            for old in duplicates {
                let index = retained.get(&old.kept.detail_id).ok_or_else(conflict)?;
                let template = &rows[*index];
                if template.achievement_id != owner
                    || history.observation(template)? != old.kept
                    || digest(kind, template)? != old.facts_sha256
                    || !claimed.insert(old.removed.detail_id)
                {
                    return Err(conflict());
                }
                // Keep the physical ID only as the SQL template. A recovered
                // observation receives its own original public ID and source.
                let row = Detail {
                    public_id: old.removed.detail_id,
                    source_record_id: *source_ids
                        .get(&old.removed.source_record_id)
                        .ok_or_else(conflict)?,
                    ..template.clone()
                };
                if history.observation(&row)? != old.removed {
                    return Err(conflict());
                }
                rows.push(row);
            }
        }
        Ok(history)
    }

    pub(super) fn remember(
        &mut self,
        kind: &str,
        target: i64,
        kept: &Detail,
        removed: &Detail,
    ) -> Result<(), AppError> {
        let duplicate = Duplicate {
            kept: self.observation(kept)?,
            removed: self.observation(removed)?,
            facts_sha256: digest(kind, kept)?,
        };
        let work = *self.works.get(&target).ok_or_else(conflict)?;
        self.next.entry(work).or_default().push(duplicate);
        Ok(())
    }

    pub(super) fn snapshot(self) -> Result<Value, AppError> {
        serde_json::to_value(self.next).map_err(|_| conflict())
    }
}
