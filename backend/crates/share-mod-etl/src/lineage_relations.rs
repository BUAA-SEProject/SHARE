//! Rebuild only ETL-owned links. A classification has no source_record_id,
//! so a split cannot infer a topic for any child from its parent's topic.
use super::{Work, conflict, db_error};
use crate::scholar_input::Evidence;
use chrono::NaiveDate;
use serde_json::Value;
use share_core::AppError;
use share_storage::PgTx;
use sqlx::FromRow;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(FromRow)]
struct Link {
    id: i64,
    achievement_id: i64,
    organization_id: Option<i64>,
    organization: Option<Uuid>,
    name: String,
    role: String,
    occurred_on: Option<NaiveDate>,
    confirmed: bool,
    evidence: Value,
}

#[derive(Hash, Eq, PartialEq)]
struct Key {
    target: i64,
    role: String,
    organization: Option<i64>,
    // A name can distinguish unknown institutions, never two known IDs.
    unlinked_name: Option<String>,
}

struct Rebuilt<'a> {
    first: &'a Link,
    date: Option<NaiveDate>,
    evidence: Vec<Value>,
}

type Proof = HashMap<Uuid, (i32, i64)>;

fn destination(item: &Value, proof: &Proof) -> Option<i64> {
    let Evidence::SourceRecord {
        source_record_id,
        source_version,
        explanation,
    } = serde_json::from_value(item.clone()).ok()?
    else {
        return None;
    };
    let uuid = Uuid::parse_str(&source_record_id).ok()?;
    let &(version, to) = proof.get(&uuid)?;
    (uuid.to_string() == source_record_id
        && i64::from(version) == source_version
        && !explanation.trim().is_empty()
        && explanation.chars().count() <= 1000)
        .then_some(to)
}

fn removed(link: &Link, decisions: &[Value]) -> bool {
    decisions.iter().any(|d| {
        d["kind"] == "organization_relation"
            && d["role"] == link.role
            && (d["action"] == "remove" || d["action"] == "replace")
            && match (link.organization, d["organization_id"].as_str()) {
                (Some(id), Some(old)) => old == id.to_string(),
                _ => d["organization_name"] == link.name,
            }
    })
}

fn combine<'a>(
    out: &mut HashMap<Key, Rebuilt<'a>>,
    target: i64,
    link: &'a Link,
    evidence: &[Value],
) -> Result<(), AppError> {
    let key = Key {
        target,
        role: link.role.clone(),
        organization: link.organization_id,
        unlinked_name: link.organization_id.is_none().then(|| link.name.clone()),
    };
    let row = out.entry(key).or_insert_with(|| Rebuilt {
        first: link,
        date: None,
        evidence: Vec::new(),
    });
    // Confirmation is per relation, not per evidence item. Coalescing
    // unlike flags would confirm pending evidence on a later split.
    if row.first.confirmed != link.confirmed
        || row.date.zip(link.occurred_on).is_some_and(|(a, b)| a != b)
    {
        return Err(conflict());
    }
    row.date = row.date.or(link.occurred_on);
    for item in evidence {
        if !row.evidence.contains(item) {
            row.evidence.push(item.clone());
        }
        if row.evidence.len() > 5 {
            return Err(conflict());
        }
    }
    Ok(())
}

async fn classifications(
    tx: &mut PgTx<'_>,
    root: &Work,
    participants: &[i64],
    split: bool,
    decisions: &[Value],
) -> Result<(), AppError> {
    let topics: Vec<(i64, Option<Uuid>)> = sqlx::query_as(
        "SELECT c.achievement_id,t.public_id FROM achievement_classifications c
         LEFT JOIN topics t ON t.id=c.topic_id WHERE c.achievement_id=ANY($1)
         ORDER BY c.id FOR UPDATE OF c",
    )
    .bind(participants)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if topics.iter().any(|&(owner, topic)| {
        owner != root.id
            && (split
                || topic.is_some_and(|id| {
                    decisions.iter().any(|d| {
                        d["kind"] == "classification"
                            && d["action"] == "remove"
                            && d["topic_id"] == id.to_string()
                    })
                }))
    }) {
        return Err(conflict());
    }
    if !split {
        // Retain the original rows as evidence on the absorbed IDs. For
        // overlapping topics keep the survivor's provenance and any human flag.
        sqlx::query(
            "INSERT INTO achievement_classifications AS retained
                (achievement_id,topic_id,mapping_id,mapping_version,source_label,confirmed_by_human)
             SELECT DISTINCT ON (topic_id) $1,topic_id,mapping_id,mapping_version,
                source_label,confirmed_by_human FROM achievement_classifications
             WHERE achievement_id=ANY($2) AND achievement_id<>$1
             ORDER BY topic_id,confirmed_by_human DESC,id
             ON CONFLICT (achievement_id,topic_id) DO UPDATE SET confirmed_by_human=true
             WHERE EXCLUDED.confirmed_by_human AND NOT retained.confirmed_by_human",
        )
        .bind(root.id)
        .bind(participants)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    }
    Ok(())
}

