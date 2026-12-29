//! 阶段 B：PostgreSQL `AuthorityStore` 只读实现（DI10 / DI11 / DI21）。
//! 严禁写入业务权威表。

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::{AchievementId, AchievementStatus, DataScope, ScholarId, ScholarStatus};
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use uuid::Uuid;

use crate::error::{not_found, search_backend_unavailable};
use crate::ports::{AuthorityAchievementRecord, AuthorityScholarRecord, AuthorityStore};
use crate::query::SearchQuery;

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

/// 公开引用只保留 HTTPS 公网域名与路径，不带采集参数或片段。
fn public_source_url(raw: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(raw).ok()?;
    let host = url.domain()?.trim_end_matches('.');
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || !host.contains('.')
        || [".local", ".localhost", ".internal"]
            .iter()
            .any(|suffix| host.ends_with(suffix))
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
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

        let by_id: HashMap<_, _> = rows
            .into_iter()
            .map(|row| (row.get::<Uuid, _>("public_id"), row))
            .collect();
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let status = match by_id.get(&id.0) {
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

        let by_id: HashMap<_, _> = rows
            .into_iter()
            .map(|row| (row.get::<Uuid, _>("public_id"), row))
            .collect();
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let status = match by_id.get(&id.0) {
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

    async fn matching_scholar_works(
        &self,
        scholars: &[Uuid],
        representatives: &[Uuid],
        query: &SearchQuery,
    ) -> Result<HashMap<Uuid, Vec<Uuid>>, AppError> {
        if scholars.is_empty() || (!query.filters_works() && representatives.is_empty()) {
            return Ok(HashMap::new());
        }
        // 署名机构、年份、类型和领域必须同时命中同一成果。第三篇仍匹配时保留学者，不补位。
        let rows: Vec<(Uuid, Vec<Uuid>)> = sqlx::query_as(
            "SELECT s.public_id, COALESCE(array_agg(DISTINCT a.public_id)
                    FILTER (WHERE a.public_id = ANY($2::uuid[])), '{}')
             FROM scholars s JOIN contributions c ON c.scholar_id = s.id
             JOIN achievements a ON a.id = c.achievement_id
             WHERE s.public_id = ANY($1) AND s.publication_status = 'published'
               AND c.status = 'confirmed' AND a.publication_status = 'published'
               AND ($3 OR a.public_id = ANY($2))
               AND ($4::integer IS NULL OR a.statistical_year >= $4)
               AND ($5::integer IS NULL OR a.statistical_year <= $5)
               AND ($6::jsonb = '[]'::jsonb OR $6::jsonb ? a.type::text)
               AND (cardinality($7::uuid[]) = 0 OR EXISTS (
                   SELECT 1 FROM organizations o WHERE o.id = c.affiliation_org_id AND o.public_id = ANY($7)))
               AND (cardinality($8::uuid[]) = 0 OR EXISTS (
                   SELECT 1 FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
                   WHERE ac.achievement_id = a.id AND t.public_id = ANY($8)))
             GROUP BY s.public_id",
        )
        .bind(scholars)
        .bind(representatives)
        .bind(query.filters_works())
        .bind(query.year_from)
        .bind(query.year_to)
        .bind(json!(query.types))
        .bind(&query.organization_ids)
        .bind(&query.topic_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        Ok(rows.into_iter().collect())
    }

    async fn get_achievement(
        &self,
        id: AchievementId,
        data_scope: DataScope,
    ) -> Result<AuthorityAchievementRecord, AppError> {
        let row = sqlx::query(
            r#"
            SELECT a.id, a.public_id, a.type, a.title, a.statistical_year, a.date_precision,
                   a.data_scope, a.type_details, a.doi, a.primary_identifier, a.keywords, a.publication_status,
                   a.split_into_ids, a.updated_at,
                   r.public_id AS replacement_public_id
            FROM achievements a
            LEFT JOIN achievements r ON r.id = a.merged_into_id
            WHERE a.public_id = $1 AND ($2 = 'mixed' OR a.data_scope = $2)
            "#,
        )
        .bind(id.0)
        .bind(crate::response::data_scope_wire(data_scope))
        .fetch_optional(&self.pool)
        .await
        .map_err(map_db)?
        .ok_or_else(|| not_found("achievement hidden or missing"))?;

        let db_id: i64 = row.get("id");
        let status_raw: String = row.get("publication_status");
        let rep: Option<Uuid> = row.try_get("replacement_public_id").ok().flatten();
        let split: Option<Vec<Uuid>> = row.try_get("split_into_ids").ok().flatten();
        let status = achievement_status(&status_raw, rep, split);

        if !matches!(status, AchievementStatus::Published) {
            let (replacement_ids, public_message) = match &status {
                AchievementStatus::Merged { replacement_id } => (
                    vec![replacement_id.0],
                    Some("This achievement was merged.".to_string()),
                ),
                AchievementStatus::Split { replacement_ids } => (
                    replacement_ids.iter().map(|r| r.0).collect(),
                    Some("This achievement was split.".to_string()),
                ),
                _ => (Vec::new(), None),
            };
            return Ok(AuthorityAchievementRecord {
                status,
                body: Value::Null,
                replacement_ids,
                public_message,
            });
        }

        let authors_fut = sqlx::query(
            r#"
            SELECT c.raw_name, s.public_id AS scholar_id, c.role_code,
                   s.name AS canonical_name, o.canonical_name AS affiliation_name
            FROM contributions c
            LEFT JOIN scholars s ON s.id = c.scholar_id
                AND c.status = 'confirmed' AND s.publication_status = 'published'
            LEFT JOIN organizations o ON o.id = c.affiliation_org_id
            WHERE c.achievement_id = $1
            ORDER BY c.author_order NULLS LAST, c.id
            "#,
        )
        .bind(db_id)
        .fetch_all(&self.pool);

        let orgs_fut = sqlx::query(
            r#"
            SELECT ao.role_code, COALESCE(o.canonical_name, ao.raw_organization_name) AS name,
                   o.public_id AS org_public_id
            FROM achievement_organizations ao
            LEFT JOIN organizations o ON o.id = ao.organization_id
            WHERE ao.achievement_id = $1
            ORDER BY o.id IS NULL, ao.confirmed DESC, ao.id
            "#,
        )
        .bind(db_id)
        .fetch_all(&self.pool);

        let classifications_fut = sqlx::query_scalar::<_, Value>(
            r#"SELECT jsonb_build_object('system', t.system, 'version', t.system_version,
                                        'code', t.code, 'name', t.name)
               FROM achievement_classifications ac JOIN topics t ON t.id = ac.topic_id
               WHERE ac.achievement_id = $1 ORDER BY ac.id"#,
        )
        .bind(db_id)
        .fetch_all(&self.pool);

        let sources_fut = sqlx::query(
            r#"SELECT r.source_url, d.name, r.fetched_at
               FROM source_records r JOIN data_sources d ON d.id = r.source_id
               WHERE r.achievement_id = $1 ORDER BY r.fetched_at DESC, r.id"#,
        )
        .bind(db_id)
        .fetch_all(&self.pool);

        let (authors, orgs, classifications, sources) =
            tokio::try_join!(authors_fut, orgs_fut, classifications_fut, sources_fut)
                .map_err(map_db)?;

        let mut authors_display = Vec::new();
        let mut confirmed_scholars = Vec::new();
        for a in &authors {
            let name: String = a.get("raw_name");
            authors_display.push(name.clone());
            if let Some(sp) = a.get::<Option<Uuid>, _>("scholar_id") {
                let role: String = a.get("role_code");
                confirmed_scholars.push(json!({
                    "id": sp,
                    "name": name,
                    "raw_name": name,
                    "canonical_name": a.get::<&str, _>("canonical_name"),
                    "affiliation_name": a.get::<Option<&str>, _>("affiliation_name"),
                    "role": role,
                }));
            }
        }

        let mut seen = std::collections::HashSet::new();
        let organization_relations: Vec<Value> = orgs
            .iter()
            .filter(|o| seen.insert((o.get::<&str, _>("role_code"), o.get::<&str, _>("name"))))
            .map(|o| {
                let role: String = o.get("role_code");
                let name: String = o.get("name");
                let oid: Option<Uuid> = o.try_get("org_public_id").ok().flatten();
                json!({ "role": role, "id": oid, "name": name })
            })
            .collect();

        let keywords: Vec<String> = row.try_get("keywords").unwrap_or_default();
        let updated_at: DateTime<Utc> = row.get("updated_at");
        let year: Option<i16> = row.try_get("statistical_year").ok().flatten();
        let doi: Option<String> = row.try_get("doi").ok().flatten();
        let mut identifiers = Vec::new();
        if let Some(d) = &doi {
            identifiers.push(json!({"doi": d}));
        }
        if let Some(primary) = row.get::<Option<String>, _>("primary_identifier")
            && Some(&primary) != doi.as_ref()
        {
            identifiers.push(json!({"primary_identifier": primary}));
        }

        let source_refs: Vec<_> = sources
            .iter()
            .map(|source| {
                let url = source
                    .get::<Option<&str>, _>("source_url")
                    .and_then(public_source_url);
                json!({"public_url": url, "source_name": source.get::<&str,_>("name"),
                   "captured_at": source.get::<DateTime<Utc>,_>("fetched_at").to_rfc3339()})
            })
            .collect();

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
            "classifications": classifications,
            "keywords": keywords,
            "source_refs": source_refs,
            "updated_at": updated_at.to_rfc3339(),
        });

        Ok(AuthorityAchievementRecord {
            status,
            body,
            replacement_ids: Vec::new(),
            public_message: None,
        })
    }

    async fn get_scholar_achievement_context(
        &self,
        id: ScholarId,
        data_scope: DataScope,
    ) -> Result<(ScholarStatus, Vec<Uuid>), AppError> {
        let (status, order, replacement): (String, Vec<Uuid>, Option<Uuid>) = sqlx::query_as(
            "SELECT s.publication_status, s.ordered_achievement_ids, r.public_id
             FROM scholars s LEFT JOIN scholars r ON r.id = s.merged_into_id
             WHERE s.public_id = $1 AND ($2 = 'mixed' OR s.data_scope = $2)",
        )
        .bind(id.0)
        .bind(crate::response::data_scope_wire(data_scope))
        .fetch_optional(&self.pool)
        .await
        .map_err(map_db)?
        .ok_or_else(|| not_found("scholar hidden or missing"))?;
        Ok((scholar_status(&status, replacement), order))
    }

    async fn get_scholar(
        &self,
        id: ScholarId,
        data_scope: DataScope,
    ) -> Result<AuthorityScholarRecord, AppError> {
        let row = sqlx::query(
            r#"
            SELECT s.public_id, s.name, s.aliases, s.biography, s.display_topic_ids, s.ordered_achievement_ids,
                   COALESCE((
                       SELECT jsonb_agg(to_jsonb(org) ORDER BY org.year_to DESC NULLS LAST, org.organization_id)
                       FROM (
                           SELECT o.public_id AS organization_id, o.canonical_name AS name,
                                  min(a.statistical_year) AS year_from, max(a.statistical_year) AS year_to,
                                  count(DISTINCT a.id) AS achievement_count
                           FROM contributions c
                           JOIN achievements a ON a.id = c.achievement_id
                           JOIN organizations o ON o.id = c.affiliation_org_id
                           WHERE c.scholar_id = s.id AND c.status = 'confirmed'
                             AND a.publication_status = 'published' AND ($2 = 'mixed' OR a.data_scope = $2)
                           GROUP BY o.public_id, o.canonical_name
                       ) org
                   ), '[]') AS affiliations,
                   COALESCE((
                       SELECT jsonb_agg(to_jsonb(work)) FROM (
                           SELECT a.public_id AS id, a.title, a.type, a.statistical_year
                           FROM achievements a
                           WHERE a.publication_status = 'published' AND ($2 = 'mixed' OR a.data_scope = $2)
                             AND a.id IN (SELECT c.achievement_id FROM contributions c
                                          WHERE c.scholar_id = s.id AND c.status = 'confirmed')
                           ORDER BY array_position(s.ordered_achievement_ids, a.public_id) NULLS LAST,
                                    a.statistical_year DESC NULLS LAST, a.public_id LIMIT 2
                       ) work
                   ), '[]') AS representatives,
                   CASE WHEN EXISTS (SELECT 1 FROM ownership_bindings b
                        WHERE b.scholar_id = s.id AND b.status = 'active')
                        THEN 'claimed' ELSE 'unclaimed' END AS claim_state,
                   s.publication_status, s.updated_at,
                   r.public_id AS replacement_public_id
            FROM scholars s
            LEFT JOIN scholars r ON r.id = s.merged_into_id
            WHERE s.public_id = $1 AND ($2 = 'mixed' OR s.data_scope = $2)
            "#,
        )
        .bind(id.0)
        .bind(crate::response::data_scope_wire(data_scope))
        .fetch_optional(&self.pool)
        .await
        .map_err(map_db)?
        .ok_or_else(|| not_found("scholar hidden or missing"))?;

        let status_raw: String = row.get("publication_status");
        let rep: Option<Uuid> = row.try_get("replacement_public_id").ok().flatten();
        let status = scholar_status(&status_raw, rep);
        let updated_at: DateTime<Utc> = row.get("updated_at");
        let aliases: Vec<String> = row.try_get("aliases").unwrap_or_default();

        let body = json!({
            "id": row.get::<Uuid, _>("public_id"),
            "name": row.get::<String, _>("name"),
            "aliases": aliases,
            "affiliations": row.get::<Value, _>("affiliations"),
            "representative_achievements": row.get::<Value, _>("representatives"),
            "ordered_achievement_ids": row.get::<Vec<Uuid>, _>("ordered_achievement_ids"),
            "biography": row.get::<String, _>("biography"),
            "topic_ids": row.get::<Vec<Uuid>, _>("display_topic_ids"),
            "claim_state": row.get::<String, _>("claim_state"),
            "public_updated_at": updated_at.to_rfc3339(),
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
    }

    #[test]
    fn source_urls_exclude_private_locations_and_parameters() {
        assert_eq!(
            public_source_url("https://example.org/item?view=1#part").as_deref(),
            Some("https://example.org/item")
        );
        for url in [
            "file:///data",
            "https://127.0.0.1/item",
            "https://intranet.local/path",
            "https://internal",
            "https://user@example.org/item",
        ] {
            assert_eq!(public_source_url(url), None);
        }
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

        let (status, order) = store
            .get_scholar_achievement_context(ScholarId(scholar_id), DataScope::Real)
            .await
            .unwrap();
        assert_eq!(status, ScholarStatus::Published);
        assert!(order.is_empty());
        let sdetail = store
            .get_scholar(ScholarId(scholar_id), DataScope::Real)
            .await
            .unwrap();
        assert!(matches!(sdetail.status, ScholarStatus::Published));
        assert_eq!(sdetail.body["name"], "Cov Scholar");

        assert_eq!(sdetail.body["claim_state"], "unclaimed");
        assert_eq!(sdetail.body["topic_ids"], json!([]));
        assert!(sdetail.body["public_updated_at"].is_string());
        sqlx::query(
            "INSERT INTO contributions (achievement_id,scholar_id,raw_name,role_code,status)
            SELECT a.id,s.id,'原始署名','author','confirmed' FROM achievements a, scholars s
            WHERE a.public_id=$1 AND s.public_id=$2",
        )
        .bind(pub_id)
        .bind(scholar_id)
        .execute(&pool)
        .await
        .unwrap();
        let detail = store
            .get_achievement(AchievementId(pub_id), DataScope::Mixed)
            .await
            .unwrap();
        assert_eq!(
            detail.body["confirmed_scholars"][0]["id"],
            json!(scholar_id)
        );
        let author = &detail.body["confirmed_scholars"][0];
        assert_eq!(author["raw_name"], "原始署名");
        assert_eq!(author["canonical_name"], "Cov Scholar");
        assert_eq!(author["affiliation_name"], Value::Null);
        let portal = store
            .get_scholar(ScholarId(scholar_id), DataScope::Real)
            .await
            .unwrap();
        assert_eq!(portal.body["affiliations"], json!([]));
        assert_eq!(
            portal.body["representative_achievements"][0]["id"],
            json!(pub_id)
        );
        let filters: SearchQuery =
            serde_json::from_value(json!({"mode":"scholar","year_from":2024,"types":["paper"]}))
                .unwrap();
        let live = store
            .matching_scholar_works(&[scholar_id], &[pub_id], &filters)
            .await
            .unwrap();
        assert_eq!(live[&scholar_id], [pub_id]);
        sqlx::query(
            "UPDATE contributions SET status='unresolved', scholar_id=NULL
                     WHERE achievement_id=(SELECT id FROM achievements WHERE public_id=$1)",
        )
        .bind(pub_id)
        .execute(&pool)
        .await
        .unwrap();
        let live = store
            .matching_scholar_works(&[scholar_id], &[pub_id], &filters)
            .await
            .unwrap();
        assert!(live.is_empty());
        let work = store
            .get_achievement(AchievementId(pub_id), DataScope::Real)
            .await
            .unwrap();
        assert_eq!(work.body["confirmed_scholars"], json!([]));
        let portal = store
            .get_scholar(ScholarId(scholar_id), DataScope::Real)
            .await
            .unwrap();
        assert_eq!(portal.body["representative_achievements"], json!([]));
        sqlx::query(
            "UPDATE contributions SET status='confirmed',
                     scholar_id=(SELECT id FROM scholars WHERE public_id=$2)
                     WHERE achievement_id=(SELECT id FROM achievements WHERE public_id=$1)",
        )
        .bind(pub_id)
        .bind(scholar_id)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query("UPDATE scholars SET publication_status='hidden' WHERE public_id=$1")
            .bind(scholar_id)
            .execute(&pool)
            .await
            .unwrap();
        let detail = store
            .get_achievement(AchievementId(pub_id), DataScope::Mixed)
            .await
            .unwrap();
        assert_eq!(detail.body["authors_display"], json!(["原始署名"]));
        assert_eq!(detail.body["confirmed_scholars"], json!([]));
        sqlx::query("DELETE FROM contributions WHERE achievement_id=(SELECT id FROM achievements WHERE public_id=$1)")
            .bind(pub_id).execute(&pool).await.unwrap();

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
