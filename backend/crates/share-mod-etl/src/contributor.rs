//! DI10 / SP02. Resolve source bylines without inferring identity from names.
use crate::{
    affiliations::confirmed_org, envelope::SourceRecord, evidence::scope_name,
    normalize::normalize, paper::Institution, source::Cleaned,
};
use serde_json::{Value, json};
use share_core::tx_handoffs::AutoReviewCaseInput;
use share_domain::{AchievementType, DataScope, ScholarId};
use share_storage::{PgTx, sha256_hex};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Default)]
pub struct Contributions {
    pub contributions: u64,
    pub scholars: u64,
    pub published: Vec<(ScholarId, i64)>,
    pub reviews: Vec<AutoReviewCaseInput>,
}

// DB keys are unique per registered source. Bundles may contain multiple
// origins, and a benchmark may intentionally mirror real identifiers.
pub(crate) fn external_key(
    namespace: &str,
    registered: &str,
    raw: &SourceRecord,
    key: &str,
) -> String {
    scoped_external_key(namespace, registered, &raw.source, raw.data_scope, key)
}

pub fn scoped_external_key(
    namespace: &str,
    registered: &str,
    source: &str,
    scope: DataScope,
    key: &str,
) -> String {
    if registered == source
        && scope == DataScope::Real
        && key.chars().count() <= 240
        && !key.starts_with("~etl:")
    {
        return key.into();
    }
    let identity = serde_json::to_vec(&(source, scope, key)).expect("source identity");
    format!("~etl:{namespace}:{}", sha256_hex(&identity))
}

#[derive(sqlx::FromRow)]
struct Source {
    public_id: Uuid,
    source_id: i64,
    content_version: i32,
    #[sqlx(flatten)]
    registration: crate::registration::Registration,
    trusted: bool,
    data_scope: String,
    achievement_id: Option<i64>,
}

impl Source {
    fn evidence(&self, description: &str) -> Value {
        json!([{"kind":"source_record","source_record_id":self.public_id,
            "source_version":self.content_version,"explanation":description}])
    }
}

// This is also used before a weak work match, when achievement_id is still null.
async fn context(
    tx: &mut PgTx<'_>,
    source: Uuid,
    cleaned: &Cleaned,
    raw: &SourceRecord,
) -> Result<Source, sqlx::Error> {
    let key = match (cleaned, raw.kind) {
        (Cleaned::Paper(v), AchievementType::Paper) => &v.source_record_key,
        (Cleaned::Patent(v), AchievementType::Patent) => &v.source_record_key,
        (Cleaned::Project(v), AchievementType::Project) => &v.source_record_key,
        (Cleaned::Award(v), AchievementType::Award) => &v.source_record_key,
        _ => return Err(sqlx::Error::RowNotFound),
    };
    let mut record: Source = sqlx::query_as(
        "SELECT r.public_id,r.source_id,r.content_version,d.source_code,d.name,d.acquisition_method,d.entrypoints,d.allowed_hosts,r.data_scope,r.achievement_id,
            t.preview_id IS NULL AND CASE d.acquisition_method
                WHEN 'api' THEN true
                WHEN 'html' THEN d.source_code=$4
                WHEN 'file' THEN COALESCE(CASE WHEN r.data_scope='simulated'
                    THEN btrim(t.scope_params->>'dataset_name')<>''
                    ELSE (d.source_code='real_seed_487' AND t.scope_params->>'dataset_name'='real-seed-487-v1')
                    OR t.scope_params->>'dataset_name' IN ('normalized-records.jsonl',
                    'docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl')
                    END,false)
                ELSE false END AS trusted
         FROM source_records r JOIN data_sources d ON d.id=r.source_id
         JOIN collection_tasks t ON t.id=r.task_id AND t.source_id=r.source_id AND t.data_scope=r.data_scope
         WHERE r.public_id=$1 AND r.source_record_key=$2 AND r.data_scope=$3
           AND r.quality_status='normalized' AND d.status='enabled'
           AND NOT EXISTS (SELECT 1 FROM source_records newer WHERE newer.source_id=r.source_id
                 AND newer.source_record_key=r.source_record_key AND newer.content_version>r.content_version)
         FOR UPDATE OF r")
        .bind(source).bind(key).bind(scope_name(raw.data_scope)).bind(&raw.source)
        .fetch_one(&mut **tx).await?;
    if record.registration.acquisition_method == "api" {
        record.trusted &= record.registration.adapter() == raw.source;
    }
    Ok(record)
}

struct Byline<'a> {
    name: &'a str,
    normalized: String,
    key: Option<String>,
    stable: bool,
    orcid: Option<String>,
    order: i32,
    affiliations: &'a [Institution],
}

