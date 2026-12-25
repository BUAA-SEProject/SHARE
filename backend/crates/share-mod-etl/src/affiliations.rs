//! DI06/15/22/30. Only attach evidence to a live, current source link.
//! Directory maintenance and reclassification remain separate operations.
use crate::ingest::VerifiedLink;
use crate::{
    contributor::external_key, envelope::SourceRecord, evidence::scope_name, normalize::SourceDate,
    source::Cleaned,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use share_core::tx_handoffs::AutoReviewCaseInput;
use share_domain::AchievementType;
use share_storage::PgTx;
use sqlx::FromRow;
use uuid::Uuid;
#[path = "batch_context.rs"]
mod batch_context;
pub(crate) use batch_context::{
    BatchContext, BatchScholarCache, CachedKey, CachedScholar, Metadata, PendingAudit,
    SOURCE_COLUMNS,
};
use batch_context::{TopicCache, load_topics, topic_key};

#[derive(Default)]
pub struct Relations {
    pub organizations: u64,
    pub classifications: u64,
    pub reviews: Vec<AutoReviewCaseInput>,
}

#[derive(FromRow)]
struct Link {
    source: Uuid,
    source_id: i64,
    registered: String,
    content_version: i32,
    achievement_id: i64,
    target: Uuid,
    mapping_version: String,
    started_at: Option<DateTime<Utc>>,
}

impl Relations {
    fn review(&mut self, source: Uuid, target: Option<Uuid>, case: &str, reason: &str) {
        if self
            .reviews
            .iter()
            .any(|r| r.quarantine_reason.as_deref() == Some(reason))
        {
            return;
        }
        self.reviews.push(AutoReviewCaseInput {
            case_type: case.into(),
            severity: if case == "classification_unmapped" {
                "S3"
            } else {
                "S2"
            }
            .into(),
            target_type: target.map(|_| "achievement".into()),
            target_public_id: target,
            source_record_ids: vec![source],
            quarantine_reason: Some(reason.into()),
            candidates: json!([]),
        });
    }
}

pub(crate) async fn confirmed_org(
    tx: &mut PgTx<'_>,
    source_id: i64,
    key: &str,
) -> Result<Option<i64>, sqlx::Error> {
    Ok(confirmed_identity(tx, source_id, key)
        .await?
        .map(|(id, _)| id))
}

fn valid_org_key(key: &str) -> bool {
    !key.trim().is_empty() && !key.contains('\0') && key.chars().count() <= 240
}

async fn confirmed_identity(
    tx: &mut PgTx<'_>,
    source_id: i64,
    key: &str,
) -> Result<Option<(i64, Uuid)>, sqlx::Error> {
    if !valid_org_key(key) {
        return Ok(None);
    }
    sqlx::query_as(
        "SELECT o.id,o.public_id FROM organization_source_mappings m
        JOIN organizations o ON o.id=m.organization_id
        WHERE m.source_id=$1 AND m.external_org_key=$2 AND m.confirmed AND o.status='active'
        FOR SHARE OF m,o",
    )
    .bind(source_id)
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
}

fn day(date: SourceDate) -> Option<NaiveDate> {
    match date {
        SourceDate::Day(d) => Some(d),
        _ => None,
    }
}

struct Organization<'a> {
    role: &'static str,
    name: &'a str,
    key: Option<&'a str>,
    date: Option<NaiveDate>,
}

