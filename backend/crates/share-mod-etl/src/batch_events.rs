//! ADR03. Publish each observation while its version is still current in
//! the batch transaction. Later rows may change the same object's metadata.
use crate::ingest::{Disposition, Outcome};
use serde_json::json;
use share_domain::{
    OutboxConsumer,
    outbox_events::{PRIORITY_NORMAL, event_type, object_kind},
};
use share_storage::{OutboxEventInput, PgTx, StorageError, publish_outbox_batch_in_tx};
use std::collections::HashMap;
use uuid::Uuid;

const CONSUMERS: &[OutboxConsumer] = &[
    OutboxConsumer::SearchProjector,
    OutboxConsumer::StatsProjector,
];

/// Check the newest version of each touched scholar against the locked row.
/// Multiple confirmed contributions in one observation can advance a scholar
/// more than once. All intermediate versions belong to this transaction.
#[cfg(test)]
async fn claimed_scholars(
    tx: &mut PgTx<'_>,
    out: &Outcome,
    scope: &str,
) -> Result<HashMap<Uuid, bool>, StorageError> {
    if out.published_scholars.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<_> = out
        .published_scholars
        .iter()
        .map(|(id, _)| id.into_inner())
        .collect();
    let rows: Vec<(Uuid, i64, bool)> = sqlx::query_as(
        "SELECT s.public_id,s.version,EXISTS(
             SELECT 1 FROM ownership_bindings b WHERE b.scholar_id=s.id AND b.status='active')
         FROM scholars s WHERE s.public_id=ANY($1) AND s.data_scope=$2
           AND s.publication_status='published' FOR SHARE OF s",
    )
    .bind(ids)
    .bind(scope)
    .fetch_all(&mut **tx)
    .await?;
    let mut expected = HashMap::new();
    let mut claimed = HashMap::new();
    for (id, version, active) in rows {
        expected.insert(id, version);
        claimed.insert(id, active);
    }
    for (id, version) in out.published_scholars.iter().rev() {
        let current = expected
            .get_mut(&id.into_inner())
            .ok_or(sqlx::Error::RowNotFound)?;
        if *version < 1 || *version != *current {
            return Err(sqlx::Error::RowNotFound.into());
        }
        *current -= 1;
    }
    Ok(claimed)
}

#[cfg(test)]
pub(super) async fn publish(tx: &mut PgTx<'_>, out: &Outcome) -> Result<i64, StorageError> {
    if !out.published || !matches!(out.disposition, Disposition::New | Disposition::Updated) {
        return Ok(0);
    }
    let (achievement, version) = out.achievement.ok_or(sqlx::Error::RowNotFound)?;
    let (scope, kind, year): (String, String, Option<i16>) = sqlx::query_as(
        "SELECT data_scope,type,statistical_year FROM achievements
         WHERE public_id=$1 AND version=$2 AND publication_status='published' FOR SHARE",
    )
    .bind(achievement.into_inner())
    .bind(version)
    .fetch_one(&mut **tx)
    .await?;
    let claimed = claimed_scholars(tx, out, &scope).await?;
    let payload = if let Some(before_year) = out.before_statistical_year {
        json!({
            "data_scope": scope,
            "achievement_type": kind,
            "statistical_year": year,
            "before_statistical_year": before_year,
        })
    } else {
        json!({"data_scope":scope,"achievement_type":kind,"statistical_year":year})
    };
    let mut events = vec![OutboxEventInput {
        object_kind: object_kind::ACHIEVEMENT,
        object_public_id: achievement.into_inner(),
        object_version: version,
        event_type: event_type::ACHIEVEMENT_UPSERTED,
        priority: PRIORITY_NORMAL,
        payload,
        consumers: CONSUMERS,
    }];
    for (id, version) in &out.published_scholars {
        let state = if claimed[&id.into_inner()] {
            "claimed"
        } else {
            "unclaimed"
        };
        events.push(OutboxEventInput {
            object_kind: object_kind::SCHOLAR,
            object_public_id: id.into_inner(),
            object_version: *version,
            event_type: event_type::SCHOLAR_UPSERTED,
            priority: PRIORITY_NORMAL,
            payload: json!({"data_scope":scope,"claim_state":state}),
            consumers: CONSUMERS,
        });
    }
    Ok(publish_outbox_batch_in_tx(tx, &events).await? as i64)
}