fn bylines<'a>(
    record: &Source,
    cleaned: &'a Cleaned,
    raw: &SourceRecord,
) -> (&'static str, &'static str, Vec<Byline<'a>>) {
    let (kind, role, names) = match cleaned {
        Cleaned::Paper(v) => {
            return (
                "paper",
                "author",
                v.authors
                    .iter()
                    .map(|p| Byline {
                        name: &p.raw_name,
                        normalized: p.normalized_name.clone(),
                        key: p.source_author_key.as_deref().map(|k| {
                            external_key("author", &record.registration.source_code, raw, k)
                        }),
                        stable: raw.source != "openalex"
                            || p.source_author_key.as_deref().is_some_and(|key| {
                                key.strip_prefix("https://openalex.org/A")
                                    .is_some_and(|id| {
                                        !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
                                    })
                            }),
                        orcid: p.orcid.as_deref().and_then(crate::paper::normalize_orcid),
                        order: p.order as i32,
                        affiliations: &p.institutions,
                    })
                    .collect(),
            );
        }
        Cleaned::Patent(v) => ("patent", "inventor", &v.inventors),
        Cleaned::Project(v) => {
            let role = if matches!(
                raw.source.as_str(),
                "nju_projects" | "ahpu_projects" | "openalex_awards"
            ) || (matches!(raw.source.as_str(), "nsf" | "nih")
                && !raw.fields.contains_key("persons")
                && !raw.source_fields.contains_key("persons"))
            {
                "principal_investigator"
            } else {
                "participant"
            };
            ("project", role, &v.investigators)
        }
        Cleaned::Award(v) => ("award", "recipient", &v.recipients),
    };
    (
        kind,
        role,
        names
            .iter()
            .enumerate()
            .map(|(i, n)| Byline {
                name: n,
                normalized: caseless::default_case_fold_str(&normalize(n)),
                key: None,
                stable: false,
                orcid: None,
                order: i as i32 + 1,
                affiliations: &[],
            })
            .collect(),
    )
}

pub(crate) fn ambiguous(name: &str) -> bool {
    name.is_empty()
        || name.chars().count() > 200
        || name.ends_with(char::is_numeric)
        || name.contains(['@', '；', ';', '|', '\n'])
        || [
            "大学",
            "研究所",
            "研究院",
            "学院",
            "公司",
            "实验室",
            "university",
            "institute",
            "laboratory",
            "hospital",
            "college",
        ]
        .iter()
        .any(|word| name.contains(word))
}

#[derive(sqlx::FromRow)]
struct Mapping {
    id: i64,
    version: i64,
    orcid: Option<String>,
    usable: bool,
    published: bool,
}

enum Identity {
    Linked {
        id: i64,
        version: i64,
        created: bool,
        published: bool,
    },
    Unknown,
    Blocked,
}

fn compatible_owner(status: &str, name: &str, normalized: &str) -> bool {
    if !matches!(status, "candidate" | "published") {
        return false;
    }
    let folded = caseless::default_case_fold_str(&normalize(name));
    let separator = |c: char| !c.is_alphanumeric();
    crate::ai::name_match(&folded, normalized).is_some()
        || folded
            .split(separator)
            .any(|part| !part.is_empty() && normalized.split(separator).any(|other| other == part))
}

#[derive(sqlx::FromRow)]
struct OrcidOwner {
    id: i64,
    version: i64,
    name: String,
    normalized_name: String,
    publication_status: String,
}

