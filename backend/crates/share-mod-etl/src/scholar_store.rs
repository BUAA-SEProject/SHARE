//! DI10 scholar creation inside the caller's transaction. Creating a scholar
//! never links a contribution or turns a name match into an identity match.
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::ScholarId;
use share_storage::{PgTx, StorageError};
use std::collections::HashSet;
use uuid::Uuid;

use crate::scholar_input::{CreateScholarInput, Evidence, invalid_input, public_host};

fn conflict(message: &str) -> AppError {
    AppError::Conflict {
        code: "VERSION_OR_STATE_CONFLICT",
        message: message.into(),
    }
}

async fn current_source(
    tx: &mut PgTx<'_>,
    id: &str,
    version: i64,
) -> Result<(i64, String), AppError> {
    let id = Uuid::parse_str(id).map_err(|_| invalid_input("invalid source record id"))?;
    // A new version is a different row, so matching the cited UUID and its
    // content_version alone would still accept superseded evidence.
    let row: Option<(i64, String, String, i32, bool)> = sqlx::query_as(
        "SELECT r.source_id, r.data_scope, r.quality_status, r.content_version,
                EXISTS (SELECT 1 FROM source_records newer
                        WHERE newer.source_id = r.source_id
                          AND newer.source_record_key = r.source_record_key
                          AND newer.content_version > r.content_version)
         FROM source_records r WHERE r.public_id = $1 FOR SHARE OF r",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(StorageError::from)?;
    let (source_id, scope, quality, actual_version, superseded) =
        row.ok_or_else(|| invalid_input("unknown source record"))?;
    if superseded || i64::from(actual_version) != version {
        return Err(conflict("source record version is no longer current"));
    }
    if quality != "normalized" {
        return Err(invalid_input(
            "source record is not usable as identity evidence",
        ));
    }
    Ok((source_id, scope))
}

async fn display_topics(tx: &mut PgTx<'_>, values: &[String]) -> Result<Vec<Uuid>, AppError> {
    let mut ids = Vec::new();
    for value in values {
        let id = Uuid::parse_str(value).map_err(|_| invalid_input("invalid topic id"))?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if !ids.is_empty() {
        let found: Vec<Uuid> = sqlx::query_scalar(
            "SELECT public_id FROM topics
             WHERE public_id = ANY($1) AND system = 'topic' AND active FOR SHARE",
        )
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(StorageError::from)?;
        if found.len() != ids.len() {
            return Err(invalid_input("expected active platform topics"));
        }
    }
    Ok(ids)
}

pub(super) async fn insert_scholar(
    tx: &mut PgTx<'_>,
    input: &CreateScholarInput,
) -> Result<CreatedScholar, AppError> {
    let spec = &input.scholar_spec;
    let mut source = None;
    let mut scope = None;
    let mut confirmed = false;
    let evidence: Vec<&Evidence> = spec.evidence.iter().chain(&input.evidence).collect();
    for entry in &evidence {
        match entry {
            // Admin attests the institution page and reason. Never fetch a submitted URL.
            Evidence::PublicUrl { .. } => confirmed = true,
            Evidence::SourceRecord {
                source_record_id,
                source_version,
                ..
            } => {
                let (id, data_scope) =
                    current_source(tx, source_record_id, *source_version).await?;
                if scope.as_ref().is_some_and(|s| *s != data_scope) {
                    return Err(invalid_input("cannot mix real and simulated evidence"));
                }
                if spec.source_author_key.is_some() && source.is_some_and(|s| s != id) {
                    return Err(invalid_input(
                        "source author key requires one unambiguous source",
                    ));
                }
                source = Some(id);
                scope = Some(data_scope);
            }
        }
    }
    let mapping = match (&spec.source_author_key, source) {
        (Some(key), Some(id)) if !key.as_stored().trim().is_empty() => Some((id, key.as_stored())),
        (Some(_), _) => return Err(invalid_input("source author key requires source evidence")),
        (None, _) if !confirmed => return Err(invalid_input("identity confirmation required")),
        (None, _) => None,
    };
    let topics = display_topics(tx, &spec.topic_ids).await?;
    let status = if confirmed { "published" } else { "candidate" };
    let row: Option<(i64, Uuid, i64, DateTime<Utc>)> = sqlx::query_as(
        "INSERT INTO scholars (name, normalized_name, aliases, biography, display_topic_ids,
                               orcid, data_scope, publication_status)
         VALUES ($1, lower(regexp_replace(btrim($1), '[[:space:]]+', ' ', 'g')), $2, $3, $4, $5, $6, $7)
         ON CONFLICT (orcid) DO NOTHING RETURNING id, public_id, version, updated_at",
    )
    .bind(&spec.name)
    .bind(&spec.aliases)
    .bind(&spec.biography)
    .bind(&topics)
    .bind(&spec.orcid)
    .bind(scope.as_deref().unwrap_or("real"))
    .bind(status)
    .fetch_optional(&mut **tx)
    .await
    .map_err(StorageError::from)?;
    let (scholar_id, public_id, version, updated_at) =
        row.ok_or_else(|| conflict("ORCID is already assigned"))?;

    if let Some((source_id, key)) = mapping {
        // This also protects rejected/reassigned keys and equal 240-character
        // prefixes. Never upsert a previous decision into an active mapping.
        let inserted = sqlx::query(
            "INSERT INTO scholar_source_mappings (source_id, external_author_key, scholar_id, evidence)
             VALUES ($1, $2, $3, $4) ON CONFLICT (source_id, external_author_key) DO NOTHING",
        )
        .bind(source_id)
        .bind(key)
        .bind(scholar_id)
        .bind(sqlx::types::Json(evidence))
        .execute(&mut **tx)
        .await
        .map_err(StorageError::from)?;
        if inserted.rows_affected() != 1 {
            return Err(conflict("source author key already has a mapping decision"));
        }
    }
    Ok(CreatedScholar {
        id: ScholarId(public_id),
        version,
        updated_at,
        topics,
        status,
        data_scope: scope.unwrap_or_else(|| "real".into()),
    })
}

// The portal and the newly inserted scholar share their initial version.
// Return the database timestamp and the validated, deduplicated topic IDs.
#[derive(Debug)]
pub(super) struct CreatedScholar {
    pub id: ScholarId,
    pub version: i64,
    pub updated_at: DateTime<Utc>,
    pub data_scope: String,
    pub status: &'static str,
    pub topics: Vec<Uuid>,
}

#[derive(Serialize)]
struct SourceRef {
    public_url: String,
    source_name: String,
    captured_at: DateTime<Utc>,
}

impl CreatedScholar {
    pub(super) async fn response(
        &self,
        tx: &mut PgTx<'_>,
        input: &CreateScholarInput,
    ) -> Result<Value, AppError> {
        let spec = &input.scholar_spec;
        let mut refs = Vec::new();
        let mut seen = HashSet::new();
        let mut records = Vec::new();
        for item in spec.evidence.iter().chain(&input.evidence) {
            match item {
                Evidence::PublicUrl { url, .. } => {
                    let name = public_host(url)
                        .ok_or_else(|| invalid_input("invalid public reference"))?;
                    if seen.insert(url.clone()) {
                        refs.push(SourceRef {
                            public_url: url.clone(),
                            source_name: name,
                            captured_at: self.updated_at,
                        });
                    }
                }
                Evidence::SourceRecord {
                    source_record_id, ..
                } => {
                    records.push(
                        Uuid::parse_str(source_record_id)
                            .map_err(|_| invalid_input("invalid source record id"))?,
                    );
                }
            }
        }
        if !records.is_empty() {
            let rows: Vec<(String, String, DateTime<Utc>)> = sqlx::query_as(
                "SELECT r.source_url, s.name, r.fetched_at FROM source_records r
                 JOIN data_sources s ON s.id = r.source_id
                 WHERE r.public_id = ANY($1) AND r.source_url IS NOT NULL
                 ORDER BY array_position($1, r.public_id)",
            )
            .bind(&records)
            .fetch_all(&mut **tx)
            .await
            .map_err(StorageError::from)?;
            for (public_url, source_name, captured_at) in rows {
                if public_host(&public_url).is_some() && seen.insert(public_url.clone()) {
                    refs.push(SourceRef {
                        public_url,
                        source_name,
                        captured_at,
                    });
                }
            }
        }
        Ok(json!({
            "id":self.id, "name":spec.name, "aliases":spec.aliases, "biography":spec.biography,
            "topic_ids":self.topics, "status":self.status, "version":self.version,
            "source_refs":refs, "claim_state":"unclaimed", "public_updated_at":self.updated_at,
            "ordered_achievement_ids":[], "portal_version":self.version,
        }))
    }
}