fn organizations<'a>(cleaned: &'a Cleaned, raw: &'a SourceRecord) -> Vec<Organization<'a>> {
    let mut rows = Vec::new();
    // Only explicitly typed organization columns can distinguish legal
    // entities from individuals. An untyped assignee does not establish a role.
    let mut column = |field: &str, role, date| {
        if let Some(values) = raw.source_fields.get(field).and_then(Value::as_array) {
            for value in values {
                let name = value
                    .as_str()
                    .or_else(|| value["name"].as_str())
                    .or_else(|| value["display_name"].as_str());
                let key = value["id"].as_str().or_else(|| value["ror"].as_str());
                rows.push(Organization {
                    role,
                    name: name.unwrap_or_default(),
                    key,
                    date,
                });
            }
        }
    };
    match cleaned {
        Cleaned::Paper(p) => {
            for i in p.authors.iter().flat_map(|a| &a.institutions) {
                rows.push(Organization {
                    role: "affiliation",
                    name: &i.name,
                    key: i.source_id.as_deref().or(i.ror.as_deref()),
                    date: day(p.date),
                });
            }
        }
        Cleaned::Project(p) => {
            column("implementer_organizations", "implementer", day(p.start));
            if let Some(name) = &p.host {
                rows.push(Organization {
                    role: "host",
                    name,
                    key: if raw.source == "openalex_awards" {
                        raw.source_fields
                            .get("host_organization_id")
                            .and_then(Value::as_str)
                    } else {
                        None
                    },
                    date: day(p.start),
                });
            }
        }
        Cleaned::Patent(p) => {
            column("applicant_organizations", "applicant", p.applied_on);
            if p.version.is_grant {
                column("rightsholder_organizations", "rightsholder", p.granted_on);
            }
        }
        Cleaned::Award(a) => {
            for name in &a.completing_organizations {
                rows.push(Organization {
                    role: "completing_organization",
                    name,
                    key: Some(name),
                    date: day(a.announcement_date),
                });
            }
        }
    }
    rows
}

#[derive(FromRow)]
struct ExistingOrganization {
    id: i64,
    organization_id: Option<i64>,
    name: String,
    role: String,
    confirmed: bool,
    evidence: Value,
}

struct RelationContext<'a> {
    batch: Option<&'a BatchContext>,
    new: bool,
}