async fn excluded(
    tx: &mut PgTx<'_>,
    id: i64,
    record: &Source,
    p: &Byline<'_>,
    orgs: &Ids,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM disambiguation_exclusions e
         WHERE e.primary_scholar_id=$1 AND (
           (e.pair_kind='contribution_link' AND lower(btrim(e.raw_name))=lower(btrim($2))
             AND (e.organization_id IS NULL OR e.organization_id=ANY($3)))
           OR EXISTS(SELECT FROM contributions c WHERE c.id=e.contribution_id
             AND (c.source_author_key=$4 OR (c.achievement_id=$5 AND c.author_order=$6
               AND lower(btrim(c.raw_name))=lower(btrim($2)))))))",
    )
    .bind(id)
    .bind(p.name)
    .bind(orgs.iter().copied().collect::<Vec<_>>())
    .bind(&p.key)
    .bind(record.achievement_id)
    .bind(p.order)
    .fetch_one(&mut **tx)
    .await
}

// Mapping rows are retained after rejection or reassignment. Never treat
// these tombstones (or a hidden or out-of-scope person) as a missing key.
async fn identity(
    tx: &mut PgTx<'_>,
    record: &Source,
    p: &Byline<'_>,
    create_orgs: Option<&Ids>,
) -> Result<Identity, sqlx::Error> {
    let Some(key) = &p.key else {
        return Ok(Identity::Unknown);
    };
    if ambiguous(&p.normalized) {
        return Ok(Identity::Unknown);
    }
    let mapped:Option<Mapping>=sqlx::query_as(
        "SELECT s.id,s.version,s.orcid,s.publication_status='published' AS published,m.status='active' AND s.data_scope=$3
                AND s.publication_status IN ('candidate','published') AS usable
         FROM scholar_source_mappings m JOIN scholars s ON s.id=m.scholar_id
         WHERE m.source_id=$1 AND m.external_author_key=$2 FOR NO KEY UPDATE OF m,s")
        .bind(record.source_id).bind(key).bind(&record.data_scope).fetch_optional(&mut **tx).await?;
    let mut orcid = p.orcid.as_deref();
    if let Some(mut m) = mapped {
        if !m.usable || m.orcid.as_deref().zip(orcid).is_some_and(|(a, b)| a != b) {
            return Ok(Identity::Blocked);
        }
        if m.orcid.is_none()
            && let Some(value) = orcid
        {
            let owner: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM scholars WHERE data_scope=$1 AND orcid=$2 LIMIT 1",
            )
            .bind(&record.data_scope)
            .bind(value)
            .fetch_optional(&mut **tx)
            .await?;
            if owner.is_none() {
                m.version = sqlx::query_scalar(
                    "UPDATE scholars SET orcid=$2,version=version+1,updated_at=now()
                     WHERE id=$1 AND orcid IS NULL RETURNING version",
                )
                .bind(m.id)
                .bind(value)
                .fetch_one(&mut **tx)
                .await?;
            }
        }
        return Ok(Identity::Linked {
            id: m.id,
            version: m.version,
            created: false,
            published: m.published,
        });
    }
    let Some(orgs) = create_orgs.filter(|_| record.trusted && p.stable) else {
        return Ok(Identity::Unknown);
    };
    let mut reuse = None;
    if let Some(value) = orcid {
        let owner: Option<OrcidOwner> = sqlx::query_as(
            "SELECT id,version,name,normalized_name,publication_status FROM scholars
             WHERE data_scope=$1 AND orcid=$2 FOR NO KEY UPDATE",
        )
        .bind(&record.data_scope)
        .bind(value)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(s) = owner {
            orcid = None;
            if (compatible_owner(&s.publication_status, &s.name, &p.normalized)
                || compatible_owner(&s.publication_status, &s.normalized_name, &p.normalized))
                && !excluded(tx, s.id, record, p, orgs).await?
            {
                reuse = Some(s);
            }
        }
    }
    let (id, version, created, published) = if let Some(s) = reuse {
        (s.id, s.version, false, s.publication_status == "published")
    } else {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO scholars(name,normalized_name,orcid,data_scope) VALUES($1,$2,$3,$4) RETURNING id",
        )
        .bind(p.name).bind(&p.normalized).bind(orcid).bind(&record.data_scope)
        .fetch_one(&mut **tx).await?;
        (id, 1, true, false)
    };
    // The source transaction is serialized by source_store. A conflicting
    // insert by a governance transaction must roll back this new candidate.
    sqlx::query(
        "INSERT INTO scholar_source_mappings(source_id,external_author_key,scholar_id,origin_scholar_id,evidence)
                VALUES($1,$2,$3,$3,$4)",
    )
    .bind(record.source_id)
    .bind(key)
    .bind(id)
    .bind(record.evidence("source_worker / SP02 来源内作者标识"))
    .execute(&mut **tx)
    .await?;
    Ok(Identity::Linked {
        id,
        version,
        created,
        published,
    })
}

