//! 复核单只按当前证据处理。用户申请和治理提案始终留给人工。
use super::candidates::{CREDIT, Card, Catalog, Credit, SCOPE};
use crate::scholar_tx::{Result, conflict, db};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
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

#[derive(FromRow)]
struct Row {
    organization_id: Uuid,
    organization_name: String,
    raw_name: String,
    #[sqlx(flatten)]
    case: Case,
}

pub(super) async fn discover(
    conn: &mut PgConnection,
    catalog: &Catalog,
    org: Option<Uuid>,
    limit: i32,
) -> Result<Vec<Card>> {
    let sql=format!("SELECT r.public_id id,r.version,r.case_type,r.target_type,r.target_public_id,r.quarantine_reason,
        r.submitter_account_id IS NOT NULL submitted,r.source_record_ids,r.candidates,
        bound.public_id organization_id,bound.canonical_name organization_name,
        coalesce(btrim(c.raw_name),a.title,s.name,r.quarantine_reason,r.case_type) raw_name
        FROM review_cases r
        LEFT JOIN contributions c ON r.target_type='contribution' AND c.public_id=r.target_public_id
        LEFT JOIN achievements a ON (r.target_type='achievement' AND a.public_id=r.target_public_id) OR a.id=c.achievement_id
        LEFT JOIN scholars s ON r.target_type='scholar' AND s.public_id=r.target_public_id
        JOIN LATERAL (
            SELECT o.public_id,o.canonical_name FROM organizations o
            WHERE o.status='active' AND ($1::uuid IS NULL OR o.public_id=$1) AND (
                {SCOPE} OR (c.id IS NULL AND (
                  EXISTS(SELECT FROM achievement_organizations ao WHERE ao.organization_id=o.id AND
                    (ao.achievement_id=a.id OR ao.achievement_id IN (SELECT achievement_id FROM source_records WHERE public_id=ANY(r.source_record_ids) AND data_scope='real')))
                  OR EXISTS(SELECT FROM contributions c WHERE (c.achievement_id=a.id OR c.scholar_id=s.id) AND {SCOPE})
                  OR (r.target_type='organization' AND r.target_public_id=o.public_id)
                )))
            ORDER BY o.id LIMIT 1
        ) bound ON true
        WHERE r.status='open' AND r.severity IN ('S1','S2') AND coalesce(a.data_scope,s.data_scope,'real')='real'
        ORDER BY r.severity,r.id LIMIT $2");
    let rows: Vec<Row> = sqlx::query_as(&sql)
        .bind(org)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await
        .map_err(db)?;
    let ids: Vec<_> = rows
        .iter()
        .filter_map(|r| r.case.target_public_id)
        .collect();
    let credits:Vec<Credit>=sqlx::query_as(&format!("SELECT {CREDIT} FROM contributions c JOIN achievements a ON a.id=c.achievement_id
        WHERE c.public_id=ANY($1) AND c.status='unresolved' AND c.scholar_id IS NULL AND a.data_scope='real' AND a.publication_status='published'"))
        .bind(ids).fetch_all(conn).await.map_err(db)?;
    let credits: std::collections::HashMap<_, _> = credits
        .into_iter()
        .map(|c| (c.contribution_id, c))
        .collect();
    let mut cards = vec![];
    for row in rows {
        let case = row.case;
        let mut card = Card {
            organization_id: row.organization_id,
            organization_name: row.organization_name,
            raw_name: row.raw_name,
            credits: vec![],
            candidates: vec![],
            pair: false,
            review: None,
        };
        if case.case_type == "identity_unknown"
            && case.target_type.as_deref() == Some("contribution")
            && let Some(credit) = case.target_public_id.and_then(|id| credits.get(&id))
        {
            card.credits.push(credit.clone());
            let ids: Vec<_> = case
                .candidates
                .as_array()
                .into_iter()
                .flatten()
                .filter(|x| x["target_type"] == "scholar")
                .filter_map(|x| serde_json::from_value(x["target_id"].clone()).ok())
                .collect();
            catalog.populate(&mut card, &ids);
        }
        card.review = Some(case);
        cards.push(card);
    }
    Ok(cards)
}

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
