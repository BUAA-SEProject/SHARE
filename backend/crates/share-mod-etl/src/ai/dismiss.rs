use crate::scholar_tx::{Result, db, invalid};
use serde::Deserialize;
use serde_json::json;
use share_domain::AuditResult;
use share_storage::{AuditLogInput, PgTx, record_audit_in_tx};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DismissCandidateRequest {
    #[serde(alias = "kind")]
    pair_kind: String,
    primary_scholar_id: Option<Uuid>,
    #[serde(default, alias = "candidate_ids")]
    candidate_scholar_ids: Vec<Uuid>,
    secondary_scholar_id: Option<Uuid>,
    organization_id: Option<Uuid>,
    raw_name: Option<String>,
    reason: Option<String>,
}

impl DismissCandidateRequest {
    fn validate(&self) -> Result<Vec<Uuid>> {
        let ids = super::selection(self.primary_scholar_id, &self.candidate_scholar_ids)?;
        let valid = match self.pair_kind.as_str() {
            "scholar_merge" => {
                ids.len() == 1 && self.secondary_scholar_id.is_some_and(|id| id != ids[0])
            }
            "contribution_link" => {
                self.organization_id.is_some()
                    && self
                        .raw_name
                        .as_ref()
                        .is_some_and(|v| (1..=256).contains(&v.trim().chars().count()))
            }
            _ => false,
        };
        if !valid
            || self
                .reason
                .as_ref()
                .is_some_and(|r| r.chars().count() > 1000)
        {
            return Err(invalid("候选类型、关联对象或理由无效"));
        }
        Ok(ids)
    }

    pub(crate) async fn record(
        &self,
        tx: &mut PgTx<'_>,
        actor: i64,
        request_id: &str,
    ) -> Result<bool> {
        let ids = self.validate()?;
        let merge = self.pair_kind == "scholar_merge";
        let other = self.secondary_scholar_id.filter(|_| merge);
        let org = self.organization_id.filter(|_| !merge);
        let raw = self.raw_name.as_deref().filter(|_| !merge).map(str::trim);
        let reason = self.reason.as_deref().unwrap_or_default();
        let mut changed = false;
        for id in ids {
            let inserted = exclude(tx, id, other, org, raw, reason, Some(actor)).await?;
            changed |= inserted;
            record_audit_in_tx(tx,AuditLogInput{
                actor_kind:"account",actor_account_db_id:Some(actor),operator_id:None,
                operation_id:"ai_dismiss_candidate",target_kind:"scholar",target_public_id:Some(id),
                result:AuditResult::Succeeded,before_version:None,after_version:None,reason:Some(reason),request_id,
                details:json!({"pair_kind":self.pair_kind,"secondary_scholar_id":other,"organization_id":org,"raw_name":raw,"inserted":inserted}),
            }).await?;
        }
        Ok(changed)
    }
}

pub(super) async fn exclude(
    tx: &mut PgTx<'_>,
    id: Uuid,
    other: Option<Uuid>,
    org: Option<Uuid>,
    raw: Option<&str>,
    reason: &str,
    actor: Option<i64>,
) -> Result<bool> {
    let (kind, index) = if other.is_some() {
        (
            "scholar_merge",
            "(least(primary_scholar_id,secondary_scholar_id), greatest(primary_scholar_id,secondary_scholar_id)) WHERE pair_kind='scholar_merge' AND secondary_scholar_id IS NOT NULL",
        )
    } else {
        (
            "contribution_link",
            "(primary_scholar_id,organization_id,lower(btrim(raw_name))) WHERE pair_kind='contribution_link' AND organization_id IS NOT NULL AND raw_name IS NOT NULL",
        )
    };
    let (primary,secondary,organization):(i64,Option<i64>,Option<i64>)=sqlx::query_as(
        "SELECT s.id,t.id,o.id FROM scholars s
         LEFT JOIN scholars t ON t.public_id=$2 LEFT JOIN organizations o ON o.public_id=$3
         WHERE s.public_id=$1 AND ($2 IS NULL OR t.id IS NOT NULL) AND ($3 IS NULL OR o.id IS NOT NULL) FOR UPDATE OF s")
        .bind(id).bind(other).bind(org).fetch_one(&mut **tx).await.map_err(db)?;
    let sql=format!("INSERT INTO disambiguation_exclusions AS e
        (pair_kind,primary_scholar_id,secondary_scholar_id,organization_id,raw_name,reason,decided_by,source_kind)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT {index} DO UPDATE SET
        source_kind='human',reason=excluded.reason,decided_by=excluded.decided_by,created_at=now()
        WHERE e.source_kind='system_ai' AND excluded.source_kind='human'");
    Ok(sqlx::query(&sql)
        .bind(kind)
        .bind(primary)
        .bind(secondary)
        .bind(organization)
        .bind(raw)
        .bind(reason)
        .bind(actor)
        .bind(if actor.is_some() {
            "human"
        } else {
            "system_ai"
        })
        .execute(&mut **tx)
        .await
        .map_err(db)?
        .rows_affected()
        > 0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_distinct_pair_or_named_cluster() {
        let mut row = json!({"primary_scholar_id":Uuid::nil(),"pair_kind":"scholar_merge"});
        let valid = |value: &serde_json::Value| {
            serde_json::from_value::<DismissCandidateRequest>(value.clone())
                .is_ok_and(|r| r.validate().is_ok())
        };
        assert!(!valid(&row));
        row["secondary_scholar_id"] = json!(Uuid::nil());
        assert!(!valid(&row));
        row["secondary_scholar_id"] = json!(Uuid::new_v4());
        assert!(valid(&row));
        row["pair_kind"] = json!("contribution_link");
        row["organization_id"] = json!(Uuid::new_v4());
        row["raw_name"] = json!("  ");
        assert!(!valid(&row));
        row["raw_name"] = json!("郭雷");
        assert!(valid(&row));
        row["extra"] = json!(1);
        assert!(!valid(&row));
    }
}