/// Only existing, eligible mappings count as reliable author overlap in SP02 §3.1.
pub(crate) async fn mapped_authors(
    tx: &mut PgTx<'_>,
    source: Uuid,
    cleaned: &Cleaned,
    raw: &SourceRecord,
) -> Result<Vec<i64>, sqlx::Error> {
    if !matches!(cleaned, Cleaned::Paper(_)) {
        return Ok(Vec::new());
    }
    let record = context(tx, source, cleaned, raw).await?;
    let mut ids = BTreeSet::new();
    for p in bylines(&record, cleaned, raw).2 {
        if let Identity::Linked { id, .. } = identity(tx, &record, &p, None).await? {
            ids.insert(id);
        }
    }
    Ok(ids.into_iter().collect())
}

type Ids = BTreeSet<i64>;
fn similarity(left: &Ids, right: &Ids) -> Option<f64> {
    if left.is_empty() || right.is_empty() {
        return None;
    }
    let common = left.intersection(right).count();
    Some(common as f64 / (left.len() + right.len() - common) as f64)
}

struct Score {
    score: f64,
    matched: Vec<&'static str>,
    conflicts: Vec<&'static str>,
    explanation: String,
}

// Candidates are blocked by exact normalized name (N=1). The three other
// weights are fixed even when either side of a comparison is missing.
fn rank(a: Option<f64>, c: Option<f64>, t: Option<f64>) -> Score {
    let mut result = Score {
        score: 0.4,
        matched: vec!["normalized_name"],
        conflicts: vec![],
        explanation: "SP02 N=1".into(),
    };
    for (symbol, field, weight, s) in [
        ("A", "affiliations", 0.25, a),
        ("C", "coauthors", 0.20, c),
        ("T", "topics", 0.15, t),
    ] {
        let value = match s {
            Some(x) => {
                if x > 0.0 {
                    result.matched.push(field)
                } else {
                    result.conflicts.push(field)
                }
                result.score += x * weight;
                format!("{x:.3}")
            }
            None => "缺失".into(),
        };
        result.explanation.push_str(&format!(" {symbol}={value}"));
    }
    result
        .explanation
        .push_str(&format!(" S={:.3}", result.score));
    result
}

#[derive(sqlx::FromRow)]
struct Profile {
    public_id: Uuid,
    version: i64,
    name: String,
    affiliations: Vec<i64>,
    coauthors: Vec<i64>,
    topics: Vec<i64>,
}

async fn prior_profiles(
    tx: &mut PgTx<'_>,
    work: i64,
    p: &Byline<'_>,
) -> Result<Vec<Profile>, sqlx::Error> {
    sqlx::query_as(
        "WITH candidates AS (
            SELECT s.id,s.public_id,s.version,s.name,s.data_scope,a.statistical_year
            FROM scholars s JOIN achievements a ON a.id=$1 AND a.data_scope=s.data_scope
            WHERE s.publication_status='published' AND s.normalized_name=$2
              AND NOT EXISTS (SELECT 1 FROM contributions x WHERE x.achievement_id=a.id
                  AND x.scholar_id=s.id AND x.status IN ('confirmed','rejected'))
         ), history AS (
            SELECT p.id,c.achievement_id,c.affiliation_org_id,a.type,
                p.statistical_year=a.statistical_year AS contemporaneous
            FROM candidates p JOIN contributions c ON c.scholar_id=p.id AND c.status='confirmed'
            JOIN achievements a ON a.id=c.achievement_id AND a.publication_status='published'
                AND a.data_scope=p.data_scope AND a.id<>$1
         )
         SELECT p.public_id,p.version,p.name,
            ARRAY(SELECT DISTINCT o.id FROM history h JOIN organizations o ON h.affiliation_org_id=o.id
                WHERE h.id=p.id AND h.contemporaneous AND o.status='active') AS affiliations,
            ARRAY(SELECT DISTINCT other.id FROM history h
                JOIN contributions c ON c.achievement_id=h.achievement_id
                  AND c.status='confirmed' AND c.role_code='author'
                JOIN scholars other ON other.id=c.scholar_id AND other.publication_status='published'
                  AND other.data_scope=p.data_scope AND other.id<>p.id
                WHERE h.id=p.id AND h.type='paper') AS coauthors,
            ARRAY(SELECT DISTINCT t.id FROM history h
                JOIN achievement_classifications ac ON ac.achievement_id=h.achievement_id
                JOIN topics t ON t.id=ac.topic_id AND t.active AND t.code<>'unclassified'
                WHERE h.id=p.id) AS topics
         FROM candidates p ORDER BY p.public_id")
        .bind(work).bind(&p.normalized).fetch_all(&mut **tx).await
}