/// 整批一次性校验已公开学者认领态并批量投递全部 Outbox 事件，将每批 ~600 次查询合并为 2 次。
pub(super) async fn publish_batch(tx: &mut PgTx<'_>, outcomes: &[Outcome]) -> Result<i64, StorageError> {
    let mut by_scope: HashMap<String, Vec<Uuid>> = HashMap::new();
    let mut per_scholar_versions: HashMap<(String, Uuid), Vec<i64>> = HashMap::new();
    for out in outcomes {
        if !out.published || !matches!(out.disposition, Disposition::New | Disposition::Updated) {
            continue;
        }
        let Some((scope, _, _)) = out.achievement_meta.as_ref() else {
            return Err(sqlx::Error::RowNotFound.into());
        };
        if !out.published_scholars.is_empty() {
            let ids = by_scope.entry(scope.clone()).or_default();
            for &(id, version) in &out.published_scholars {
                ids.push(id.into_inner());
                per_scholar_versions
                    .entry((scope.clone(), id.into_inner()))
                    .or_default()
                    .push(version);
            }
        }
    }
    let mut claimed: HashMap<(String, Uuid), bool> = HashMap::new();
    for (scope, mut ids) in by_scope {
        ids.sort_unstable();
        ids.dedup();
        let rows: Vec<(Uuid, i64, bool)> = sqlx::query_as(
            "SELECT s.public_id,s.version,EXISTS(
                 SELECT 1 FROM ownership_bindings b WHERE b.scholar_id=s.id AND b.status='active')
             FROM scholars s WHERE s.public_id=ANY($1) AND s.data_scope=$2
               AND s.publication_status='published' FOR SHARE OF s",
        )
        .bind(&ids)
        .bind(&scope)
        .fetch_all(&mut **tx)
        .await?;
        let mut actual = HashMap::with_capacity(rows.len());
        for (id, version, active) in rows {
            actual.insert(id, version);
            claimed.insert((scope.clone(), id), active);
        }
        for id in ids {
            let Some(&current_v) = actual.get(&id) else {
                return Err(sqlx::Error::RowNotFound.into());
            };
            if let Some(versions) = per_scholar_versions.get(&(scope.clone(), id)) {
                let mut prev = 0i64;
                for &v in versions {
                    if v < 1 || v > current_v || v <= prev {
                        return Err(sqlx::Error::RowNotFound.into());
                    }
                    prev = v;
                }
            }
        }
    }
    let mut events = Vec::new();
    for out in outcomes {
        if !out.published || !matches!(out.disposition, Disposition::New | Disposition::Updated) {
            continue;
        }
        let (achievement, version) = out.achievement.ok_or(sqlx::Error::RowNotFound)?;
        let (scope, kind, year) = out
            .achievement_meta
            .as_ref()
            .ok_or(sqlx::Error::RowNotFound)?;
        let payload = if let Some(before_year) = out.before_statistical_year {
            json!({
                "data_scope": scope,
                "achievement_type": kind,
                "statistical_year": year,
                "before_statistical_year": before_year,
            })
        } else {
            json!({"data_scope":scope,"achievement_type":kind,"statistical_year":year})
        };
        events.push(OutboxEventInput {
            object_kind: object_kind::ACHIEVEMENT,
            object_public_id: achievement.into_inner(),
            object_version: version,
            event_type: event_type::ACHIEVEMENT_UPSERTED,
            priority: PRIORITY_NORMAL,
            payload,
            consumers: CONSUMERS,
        });
        for &(id, sv) in &out.published_scholars {
            let state = if claimed[&(scope.clone(), id.into_inner())] {
                "claimed"
            } else {
                "unclaimed"
            };
            events.push(OutboxEventInput {
                object_kind: object_kind::SCHOLAR,
                object_public_id: id.into_inner(),
                object_version: sv,
                event_type: event_type::SCHOLAR_UPSERTED,
                priority: PRIORITY_NORMAL,
                payload: json!({"data_scope":scope,"claim_state":state}),
                consumers: CONSUMERS,
            });
        }
    }
    if events.is_empty() {
        return Ok(0);
    }
    Ok(publish_outbox_batch_in_tx(tx, &events).await? as i64)
}

#[cfg(test)]
#[path = "batch_events_tests.rs"]
mod tests;
