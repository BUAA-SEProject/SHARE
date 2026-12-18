//! 阶段 B：PostgreSQL `AuthorityStore` 只读实现（DI10 / DI11 / DI21）。
//! 严禁写入业务权威表。

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::{
    AchievementId, AchievementStatus, DataScope, ScholarId, ScholarStatus,
};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::error::{not_found, search_backend_unavailable};
use crate::ports::{AuthorityAchievementRecord, AuthorityScholarRecord, AuthorityStore};

pub struct PgAuthorityStore {
    pool: PgPool,
}

impl PgAuthorityStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_db(err: sqlx::Error) -> AppError {
    search_backend_unavailable(format!("postgres authority read failed: {err}"))
}

fn parse_data_scope(raw: &str) -> DataScope {
    match raw {
        "simulated" => DataScope::Simulated,
        "mixed" => DataScope::Mixed,
        _ => DataScope::Real,
    }
}

fn achievement_status(
    raw: &str,
    replacement: Option<Uuid>,
    split_ids: Option<Vec<Uuid>>,
) -> AchievementStatus {
    match raw {
        "published" => AchievementStatus::Published,
        "hidden" => AchievementStatus::Hidden,
        "pending_review" => AchievementStatus::PendingReview,
        "rejected" => AchievementStatus::Rejected,
        "merged" => AchievementStatus::Merged {
            replacement_id: AchievementId(replacement.unwrap_or(Uuid::nil())),
        },
        "split" => AchievementStatus::Split {
            replacement_ids: split_ids
                .unwrap_or_default()
                .into_iter()
                .map(AchievementId)
                .collect(),
        },
        _ => AchievementStatus::Hidden,
    }
}

fn scholar_status(raw: &str, replacement: Option<Uuid>) -> ScholarStatus {
    match raw {
        "published" => ScholarStatus::Published,
        "candidate" => ScholarStatus::Candidate,
        "hidden" => ScholarStatus::Hidden,
        "rejected" => ScholarStatus::Rejected,
        "merged" => ScholarStatus::Merged {
            replacement_id: ScholarId(replacement.unwrap_or(Uuid::nil())),
        },
        _ => ScholarStatus::Hidden,
    }
}