async fn save_organizations(
    tx: &mut PgTx<'_>,
    link: &Link,
    raw: &SourceRecord,
    rows: Vec<Organization<'_>>,
    decisions: &[Value],
    result: &mut Relations,
    ctx: &RelationContext<'_>,
) -> Result<(), sqlx::Error> {
    if rows.is_empty() {
        return Ok(());
    }
    let existing: Vec<ExistingOrganization> = if ctx.new {
        vec![]
    } else {
        sqlx::query_as(
        "SELECT id,organization_id,raw_organization_name AS name,role_code AS role,confirmed,evidence
         FROM achievement_organizations WHERE achievement_id=$1 FOR UPDATE")
         .bind(link.achievement_id).fetch_all(&mut **tx).await?
    };
    let evidence = json!([{"kind":"source_record","source_record_id":link.source,
        "source_version":link.content_version,"explanation":"来源记录明确列出的成果机构与角色"}]);
    let mut seen = std::collections::HashSet::new();
    let (mut ids, mut names, mut roles, mut dates) = (vec![], vec![], vec![], vec![]);
    for row in rows {
        let mut review =
            |reason| result.review(link.source, Some(link.target), "identity_unknown", reason);
        if row.name.chars().count() > 240 {
            review("organization_name_too_long");
            continue;
        }
        if row.name.trim().is_empty() || row.name.contains(['\0', '@']) {
            review("invalid_organization_name");
            continue;
        }
        let identity = match row.key {
            Some(key) if !key.trim().is_empty() && !key.contains('\0') => {
                let key = external_key("org", &link.registered, raw, key);
                match ctx.batch {
                    Some(batch) => batch.org_cache.get(&key).copied(),
                    None => confirmed_identity(tx, link.source_id, &key).await?,
                }
            }
            _ => None,
        };
        let org = identity.map(|(id, _)| id);
        // Deduplicate by confirmed identity. Two confirmed institutions
        // with different identifiers may legitimately have the same name.
        if !seen.insert((row.role, org, org.is_none().then_some(row.name))) {
            continue;
        }
        let same_role = || existing.iter().filter(|e| e.role == row.role);
        if let Some(old) =
            same_role().find(|e| e.organization_id == org && (org.is_some() || e.name == row.name))
        {
            if old.confirmed != org.is_some() {
                review("organization_relation_conflict");
                continue;
            }
            // Preserve evidence supplied by governance. Append only to a
            // prior source link, at most once per immutable source version.
            if let Some(items) = old.evidence.as_array()
                && !items.is_empty()
                && items.iter().all(|v| v["kind"] == "source_record")
                && !items
                    .iter()
                    .any(|v| v["source_record_id"] == evidence[0]["source_record_id"])
            {
                if items.len() >= 5 {
                    review("organization_evidence_limit");
                } else {
                    sqlx::query(
                        "UPDATE achievement_organizations SET evidence=evidence || $2 WHERE id=$1",
                    )
                    .bind(old.id)
                    .bind(&evidence)
                    .execute(&mut **tx)
                    .await?;
                }
            }
            continue;
        }
        let removed = decisions.iter().any(|d| {
            if d["kind"] != "organization_relation"
                || d["role"] != row.role
                || (d["action"] != "remove" && d["action"] != "replace")
            {
                return false;
            }
            // A confirmed identity survives renames. A scoped raw-name
            // comparison is only a fallback for an unlinked organization.
            match (identity, d["organization_id"].as_str()) {
                (Some((_, id)), Some(removed_id)) => removed_id == id.to_string(),
                _ => d["organization_name"] == row.name,
            }
        });
        if same_role().any(|e| e.name == row.name) || removed {
            review("organization_relation_conflict");
            continue;
        }
        ids.push(org);
        names.push(row.name);
        roles.push(row.role);
        dates.push(row.date);
    }
    if !ids.is_empty() {
        result.organizations += sqlx::query(
            "INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,
                role_code,occurred_on,confirmed,evidence)
             SELECT $1,org,name,role,day,org IS NOT NULL,$6
             FROM unnest($2::bigint[],$3::text[],$4::text[],$5::date[]) AS u(org,name,role,day)")
            .bind(link.achievement_id).bind(ids).bind(names).bind(roles).bind(dates).bind(&evidence)
            .execute(&mut **tx).await?.rows_affected();
    }
    Ok(())
}

// Vendor labels are evidence, never classification keys. A mapping edition
// or a raw object edition cannot stand in for the source dictionary version.
fn attribute<'a>(value: &'a Value, keys: &[&str], limit: usize) -> Option<&'a str> {
    let mut found = None;
    for v in keys.iter().filter_map(|k| value.get(k)) {
        let text = v.as_str()?;
        if text.trim().is_empty()
            || text.contains('\0')
            || text.chars().count() > limit
            || found.is_some_and(|previous| previous != text)
        {
            return None;
        }
        found = Some(text);
    }
    found
}

#[derive(FromRow)]
struct PreloadedTopic {
    mapping_id: i64,
    topic_id: i64,
    public_id: Uuid,
    system: String,
    system_version: String,
}

fn classification_attributes(value: &Value) -> Option<(&str, &str, &str, &str)> {
    let system = attribute(value, &["source_system", "system"], 64)?;
    let version = attribute(value, &["source_version", "version"], 32)?;
    let code = attribute(value, &["source_code", "code", "id"], 128)?;
    let labels = ["display_name", "name", "label"];
    let label = if labels.iter().any(|k| value.get(k).is_some()) {
        attribute(value, &labels, 240)?
    } else {
        code
    };
    Some((system, version, code, label))
}

fn topic_values<'a>(cleaned: &'a Cleaned, raw: &'a SourceRecord) -> Option<&'a [Value]> {
    match cleaned {
        Cleaned::Paper(p) => Some(&p.topics),
        _ => match raw.source_fields.get("topics") {
            None | Some(Value::Null) => Some(&[]),
            Some(Value::Array(list)) => Some(list),
            _ => None,
        },
    }
}

