//! DI14. The caller owns the governance decision, version/status changes,
//! person links and events. All of our changes share its transaction.
use async_trait::async_trait;
use serde_json::json;
use share_core::{
    AppError,
    tx_handoffs::{AchievementLineageTxWriter, AchievementSplitPartition},
};
use share_domain::{AchievementId, AuditResult};
use share_storage::{AuditLogInput, PgTx, record_audit_in_tx};
use sqlx::{Acquire, FromRow};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[path = "lineage_relations.rs"]
mod relations;

pub(crate) struct Writer;

pub(crate) fn conflict() -> AppError {
    AppError::Conflict {
        code: "VERSION_OR_STATE_CONFLICT",
        message: "成果、来源或关系与本次合并拆分不一致".into(),
    }
}

pub(crate) fn db_error(_: sqlx::Error) -> AppError {
    AppError::Internal("无法保存成果来源关系".into())
}

fn invalid() -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: "成果和来源分组须非空、互斥且符合数量限制".into(),
    }
}

#[async_trait]
impl AchievementLineageTxWriter for Writer {
    async fn merge_sources_and_relations(
        &self,
        tx: &mut PgTx<'_>,
        survivor_id: AchievementId,
        absorbed_ids: &[AchievementId],
    ) -> Result<(), AppError> {
        if !(1..=100).contains(&absorbed_ids.len()) {
            return Err(invalid());
        }
        let ids = absorbed_ids.iter().map(|id| id.into_inner()).collect();
        Plan::new(survivor_id, ids, None)?.apply(tx).await
    }

    async fn split_sources_and_relations(
        &self,
        tx: &mut PgTx<'_>,
        original_id: AchievementId,
        partitions: &[AchievementSplitPartition],
    ) -> Result<(), AppError> {
        if partitions.len() < 2 {
            return Err(invalid());
        }
        let mut assignments = HashMap::new();
        let mut ids = Vec::with_capacity(partitions.len());
        for group in partitions {
            let target = group.replacement_id.into_inner();
            ids.push(target);
            if !(1..=10_000).contains(&group.source_record_ids.len()) {
                return Err(invalid());
            }
            for source in &group.source_record_ids {
                if assignments.insert(*source, target).is_some() {
                    return Err(invalid());
                }
            }
        }
        Plan::new(original_id, ids, Some(assignments))?
            .apply(tx)
            .await
    }
}

struct Plan {
    root: Uuid,
    others: Vec<Uuid>,
    // Only splits carry an exhaustive source -> replacement assignment.
    partitions: Option<HashMap<Uuid, Uuid>>,
}

#[derive(FromRow)]
struct Work {
    id: i64,
    public_id: Uuid,
    kind: String,
    data_scope: String,
    publication_status: String,
    merged_into_id: Option<i64>,
    split_into_ids: Option<Vec<Uuid>>,
    primary_identifier: Option<String>,
    doi: Option<String>,
}

#[derive(FromRow)]
struct Source {
    id: i64,
    public_id: Uuid,
    content_version: i32,
    achievement_id: i64,
    data_scope: String,
}

impl Plan {
    fn new(
        root: AchievementId,
        others: Vec<Uuid>,
        partitions: Option<HashMap<Uuid, Uuid>>,
    ) -> Result<Self, AppError> {
        let root = root.into_inner();
        if others.contains(&root) || others.iter().collect::<HashSet<_>>().len() != others.len() {
            return Err(invalid());
        }
        Ok(Self {
            root,
            others,
            partitions,
        })
    }

    async fn apply(&self, tx: &mut PgTx<'_>) -> Result<(), AppError> {
        // Roll back even business conflicts discovered after an earlier
        // table was rebuilt. Never commit or replace the caller's transaction.
        let mut sp = tx.begin().await.map_err(db_error)?;
        match self.migrate(&mut sp).await {
            Ok(()) => sp.commit().await.map_err(db_error),
            Err(error) => {
                sp.rollback().await.map_err(db_error)?;
                Err(error)
            }
        }
    }