#[async_trait]
impl AuthorityStore for PgAuthorityStore {
    async fn achievement_statuses(
        &self,
        ids: &[AchievementId],
    ) -> Result<Vec<(AchievementId, AchievementStatus)>, AppError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let uuids: Vec<Uuid> = ids.iter().map(|id| id.0).collect();
        let rows = sqlx::query(
            r#"
            SELECT a.public_id,
                   a.publication_status,
                   r.public_id AS replacement_public_id,
                   a.split_into_ids
            FROM achievements a
            LEFT JOIN achievements r ON r.id = a.merged_into_id
            WHERE a.public_id = ANY($1)
            "#,
        )
        .bind(&uuids)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;

        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let row = rows.iter().find(|r| {
                r.try_get::<Uuid, _>("public_id")
                    .ok()
                    .map(|u| u == id.0)
                    .unwrap_or(false)
            });
            let status = match row {
                Some(r) => {
                    let st: String = r.get("publication_status");
                    let rep: Option<Uuid> = r.try_get("replacement_public_id").ok().flatten();
                    let split: Option<Vec<Uuid>> = r.try_get("split_into_ids").ok().flatten();
                    achievement_status(&st, rep, split)
                }
                None => AchievementStatus::Hidden,
            };
            out.push((*id, status));
        }
        Ok(out)
    }

    async fn scholar_statuses(
        &self,
        ids: &[ScholarId],
    ) -> Result<Vec<(ScholarId, ScholarStatus)>, AppError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let uuids: Vec<Uuid> = ids.iter().map(|id| id.0).collect();
        let rows = sqlx::query(
            r#"
            SELECT s.public_id,
                   s.publication_status,
                   r.public_id AS replacement_public_id
            FROM scholars s
            LEFT JOIN scholars r ON r.id = s.merged_into_id
            WHERE s.public_id = ANY($1)
            "#,
        )
        .bind(&uuids)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;

        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let row = rows.iter().find(|r| {
                r.try_get::<Uuid, _>("public_id")
                    .ok()
                    .map(|u| u == id.0)
                    .unwrap_or(false)
            });
            let status = match row {
                Some(r) => {
                    let st: String = r.get("publication_status");
                    let rep: Option<Uuid> = r.try_get("replacement_public_id").ok().flatten();
                    scholar_status(&st, rep)
                }
                None => ScholarStatus::Hidden,
            };
            out.push((*id, status));
        }
        Ok(out)
    }

    async fn get_achievement(
        &self,
        id: AchievementId,
        data_scope: DataScope,
    ) -> Result<AuthorityAchievementRecord, AppError> {
        let scope = match data_scope {
            DataScope::Simulated => "simulated",
            DataScope::Mixed => "real", // Mixed 详情仍按 real 优先读；调用方主要用 real/simulated
            DataScope::Real => "real",
        };
        let row = sqlx::query(
            r#"
            SELECT a.id, a.public_id, a.type, a.title, a.statistical_year, a.date_precision,
                   a.data_scope, a.type_details, a.doi, a.keywords, a.publication_status,
                   a.split_into_ids, a.updated_at,
                   r.public_id AS replacement_public_id
            FROM achievements a
            LEFT JOIN achievements r ON r.id = a.merged_into_id
            WHERE a.public_id = $1 AND a.data_scope = $2
            "#,
        )
        .bind(id.0)
        .bind(scope)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_db)?
        .ok_or_else(|| not_found("achievement hidden or missing"))?;

        let db_id: i64 = row.get("id");
        let status_raw: String = row.get("publication_status");
        let rep: Option<Uuid> = row.try_get("replacement_public_id").ok().flatten();
        let split: Option<Vec<Uuid>> = row.try_get("split_into_ids").ok().flatten();
        let status = achievement_status(&status_raw, rep, split.clone());

        let authors = sqlx::query(
            r#"
            SELECT raw_name, scholar_id, role_code, status
            FROM contributions
            WHERE achievement_id = $1
            ORDER BY author_order NULLS LAST, id
            "#,
        )
        .bind(db_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;

        let mut authors_display = Vec::new();
        let mut confirmed_scholars = Vec::new();
        for a in &authors {
            let name: String = a.get("raw_name");
            authors_display.push(name.clone());
            let cstatus: String = a.get("status");
            if cstatus == "confirmed"
                && let Ok(Some(sid)) = a.try_get::<Option<i64>, _>("scholar_id")
                && let Ok(Some(sp)) = sqlx::query_scalar::<_, Uuid>(
                    "SELECT public_id FROM scholars WHERE id = $1",
                )
                .bind(sid)
                .fetch_optional(&self.pool)
                .await
            {
                let role: String = a.get("role_code");
                confirmed_scholars.push(json!({
                    "id": sp,
                    "name": name,
                    "role": role,
                }));
            }
        }

        let orgs = sqlx::query(
            r#"
            SELECT ao.role_code, ao.raw_organization_name, o.public_id AS org_public_id
            FROM achievement_organizations ao
            LEFT JOIN organizations o ON o.id = ao.organization_id
            WHERE ao.achievement_id = $1
            ORDER BY ao.id
            "#,
        )
        .bind(db_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        let organization_relations: Vec<Value> = orgs
            .iter()
            .map(|o| {
                let role: String = o.get("role_code");
                let name: String = o.get("raw_organization_name");
                let oid: Option<Uuid> = o.try_get("org_public_id").ok().flatten();
                json!({ "role": role, "id": oid, "name": name })
            })
            .collect();

        let keywords: Vec<String> = row.try_get("keywords").unwrap_or_default();
        let updated_at: DateTime<Utc> = row.get("updated_at");
        let year: Option<i16> = row.try_get("statistical_year").ok().flatten();
        let doi: Option<String> = row.try_get("doi").ok().flatten();
        let mut identifiers = serde_json::Map::new();
        if let Some(d) = doi {
            identifiers.insert("doi".into(), json!(d));
        }

        let body = json!({
            "id": row.get::<Uuid, _>("public_id"),
            "type": row.get::<String, _>("type"),
            "title": row.get::<String, _>("title"),
            "statistical_year": year.map(i32::from),
            "date_precision": row.get::<String, _>("date_precision"),
            "data_scope": row.get::<String, _>("data_scope"),
            "type_details": row.get::<Value, _>("type_details"),
            "identifiers": identifiers,
            "authors_display": authors_display,
            "confirmed_scholars": confirmed_scholars,
            "organization_relations": organization_relations,
            "classifications": [],
            "keywords": keywords,
            "source_refs": [],
            "updated_at": updated_at.to_rfc3339(),
        });

        let replacement_ids = match &status {
            AchievementStatus::Merged { replacement_id } => vec![replacement_id.0],
            AchievementStatus::Split { replacement_ids } => {
                replacement_ids.iter().map(|r| r.0).collect()
            }
            _ => Vec::new(),
        };

        let public_message = match &status {
            AchievementStatus::Merged { .. } => Some("This achievement was merged.".to_string()),
            AchievementStatus::Split { .. } => Some("This achievement was split.".to_string()),
            _ => None,
        };

        let _ = parse_data_scope(row.get::<String, _>("data_scope").as_str());

        Ok(AuthorityAchievementRecord {
            status,
            body,
            replacement_ids,
            public_message,
        })
    }

    async fn get_scholar(
        &self,
        id: ScholarId,
        data_scope: DataScope,
    ) -> Result<AuthorityScholarRecord, AppError> {
        let scope = match data_scope {
            DataScope::Simulated => "simulated",
            _ => "real",
        };
        let row = sqlx::query(
            r#"
            SELECT s.public_id, s.name, s.aliases, s.orcid, s.biography, s.data_scope,
                   s.publication_status, s.updated_at,
                   r.public_id AS replacement_public_id
            FROM scholars s
            LEFT JOIN scholars r ON r.id = s.merged_into_id
            WHERE s.public_id = $1 AND s.data_scope = $2
            "#,
        )
        .bind(id.0)
        .bind(scope)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_db)?
        .ok_or_else(|| not_found("scholar hidden or missing"))?;

        let status_raw: String = row.get("publication_status");
        let rep: Option<Uuid> = row.try_get("replacement_public_id").ok().flatten();
        let status = scholar_status(&status_raw, rep);
        let updated_at: DateTime<Utc> = row.get("updated_at");
        let aliases: Vec<String> = row.try_get("aliases").unwrap_or_default();
        let orcid: Option<String> = row.try_get("orcid").ok().flatten();

        let body = json!({
            "id": row.get::<Uuid, _>("public_id"),
            "name": row.get::<String, _>("name"),
            "aliases": aliases,
            "biography": row.get::<String, _>("biography"),
            "orcid": orcid,
            "homepage": null,
            "display_topics": [],
            "source_affiliation_and_years": [],
            "claim_state": "unclaimed",
            "portal_url": format!("/scholars/{}", row.get::<Uuid, _>("public_id")),
            "data_scope": row.get::<String, _>("data_scope"),
            "updated_at": updated_at.to_rfc3339(),
            "missing_fields": [],
        });

        let replacement_ids = match &status {
            ScholarStatus::Merged { replacement_id } => vec![replacement_id.0],
            _ => Vec::new(),
        };
        let public_message = match &status {
            ScholarStatus::Merged { .. } => Some("This scholar was merged.".to_string()),
            _ => None,
        };

        Ok(AuthorityScholarRecord {
            status,
            body,
            replacement_ids,
            public_message,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use share_domain::{AchievementId, ScholarId};
    use share_storage::{connect_pg_pool, ensure_initial_schema};

    #[test]
    fn status_parsers_cover_all_variants() {
        let rep = Uuid::from_bytes([7; 16]);
        let split = vec![Uuid::from_bytes([8; 16]), Uuid::from_bytes([9; 16])];
        assert!(matches!(
            achievement_status("published", None, None),
            AchievementStatus::Published
        ));
        assert!(matches!(
            achievement_status("hidden", None, None),
            AchievementStatus::Hidden
        ));
        assert!(matches!(
            achievement_status("pending_review", None, None),
            AchievementStatus::PendingReview
        ));
        assert!(matches!(
            achievement_status("rejected", None, None),
            AchievementStatus::Rejected
        ));
        assert!(matches!(
            achievement_status("merged", Some(rep), None),
            AchievementStatus::Merged { .. }
        ));
        assert!(matches!(
            achievement_status("split", None, Some(split.clone())),
            AchievementStatus::Split { .. }
        ));
        assert!(matches!(
            achievement_status("weird", None, None),
            AchievementStatus::Hidden
        ));
        // merged without replacement → nil uuid
        if let AchievementStatus::Merged { replacement_id } =
            achievement_status("merged", None, None)
        {
            assert_eq!(replacement_id.0, Uuid::nil());
        }

        assert!(matches!(
            scholar_status("published", None),
            ScholarStatus::Published
        ));
        assert!(matches!(
            scholar_status("candidate", None),
            ScholarStatus::Candidate
        ));
        assert!(matches!(
            scholar_status("hidden", None),
            ScholarStatus::Hidden
        ));
        assert!(matches!(
            scholar_status("rejected", None),
            ScholarStatus::Rejected
        ));
        assert!(matches!(
            scholar_status("merged", Some(rep)),
            ScholarStatus::Merged { .. }
        ));
        assert!(matches!(
            scholar_status("unknown", None),
            ScholarStatus::Hidden
        ));

        assert_eq!(parse_data_scope("simulated"), DataScope::Simulated);
        assert_eq!(parse_data_scope("mixed"), DataScope::Mixed);
        assert_eq!(parse_data_scope("real"), DataScope::Real);
        assert_eq!(parse_data_scope("other"), DataScope::Real);
    }

    #[tokio::test]
    async fn live_pg_authority_statuses_and_details() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            eprintln!("skip live pg_authority: DATABASE_URL unset");
            return;
        };
        let pool = connect_pg_pool(&url, 3).await.expect("pg");
        ensure_initial_schema(&pool).await.expect("schema");
        let store = PgAuthorityStore::new(pool.clone());

        assert!(store.achievement_statuses(&[]).await.unwrap().is_empty());
        assert!(store.scholar_statuses(&[]).await.unwrap().is_empty());

        let missing_a = AchievementId(Uuid::from_bytes([0xab; 16]));
        let missing_s = ScholarId(Uuid::from_bytes([0xcd; 16]));
        let ast = store.achievement_statuses(&[missing_a]).await.unwrap();
        assert!(matches!(ast[0].1, AchievementStatus::Hidden));
        let sst = store.scholar_statuses(&[missing_s]).await.unwrap();
        assert!(matches!(sst[0].1, ScholarStatus::Hidden));

        let pub_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO achievements (public_id, type, title, normalized_title, statistical_year,
                date_precision, data_scope, publication_status, keywords, type_details)
            VALUES ($1, 'paper', 'Cov Paper', 'cov paper', 2024, 'year', 'real', 'published',
                ARRAY['ml'], '{}'::jsonb)
            "#,
        )
        .bind(pub_id)
        .execute(&pool)
        .await
        .expect("insert achievement");

        let statuses = store
            .achievement_statuses(&[AchievementId(pub_id)])
            .await
            .unwrap();
        assert!(matches!(statuses[0].1, AchievementStatus::Published));

        let detail = store
            .get_achievement(AchievementId(pub_id), DataScope::Real)
            .await
            .unwrap();
        assert!(matches!(detail.status, AchievementStatus::Published));
        assert_eq!(detail.body["title"], "Cov Paper");

        assert!(
            store
                .get_achievement(AchievementId(pub_id), DataScope::Simulated)
                .await
                .is_err()
        );

        let scholar_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO scholars (public_id, name, normalized_name, aliases, data_scope,
                publication_status)
            VALUES ($1, 'Cov Scholar', 'cov scholar', ARRAY['CS'], 'real', 'published')
            "#,
        )
        .bind(scholar_id)
        .execute(&pool)
        .await
        .expect("insert scholar");

        let sdetail = store
            .get_scholar(ScholarId(scholar_id), DataScope::Real)
            .await
            .unwrap();
        assert!(matches!(sdetail.status, ScholarStatus::Published));
        assert_eq!(sdetail.body["name"], "Cov Scholar");

        // cleanup
        let _ = sqlx::query("DELETE FROM achievements WHERE public_id = $1")
            .bind(pub_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM scholars WHERE public_id = $1")
            .bind(scholar_id)
            .execute(&pool)
            .await;
    }
}