pub(super) async fn rebuild(
    tx: &mut PgTx<'_>,
    root: &Work,
    participants: &[i64],
    split: bool,
    proof: &Proof,
) -> Result<(), AppError> {
    let decisions: Vec<Value> = sqlx::query_scalar(
        "SELECT COALESCE(decision_payload->'governance_proposal',proposal)
         FROM review_cases WHERE target_type='achievement' AND target_public_id=$1
           AND status='resolved' AND decision='correct'
           AND COALESCE(decision_payload->'governance_proposal',proposal) IS NOT NULL",
    )
    .bind(root.public_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    classifications(tx, root, participants, split, &decisions).await?;
    let links: Vec<Link> = sqlx::query_as(
        "SELECT r.id,r.achievement_id,r.organization_id,o.public_id AS organization,
            r.raw_organization_name AS name,r.role_code AS role,r.occurred_on,r.confirmed,r.evidence
         FROM achievement_organizations r LEFT JOIN organizations o ON o.id=r.organization_id
         WHERE r.achievement_id=ANY($1)
         ORDER BY (r.achievement_id=$2) DESC,r.id FOR UPDATE OF r",
    )
    .bind(participants)
    .bind(root.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let mut out = HashMap::new();
    let mut discard = Vec::new();
    for link in &links {
        if !matches!(
            (root.kind.as_str(), link.role.as_str()),
            ("paper", "affiliation")
                | ("patent", "applicant" | "rightsholder")
                | ("project", "host" | "implementer")
                | ("award", "completing_organization")
        ) {
            return Err(conflict());
        }
        let items = link.evidence.as_array().ok_or_else(conflict)?;
        if !split {
            if link.achievement_id != root.id && removed(link, &decisions) {
                return Err(conflict());
            }
            combine(&mut out, root.id, link, items)?;
            continue;
        }
        if link.achievement_id != root.id {
            return Err(conflict());
        }
        // Keep unattributable proof pending on the original. A URL or
        // stale version cannot establish which replacement owns this link.
        let mut pending = Vec::new();
        for item in items {
            if let Some(to) = destination(item, proof) {
                combine(&mut out, to, link, std::slice::from_ref(item))?;
            } else {
                pending.push(item);
            }
        }
        if items.is_empty() || !pending.is_empty() {
            sqlx::query(
                "UPDATE achievement_organizations SET confirmed=false,evidence=$1 WHERE id=$2",
            )
            .bind(sqlx::types::Json(pending))
            .bind(link.id)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        } else {
            discard.push(link.id);
        }
    }
    let mut counts = HashMap::new();
    for key in out.keys() {
        let count = counts.entry(key.target).or_insert(0);
        *count += 1;
        if *count > 500 {
            return Err(conflict());
        }
    }
    if !split {
        let kept: std::collections::HashSet<_> = out.values().map(|r| r.first.id).collect();
        discard.extend(links.iter().map(|r| r.id).filter(|id| !kept.contains(id)));
    }
    if !discard.is_empty() {
        sqlx::query("DELETE FROM achievement_organizations WHERE id=ANY($1)")
            .bind(discard)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
    }
    for (key, row) in out {
        let evidence = Value::Array(row.evidence);
        if split {
            sqlx::query(
                "INSERT INTO achievement_organizations(achievement_id,organization_id,
                 raw_organization_name,role_code,occurred_on,confirmed,evidence)
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(key.target)
            .bind(key.organization)
            .bind(&row.first.name)
            .bind(key.role)
            .bind(row.date)
            .bind(row.first.confirmed)
            .bind(evidence)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        } else {
            sqlx::query(
                "UPDATE achievement_organizations SET achievement_id=$1,occurred_on=$2,
                 confirmed=$3,evidence=$4 WHERE id=$5",
            )
            .bind(key.target)
            .bind(row.date)
            .bind(row.first.confirmed)
            .bind(evidence)
            .bind(row.first.id)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        }
    }
    Ok(())
}
