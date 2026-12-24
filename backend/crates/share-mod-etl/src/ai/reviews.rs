//! 复核单只按当前证据处理。用户申请和治理提案始终留给人工。
#[cfg(test)]
use crate::scholar_tx::{Result, conflict, db};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
#[cfg(test)]
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
pub(super) struct Case {
    pub id: Uuid,
    pub version: i64,
    pub case_type: String,
    pub target_type: Option<String>,
    pub target_public_id: Option<Uuid>,
    pub quarantine_reason: Option<String>,
    pub submitted: bool,
    pub source_record_ids: Vec<Uuid>,
    pub candidates: Value,
    #[sqlx(default)]
    #[serde(default)]
    pub covered_by_group: bool,
}

#[cfg(test)]
impl Case {
    pub fn deterministic(&self) -> Option<&'static str> {
        if self.submitted || self.source_record_ids.is_empty() {
            return None;
        }
        match self.case_type.as_str() {
            "field_missing" if self.quarantine_reason.is_some() => Some("quarantine"),
            "possible_duplicate" | "identifier_conflict"
                if self.target_type.as_deref() == Some("achievement")
                    && self.quarantine_reason.as_deref() != Some("manual_field")
                    && self.candidates.as_array().is_some_and(|rows| {
                        !rows.is_empty()
                            && rows.iter().all(|v| {
                                v["target_type"] == "achievement"
                                    && v["conflicting_fields"]
                                        .as_array()
                                        .is_some_and(Vec::is_empty)
                            })
                    }) =>
            {
                Some("link")
            }
            _ => None,
        }
    }

    pub async fn lock(&self, conn: &mut PgConnection) -> Result<()> {
        let valid=sqlx::query("SELECT id FROM review_cases WHERE public_id=$1 AND status='open' AND version=$2
            AND submitter_account_id IS NULL AND case_type=$3 AND case_type<>'governance' AND severity IN ('S1','S2') FOR UPDATE")
            .bind(self.id).bind(self.version).bind(&self.case_type).fetch_optional(conn).await.map_err(db)?;
        if valid.is_none() {
            return Err(conflict());
        }
        Ok(())
    }

    // 只确认已完成的隔离或同一规范成果的来源映射，不依据弱相似度合并成果。
    pub async fn verify(&self, conn: &mut PgConnection) -> Result<&'static str> {
        let action = self.deterministic().ok_or_else(conflict)?;
        let ids:Vec<Uuid>=sqlx::query_scalar("SELECT r.public_id FROM source_records r LEFT JOIN achievements a ON a.id=r.achievement_id
            WHERE r.public_id=ANY($1) AND r.data_scope='real' AND (
            ($2='quarantine' AND r.quality_status='quarantined' AND r.achievement_id IS NULL AND r.quarantine_reason=$3)
            OR ($2='link' AND r.quality_status='normalized' AND a.public_id=$4 AND a.publication_status='published' AND a.data_scope='real')) FOR SHARE OF r")
            .bind(&self.source_record_ids).bind(action).bind(&self.quarantine_reason).bind(self.target_public_id).fetch_all(&mut *conn).await.map_err(db)?;
        if ids.len() != self.source_record_ids.len() {
            return Err(conflict());
        }
        if action == "link" {
            let rows = self.candidates.as_array().ok_or_else(conflict)?;
            let ids: Vec<Uuid> = rows
                .iter()
                .filter_map(|r| serde_json::from_value(r["target_id"].clone()).ok())
                .collect();
            let confirmed=sqlx::query("SELECT s.id FROM achievements s JOIN achievements a ON a.public_id=$1
                WHERE s.public_id=ANY($2) AND (s.id=a.id OR s.merged_into_id=a.id) AND a.publication_status='published'
                AND s.data_scope='real' FOR SHARE OF s,a").bind(self.target_public_id).bind(ids).fetch_all(conn).await.map_err(db)?;
            if confirmed.len() != rows.len() {
                return Err(conflict());
            }
        }
        Ok(action)
    }
}