async fn review(
    tx: &mut PgTx<'_>,
    record: &Source,
    work: i64,
    person: &Byline<'_>,
    orgs: Ids,
    id: Uuid,
    blocked: bool,
) -> Result<Option<AutoReviewCaseInput>, sqlx::Error> {
    let profiles = if blocked || ambiguous(&person.normalized) {
        vec![]
    } else {
        prior_profiles(tx, work, person).await?
    };
    let mut ranked = Vec::new();
    if !profiles.is_empty() {
        let peers:Vec<i64>=sqlx::query_scalar(
            "SELECT s.id FROM contributions c JOIN achievements a ON a.id=c.achievement_id
             JOIN scholars s ON c.scholar_id=s.id AND s.data_scope=a.data_scope AND s.publication_status='published'
             WHERE a.id=$1 AND a.type='paper' AND c.role_code='author' AND c.status='confirmed'")
            .bind(work).fetch_all(&mut **tx).await?;
        let topics: Vec<i64> = sqlx::query_scalar(
            "SELECT t.id FROM achievement_classifications ac
             JOIN topics t ON t.id=ac.topic_id AND t.active AND t.code<>'unclassified'
             WHERE ac.achievement_id=$1",
        )
        .bind(work)
        .fetch_all(&mut **tx)
        .await?;
        let peers = Ids::from_iter(peers);
        let topics = Ids::from_iter(topics);
        for profile in profiles {
            let score = rank(
                similarity(&orgs, &Ids::from_iter(profile.affiliations)),
                similarity(&peers, &Ids::from_iter(profile.coauthors)),
                similarity(&topics, &Ids::from_iter(profile.topics)),
            );
            if score.score >= 0.60 {
                ranked.push((score.score,json!({
                    "target_type":"scholar","target_id":profile.public_id,"version":profile.version,
                    "display_name":profile.name,"matched_fields":score.matched,"conflicting_fields":score.conflicts,
                    "evidence":record.evidence(&score.explanation)
                })));
            }
        }
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let severity = match ranked.first() {
        Some((s, _)) if *s >= 0.85 => "S1",
        Some(_) => "S2",
        None if blocked => "S2",
        None => return Ok(None),
    };
    Ok(Some(AutoReviewCaseInput {
        case_type: if blocked {
            "identifier_conflict"
        } else {
            "identity_unknown"
        }
        .into(),
        severity: severity.into(),
        target_type: Some("contribution".into()),
        target_public_id: Some(id),
        source_record_ids: vec![record.public_id],
        quarantine_reason: Some(
            if blocked {
                "author_mapping_conflict"
            } else {
                "unresolved_contributor"
            }
            .into(),
        ),
        candidates: Value::Array(ranked.into_iter().map(|(_, v)| v).collect()),
    }))
}

async fn organizations<'a>(
    tx: &mut PgTx<'_>,
    record: &Source,
    raw: &SourceRecord,
    items: &'a [Institution],
) -> Result<(Option<&'a str>, Option<i64>, Ids), sqlx::Error> {
    let mut orgs = Ids::new();
    let mut first = None;
    let mut linked = None;
    for item in items {
        // Long names remain intact in the private envelope. The organization
        // writer raises their review and does not infer a dictionary match.
        if item.name.chars().count() > 240 {
            continue;
        }
        first.get_or_insert(item.name.as_str());
        for key in item.source_id.iter().chain(&item.ror) {
            let key = external_key("org", &record.registration.source_code, raw, key);
            if let Some(id) = confirmed_org(tx, record.source_id, &key).await? {
                orgs.insert(id);
                linked.get_or_insert((item.name.as_str(), id));
            }
        }
    }
    // No priority among several confirmed affiliations is implied by their
    // order. Preserve the full set for comparison and keep the FK unambiguous.
    Ok(match linked {
        Some((name, id)) if orgs.len() == 1 => (Some(name), Some(id), orgs),
        _ => (first, None, orgs),
    })
}

#[derive(sqlx::FromRow)]
struct Prior {
    public_id: Uuid,
    status: String,
    scholar_id: Option<i64>,
    source_author_key: Option<String>,
    version: i64,
    evidence: Value,
}

// Only append corroborating evidence to our own rows. Human decisions,
// whether positive or negative, keep their original provenance.
async fn corroborate(
    tx: &mut PgTx<'_>,
    record: &Source,
    p: &Byline<'_>,
    old: Prior,
    published: bool,
    result: &mut Contributions,
) -> Result<(), sqlx::Error> {
    if old.status == "rejected" {
        return Ok(());
    }
    let mapped = identity(tx, record, p, None).await?;
    let observed = old.evidence.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|v| v["source_record_id"] == json!(record.public_id))
    });
    if !observed {
        let agrees = match mapped {
            Identity::Linked { id, .. } => old.scholar_id == Some(id),
            Identity::Unknown => old.status == "unresolved" && old.source_author_key == p.key,
            Identity::Blocked => false,
        };
        if !agrees {
            let case = review(
                tx,
                record,
                record.achievement_id.ok_or(sqlx::Error::RowNotFound)?,
                p,
                Ids::new(),
                old.public_id,
                true,
            )
            .await?;
            result.reviews.extend(case);
            return Ok(());
        }
        if let Some(items) = old.evidence.as_array()
            && !items.is_empty()
            && items.len() < 5
            && items.iter().all(|v| {
                v["kind"] == "source_record"
                    && v["explanation"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("source_worker / "))
            })
        {
            sqlx::query("UPDATE contributions SET evidence=evidence||$1::jsonb,version=version+1,updated_at=now()
                        WHERE public_id=$2 AND version=$3 RETURNING id")
                .bind(record.evidence("source_worker / SP02 补充署名来源"))
                .bind(old.public_id).bind(old.version).fetch_one(&mut **tx).await?;
        }
    }
    if published
        && old.status == "confirmed"
        && let Identity::Linked {
            id,
            version,
            published: false,
            ..
        } = mapped
        && old.scholar_id == Some(id)
    {
        publish(tx, id, version, &record.data_scope, result).await?;
    }
    Ok(())
}

