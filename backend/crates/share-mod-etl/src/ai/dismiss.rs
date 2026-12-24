use crate::{
    scholar_input::invalid_input,
    scholar_tx::{Result, db},
};
use serde::Deserialize;
use serde_json::{Value, json};
use share_domain::AuditResult;
use share_storage::{AuditLogInput, PgTx, record_audit_in_tx};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DismissCandidateRequest {
    pub(super) pair_kind: String,
    pub(super) primary_scholar_id: Uuid,
    pub(super) secondary_scholar_id: Option<Uuid>,
    pub(super) organization_id: Option<Uuid>,
    pub(super) raw_name: Option<String>,
    pub(super) reason: Option<String>,
}

pub(super) struct Decision<'a> {
    pub actor: i64,
    pub request_id: &'a str,
    pub reason: &'a str,
}

impl Decision<'_> {
    pub async fn audit(
        &self,
        tx: &mut PgTx<'_>,
        op: &str,
        id: Uuid,
        versions: Option<(i64, i64)>,
        details: Value,
    ) -> Result<()> {
        record_audit_in_tx(
            tx,
            AuditLogInput {
                actor_kind: "account",
                actor_account_db_id: Some(self.actor),
                operator_id: None,
                operation_id: op,
                target_kind: "scholar",
                target_public_id: Some(id),
                result: AuditResult::Succeeded,
                before_version: versions.and_then(|(v, _)| (v > 0).then_some(v)),
                after_version: versions.map(|(_, v)| v),
                reason: Some(self.reason),
                request_id: self.request_id,
                details,
            },
        )
        .await?;
        Ok(())
    }
}

impl DismissCandidateRequest {
    fn validate(&self) -> Result<()> {
        let valid = match self.pair_kind.as_str() {
            "scholar_merge" => self
                .secondary_scholar_id
                .is_some_and(|id| id != self.primary_scholar_id),
            "contribution_link" => {
                self.organization_id.is_some()
                    && self
                        .raw_name
                        .as_deref()
                        .is_some_and(|s| (1..=256).contains(&s.trim().chars().count()))
            }
            _ => false,
        };
        if !valid
            || self
                .reason
                .as_deref()
                .is_some_and(|s| s.chars().count() > 1000)
        {
            return Err(invalid_input("候选类型、关联对象或理由无效"));
        }
        Ok(())
    }

    pub(crate) async fn record(
        &self,
        tx: &mut PgTx<'_>,
        actor: i64,
        request_id: &str,
    ) -> Result<bool> {
        self.validate()?;
        let merge = self.pair_kind == "scholar_merge";
        let secondary = self.secondary_scholar_id.filter(|_| merge);
        let org = self.organization_id.filter(|_| !merge);
        let raw = self.raw_name.as_deref().filter(|_| !merge).map(str::trim);
        let reason = self.reason.as_deref().unwrap_or_default();
        let (primary,other,organization):(i64,Option<i64>,Option<i64>)=sqlx::query_as(
            "SELECT s.id,t.id,o.id FROM scholars s
             LEFT JOIN scholars t ON t.public_id=$2 LEFT JOIN organizations o ON o.public_id=$3
             WHERE s.public_id=$1 AND ($2 IS NULL OR t.id IS NOT NULL) AND ($3 IS NULL OR o.id IS NOT NULL)")
            .bind(self.primary_scholar_id).bind(secondary).bind(org).fetch_one(&mut **tx).await.map_err(db)?;
        let inserted=sqlx::query("INSERT INTO disambiguation_exclusions
            (pair_kind,primary_scholar_id,secondary_scholar_id,organization_id,raw_name,reason,decided_by)
            VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING")
            .bind(&self.pair_kind).bind(primary).bind(other).bind(organization).bind(raw).bind(reason).bind(actor)
            .execute(&mut **tx).await.map_err(db)?.rows_affected()>0;
        Decision{actor,request_id,reason}.audit(tx,"ai_dismiss_candidate",self.primary_scholar_id,None,
            json!({"pair_kind":self.pair_kind,"secondary_scholar_id":secondary,"organization_id":org,"raw_name":raw,"inserted":inserted})).await?;
        Ok(inserted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_distinct_pair_or_named_cluster() {
        let mut row = json!({"primary_scholar_id":Uuid::nil(),"pair_kind":"scholar_merge"});
        let valid = |value: &Value| {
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