#[derive(FromRow)]
struct PreviousTopic {
    topic_id: i64,
    system: String,
    source_system: Option<String>,
    source_version: Option<String>,
    source_code: Option<String>,
    human_label: Option<String>,
}

async fn classify(
    tx: &mut PgTx<'_>,
    link: &Link,
    topics: &[Value],
    decisions: &[Value],
    result: &mut Relations,
    ctx: &RelationContext<'_>,
) -> sqlx::Result<()> {
    let local;
    let cache: &TopicCache = match ctx.batch {
        Some(batch) => &batch.topic_cache,
        None => {
            local = load_topics(
                tx,
                link.started_at,
                topics.iter().filter_map(topic_key).collect(),
            )
            .await?;
            &local
        }
    };
    let previous: Vec<PreviousTopic> = if ctx.new || cache.is_empty() {
        vec![]
    } else {
        sqlx::query_as(
            "SELECT c.topic_id,t.system,m.source_system,m.source_version,m.source_code,
            CASE WHEN c.confirmed_by_human THEN c.source_label END AS human_label
            FROM achievement_classifications c JOIN topics t ON t.id=c.topic_id
            LEFT JOIN classification_mappings m ON m.id=c.mapping_id WHERE c.achievement_id=$1",
        )
        .bind(link.achievement_id)
        .fetch_all(&mut **tx)
        .await?
    };
    let mut seen: std::collections::HashSet<_> = previous.iter().map(|p| p.topic_id).collect();
    let (mut ids, mut mappings, mut labels) = (vec![], vec![], vec![]);
    let mut complete = true;
    for value in topics {
        let Some((system, version, code, label)) = classification_attributes(value) else {
            complete = false;
            continue;
        };
        let Some(matches) = cache.get(&(system.into(), version.into(), code.into())) else {
            complete = false;
            continue;
        };
        for m in matches {
            if seen.contains(&m.topic_id) {
                continue;
            }
            let conflict = previous.iter().any(|p| {
                p.system == m.system
                    && ((p.source_system.as_deref() == Some(system)
                        && p.source_version.as_deref() == Some(version)
                        && p.source_code.as_deref() == Some(code))
                        || p.human_label.as_deref() == Some(label))
            });
            if conflict
                || matches.iter().any(|other| {
                    other.mapping_id != m.mapping_id
                        && other.system == m.system
                        && other.system_version == m.system_version
                })
                || decisions.iter().any(|d| {
                    d["kind"] == "classification"
                        && d["action"] == "remove"
                        && d["topic_id"] == m.public_id.to_string()
                })
            {
                complete = false;
                continue;
            }
            seen.insert(m.topic_id);
            ids.push(m.topic_id);
            mappings.push(m.mapping_id);
            labels.push(label);
        }
    }
    if !ids.is_empty() {
        result.classifications += sqlx::query(
            "INSERT INTO achievement_classifications(achievement_id,topic_id,mapping_id,mapping_version,source_label)
             SELECT $1,topic,mapping,$2,label FROM unnest($3::bigint[],$4::bigint[],$5::text[]) u(topic,mapping,label)
             ON CONFLICT (achievement_id,topic_id) DO NOTHING")
            .bind(link.achievement_id).bind(&link.mapping_version).bind(ids).bind(mappings).bind(labels)
            .execute(&mut **tx).await?.rows_affected();
    }
    if !complete {
        result.review(
            link.source,
            Some(link.target),
            "classification_unmapped",
            "classification_unmapped",
        );
    }
    Ok(())
}

pub async fn save(
    tx: &mut PgTx<'_>,
    source: Uuid,
    cleaned: &Cleaned,
    raw: &SourceRecord,
) -> Result<Relations, sqlx::Error> {
    save_with_ctx(tx, source, cleaned, raw, None, false).await
}

pub(crate) async fn save_with_ctx(
    tx: &mut PgTx<'_>,
    source: Uuid,
    cleaned: &Cleaned,
    raw: &SourceRecord,
    verified: Option<VerifiedLink<'_>>,
    is_new_achievement: bool,
) -> sqlx::Result<Relations> {
    let ctx = RelationContext {
        batch: verified.map(|v| v.batch),
        new: verified.is_some() && is_new_achievement,
    };
    let mut result = Relations::default();
    let (kind, key) = match (raw.kind, cleaned) {
        (AchievementType::Paper, Cleaned::Paper(p)) => ("paper", &p.source_record_key),
        (AchievementType::Project, Cleaned::Project(p)) => ("project", &p.source_record_key),
        (AchievementType::Patent, Cleaned::Patent(p)) => ("patent", &p.source_record_key),
        (AchievementType::Award, Cleaned::Award(a)) => ("award", &a.source_record_key),
        _ => {
            result.review(source, None, "identifier_conflict", "source_not_current");
            return Ok(result);
        }
    };
    // Lock the parent before inspecting the non-unique organization rows.
    // The caller has already serialized version creation for this source.
    let link: Option<Link> = if let Some(v) = verified {
        let meta = &v.batch.meta;
        Some(Link {
            source,
            source_id: meta.source_id,
            registered: meta.registration.source_code.clone(),
            content_version: v.content_version,
            achievement_id: v.work,
            target: v.target,
            mapping_version: meta.mapping_version.clone(),
            started_at: meta.started_at,
        })
    } else {
        sqlx::query_as(
        "SELECT r.public_id AS source,r.source_id,d.source_code AS registered,
            r.content_version,r.achievement_id,a.public_id AS target,t.mapping_version,t.started_at
         FROM source_records r JOIN achievements a ON a.id=r.achievement_id
         JOIN collection_tasks t ON t.id=r.task_id AND t.source_id=r.source_id AND t.data_scope=r.data_scope
         JOIN data_sources d ON d.id=r.source_id AND d.status='enabled'
         WHERE r.public_id=$1 AND r.quality_status='normalized' AND r.source_record_key=$2
           AND r.data_scope=$3 AND a.data_scope=r.data_scope AND a.type=$4
           AND a.publication_status IN ('published','pending_review')
           AND NOT EXISTS (SELECT 1 FROM source_records n WHERE n.source_id=r.source_id
               AND n.source_record_key=r.source_record_key AND n.content_version>r.content_version)
         FOR UPDATE OF a,r")
        .bind(source).bind(key).bind(scope_name(raw.data_scope)).bind(kind)
        .fetch_optional(&mut **tx).await?
    };
    let Some(link) = link else {
        result.review(source, None, "identifier_conflict", "source_not_current");
        return Ok(result);
    };
    let rows = organizations(cleaned, raw);
    let topics = topic_values(cleaned, raw).unwrap_or_else(|| {
        result.review(
            source,
            Some(link.target),
            "classification_unmapped",
            "classification_unmapped",
        );
        &[]
    });
    if rows.is_empty() && topics.is_empty() {
        return Ok(result);
    }
    // A removed relation leaves no row to lock. Consult only completed
    // decisions for this achievement, matching the affected role or topic.
    let decisions: Vec<Value> = if ctx.new {
        vec![]
    } else {
        sqlx::query_scalar(
            "SELECT COALESCE(decision_payload->'governance_proposal',proposal)
         FROM review_cases WHERE target_type='achievement' AND target_public_id=$1
           AND status='resolved' AND decision='correct'
           AND COALESCE(decision_payload->'governance_proposal',proposal) IS NOT NULL",
        )
        .bind(link.target)
        .fetch_all(&mut **tx)
        .await?
    };
    save_organizations(tx, &link, raw, rows, &decisions, &mut result, &ctx).await?;
    if !topics.is_empty() {
        classify(tx, &link, topics, &decisions, &mut result, &ctx).await?;
    }
    Ok(result)
}

#[cfg(test)]
#[path = "affiliations_tests.rs"]
mod tests;