// Parent row lock protects absent bylines as well as existing rows. A
// corrected or rejected contribution must never be replaced on reingest.
async fn prior(
    tx: &mut PgTx<'_>,
    work: i64,
    role: &str,
    p: &Byline<'_>,
    record: &Source,
) -> Result<Option<Prior>, sqlx::Error> {
    sqlx::query_as(
        "SELECT public_id,status,scholar_id,source_author_key,version,evidence FROM contributions c
         WHERE achievement_id=$1 AND role_code=$2 AND (
           (lower(btrim(raw_name))=lower(btrim($3)) AND
               (author_order=$4 OR author_order IS NULL OR status='rejected'))
           OR (source_author_key=$5 AND (status='rejected' OR version>1
               OR EXISTS(SELECT 1 FROM source_records r WHERE r.achievement_id=$1 AND r.source_id=$6
                  AND c.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))))))
         ORDER BY (status='rejected') DESC,version DESC,id LIMIT 1 FOR UPDATE")
        .bind(work).bind(role).bind(p.name).bind(p.order).bind(&p.key).bind(record.source_id)
        .fetch_optional(&mut **tx).await
}

async fn publish(
    tx: &mut PgTx<'_>,
    id: i64,
    version: i64,
    scope: &str,
    result: &mut Contributions,
) -> Result<(), sqlx::Error> {
    let (public_id,version):(Uuid,i64)=sqlx::query_as(
        "UPDATE scholars SET publication_status='published',version=version+1,updated_at=now()
         WHERE id=$1 AND version=$2 AND data_scope=$3 AND publication_status IN ('candidate','published')
         RETURNING public_id,version")
        .bind(id).bind(version).bind(scope).fetch_one(&mut **tx).await?;
    result.published.push((ScholarId(public_id), version));
    Ok(())
}

pub fn merge_author_signals(evidence: &mut Value, orcid: Option<&str>, source: &str, orgs: &Ids) {
    if orcid.is_none() && orgs.is_empty() {
        return;
    }
    if evidence.as_array().is_some_and(Vec::is_empty) {
        *evidence = json!([{}]);
    }
    if let Some(value) = orcid {
        evidence[0]["orcid"] = json!(value);
        evidence[0]["orcid_source"] = json!(source);
        evidence[0]["orcid_verified"] = json!(false);
    }
    if !orgs.is_empty() {
        evidence[0]["org_ids"] = json!(orgs.iter().copied().collect::<Vec<i64>>());
    }
}

/// Caller owns the batch transaction, review writer and projection events.
/// Resolve all strong IDs first so a weak byline sees later collaborators too.
pub async fn save(
    tx: &mut PgTx<'_>,
    source: Uuid,
    cleaned: &Cleaned,
    raw: &SourceRecord,
) -> Result<Contributions, sqlx::Error> {
    let record = context(tx, source, cleaned, raw).await?;
    let work = record.achievement_id.ok_or(sqlx::Error::RowNotFound)?;
    let (kind, role, people) = bylines(&record, cleaned, raw);
    let published: bool = sqlx::query_scalar(
        "SELECT publication_status='published' FROM achievements
         WHERE id=$1 AND type=$2 AND data_scope=$3
           AND publication_status IN ('pending_review','published') FOR UPDATE",
    )
    .bind(work)
    .bind(kind)
    .bind(&record.data_scope)
    .fetch_one(&mut **tx)
    .await?;
    let mut result = Contributions::default();
    let mut unresolved = vec![];
    for person in people {
        if let Some(old) = prior(tx, work, role, &person, &record).await? {
            corroborate(tx, &record, &person, old, published, &mut result).await?;
            continue;
        }
        let (affiliation, org, orgs) = organizations(tx, &record, raw, person.affiliations).await?;
        let mapped = identity(tx, &record, &person, Some(&orgs)).await?;
        let (scholar, status, reason) = match mapped {
            Identity::Linked { id, created, .. } => {
                result.scholars += u64::from(created);
                (
                    Some(id),
                    "confirmed",
                    "source_worker / SP02 来源内稳定作者标识已确认",
                )
            }
            _ => (None, "unresolved", "source_worker / DI10 待复核署名"),
        };
        let mut evidence = record.evidence(reason);
        merge_author_signals(&mut evidence, person.orcid.as_deref(), &raw.source, &orgs);
        let public_id:Uuid=sqlx::query_scalar(
            "INSERT INTO contributions(achievement_id,scholar_id,raw_name,source_author_key,role_code,author_order,
                affiliation_org_id,raw_affiliation,status,evidence)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING public_id")
            .bind(work).bind(scholar).bind(person.name).bind(&person.key).bind(role).bind(person.order)
            .bind(org).bind(affiliation).bind(status).bind(evidence)
            .fetch_one(&mut **tx).await?;
        result.contributions += 1;
        if let Identity::Linked { id, version, .. } = mapped {
            if published {
                publish(tx, id, version, &record.data_scope, &mut result).await?;
            }
        } else {
            unresolved.push((person, orgs, public_id, matches!(mapped, Identity::Blocked)));
        }
    }
    for (person, orgs, id, blocked) in unresolved {
        result
            .reviews
            .extend(review(tx, &record, work, &person, orgs, id, blocked).await?);
    }
    if result.contributions > 0 || !result.published.is_empty() {
        crate::ai::indexer::wake_works(tx, &[work]).await?;
    }
    Ok(result)
}

#[cfg(test)]
#[path = "contributor_tests.rs"]
mod tests;