    fn validate(&self, works: &[Work], root: &Work) -> Result<(), AppError> {
        let split = self.partitions.is_some();
        let mut identifiers = HashSet::new();
        for w in works {
            if w.kind != root.kind || w.data_scope != root.data_scope {
                return Err(conflict());
            }
            // 06 may have already linked the old IDs inside this same transaction.
            let valid = match w.publication_status.as_str() {
                "published" | "pending_review" | "hidden" => true,
                "merged" => !split && w.merged_into_id == Some(root.id) && w.id != root.id,
                "split" => {
                    split
                        && w.id == root.id
                        && w.split_into_ids.as_ref().is_some_and(|ids| {
                            ids.len() == self.others.len()
                                && ids.iter().collect::<HashSet<_>>()
                                    == self.others.iter().collect()
                        })
                }
                _ => false,
            };
            if !valid {
                return Err(conflict());
            }
            if !split {
                identifiers.extend(w.primary_identifier.iter().chain(&w.doi));
            }
        }
        if identifiers.len() > 1 {
            return Err(conflict());
        }
        Ok(())
    }

    async fn migrate(&self, tx: &mut PgTx<'_>) -> Result<(), AppError> {
        let mut objects = self.others.clone();
        objects.push(self.root);
        let works: Vec<Work> = sqlx::query_as(
            "SELECT id,public_id,type AS kind,data_scope,publication_status,merged_into_id,
                    split_into_ids,primary_identifier,doi
             FROM achievements WHERE public_id=ANY($1) ORDER BY id FOR UPDATE",
        )
        .bind(&objects)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        if works.len() != objects.len() {
            return Err(conflict());
        }
        let root = works
            .iter()
            .find(|w| w.public_id == self.root)
            .ok_or_else(conflict)?;
        self.validate(&works, root)?;
        let participants: Vec<_> = works.iter().map(|w| w.id).collect();
        let ids: HashMap<_, _> = works.iter().map(|w| (w.public_id, w.id)).collect();
        let public: HashMap<_, _> = works.iter().map(|w| (w.id, w.public_id)).collect();
        let sources: Vec<Source> = sqlx::query_as(
            "SELECT id,public_id,content_version,achievement_id,data_scope
             FROM source_records WHERE achievement_id=ANY($1) ORDER BY id FOR UPDATE",
        )
        .bind(&participants)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        if self
            .partitions
            .as_ref()
            .is_some_and(|p| p.len() != sources.len())
        {
            return Err(conflict());
        }
        let mut moves = HashMap::new();
        let mut proof = HashMap::new();
        let mut moved = Vec::new();
        let mut destinations = Vec::new();
        let mut history = Vec::new();
        for source in &sources {
            if source.data_scope != root.data_scope {
                return Err(conflict());
            }
            let to = match &self.partitions {
                None => root.id,
                Some(parts) if source.achievement_id == root.id => *parts
                    .get(&source.public_id)
                    .and_then(|id| ids.get(id))
                    .ok_or_else(conflict)?,
                Some(_) => return Err(conflict()),
            };
            moves.insert(source.id, (source.achievement_id, to));
            proof.insert(source.public_id, (source.content_version, to));
            if source.achievement_id != to {
                moved.push(source.id);
                destinations.push(to);
                history.push(json!({"source_record_id":source.public_id,"source_version":source.content_version,
                    "from":public[&source.achievement_id],"to":public[&to]}));
            }
        }
        let detail_history =
            crate::lineage_details::migrate(tx, &root.kind, &participants, &moves).await?;
        let split = self.partitions.is_some();
        relations::rebuild(tx, root, &participants, split, &proof).await?;
        let updated = sqlx::query(
            "UPDATE source_records s SET achievement_id=m.target
             FROM unnest($1::bigint[],$2::bigint[]) AS m(source,target) WHERE s.id=m.source",
        )
        .bind(&moved)
        .bind(&destinations)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if updated.rows_affected() != moved.len() as u64 {
            return Err(conflict());
        }
        let details = json!({
            "actor": "source_worker",
            "related_achievement_ids": self.others,
            "moves": history,
            "detail_history": detail_history,
        });
        record_audit_in_tx(
            tx,
            AuditLogInput {
                actor_kind: "system",
                actor_account_db_id: None,
                operator_id: None,
                operation_id: if split {
                    "split_achievement"
                } else {
                    "merge_achievements"
                },
                target_kind: "achievement",
                target_public_id: Some(self.root),
                result: AuditResult::Succeeded,
                before_version: None,
                after_version: None,
                reason: None,
                request_id: &Uuid::new_v4().to_string(),
                details,
            },
        )
        .await
        .map_err(|_| AppError::Internal("无法记录来源迁移审计".into()))?;
        Ok(())
    }
}
