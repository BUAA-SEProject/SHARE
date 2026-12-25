//! DI10 / SP02. Resolve source bylines without inferring identity from names.
use crate::{
    affiliations::{BatchContext, Metadata, SOURCE_COLUMNS, confirmed_org},
    envelope::SourceRecord,
    evidence::scope_name,
    normalize::normalize,
    paper::Institution,
    source::Cleaned,
};
use serde_json::{Value, json};
use share_core::tx_handoffs::AutoReviewCaseInput;
use share_domain::{AchievementType, DataScope, ScholarId};
use share_storage::{PgTx, sha256_hex};
use std::collections::{BTreeSet, HashMap, HashSet};
#[path = "contributor_identities.rs"]
mod identities;
use identities::{Identities, Identity};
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
struct SourceRow {
    content_version: i32,
    achievement_id: Option<i64>,
    #[sqlx(flatten)]
    meta: Metadata,
}

struct Source {
    public_id: Uuid,
    source_id: i64,
    content_version: i32,
    registered: String,
    trusted: bool,
    data_scope: String,
    achievement_id: Option<i64>,
}

impl Source {
    fn new(
        public_id: Uuid,
        content_version: i32,
        achievement_id: Option<i64>,
        meta: &Metadata,
        raw: &SourceRecord,
    ) -> Self {
        Self {
            public_id,
            source_id: meta.source_id,
            content_version,
            registered: meta.registration.source_code.clone(),
            trusted: meta.trusts(raw),
            data_scope: scope_name(raw.data_scope).into(),
            achievement_id,
        }
    }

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
    let record: SourceRow = sqlx::query_as(&format!(
        "SELECT r.content_version,r.achievement_id,{SOURCE_COLUMNS}
         FROM source_records r JOIN data_sources d ON d.id=r.source_id
         JOIN collection_tasks t ON t.id=r.task_id AND t.source_id=r.source_id AND t.data_scope=r.data_scope
         WHERE r.public_id=$1 AND r.source_record_key=$2 AND r.data_scope=$3
           AND r.quality_status='normalized' AND d.status='enabled'
           AND NOT EXISTS (SELECT 1 FROM source_records newer WHERE newer.source_id=r.source_id
                 AND newer.source_record_key=r.source_record_key AND newer.content_version>r.content_version)
         FOR UPDATE OF r"))
        .bind(source).bind(key).bind(scope_name(raw.data_scope))
        .fetch_one(&mut **tx).await?;
    Ok(Source::new(
        source,
        record.content_version,
        record.achievement_id,
        &record.meta,
        raw,
    ))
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
                        key: p
                            .source_author_key
                            .as_deref()
                            .map(|k| external_key("author", &record.registered, raw, k)),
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

fn compatible_owner(status: &str, name: &str, normalized: &str) -> bool {
    if !matches!(status, "candidate" | "published") {
        return false;
    }
    crate::ai::name_key::names_orcid_compatible(name, normalized)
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
    Ok(weak_identities(tx, &record, cleaned, raw).await?.0)
}

pub(crate) async fn mapped_in_batch(
    tx: &mut PgTx<'_>,
    saved: &crate::source::Saved,
    cleaned: &Cleaned,
    raw: &SourceRecord,
    batch: &mut BatchContext,
) -> sqlx::Result<(Vec<i64>, identities::Identities)> {
    let record = Source::new(
        saved.public_id,
        saved.content_version,
        None,
        &batch.meta,
        raw,
    );
    let people = bylines(&record, cleaned, raw).2;
    let mut identities = Identities::load_from_cache(&batch.scholar_cache, &people);
    let mut ids = BTreeSet::new();
    for p in &people {
        if let Identity::Linked(index) = identities.resolve(tx, &record, p, None).await? {
            ids.extend(identities.id(index));
        }
    }
    identities.flush_backfills(tx).await?;
    identities.sync_to_cache(&mut batch.scholar_cache);
    Ok((ids.into_iter().collect(), identities))
}

async fn weak_identities(
    tx: &mut PgTx<'_>,
    record: &Source,
    cleaned: &Cleaned,
    raw: &SourceRecord,
) -> sqlx::Result<(Vec<i64>, Identities)> {
    let people = bylines(record, cleaned, raw).2;
    let mut identities = Identities::load(tx, record, &people).await?;
    let mut ids = BTreeSet::new();
    for p in &people {
        if let Identity::Linked(index) = identities.resolve(tx, record, p, None).await? {
            ids.extend(identities.id(index));
        }
    }
    identities.flush_backfills(tx).await?;
    Ok((ids.into_iter().collect(), identities))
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

struct PaperReviewSignals {
    peers: Ids,
    topics: Ids,
}

async fn load_paper_signals(tx: &mut PgTx<'_>, work: i64) -> sqlx::Result<PaperReviewSignals> {
    let peers: Vec<i64> = sqlx::query_scalar(
        "SELECT s.id FROM contributions c JOIN achievements a ON a.id=c.achievement_id
         JOIN scholars s ON c.scholar_id=s.id AND s.data_scope=a.data_scope AND s.publication_status='published'
         WHERE a.id=$1 AND a.type='paper' AND c.role_code='author' AND c.status='confirmed'",
    )
    .bind(work)
    .fetch_all(&mut **tx)
    .await?;
    let topics: Vec<i64> = sqlx::query_scalar(
        "SELECT t.id FROM achievement_classifications ac
         JOIN topics t ON t.id=ac.topic_id AND t.active AND t.code<>'unclassified'
         WHERE ac.achievement_id=$1",
    )
    .bind(work)
    .fetch_all(&mut **tx)
    .await?;
    Ok(PaperReviewSignals {
        peers: Ids::from_iter(peers),
        topics: Ids::from_iter(topics),
    })
}

// 数学等价加速：SP02 权重 N=0.40 + A<=0.25 + C<=0.20 + T<=0.15，要达到 0.60 阈值必须至少命中机构 A 或合作者 C 之一；
// 先用集合化 matched_ids 过滤候选，再按需聚合 A/C/T，消除 359 位重名学者 × 3 相关子查询的 1.87s 爆炸扫描。
async fn prior_profiles(
    tx: &mut PgTx<'_>,
    work: i64,
    p: &Byline<'_>,
    orgs: &[i64],
    peers: &[i64],
    has_topics: bool,
) -> Result<Vec<Profile>, sqlx::Error> {
    let has_orgs = !orgs.is_empty();
    let has_peers = !peers.is_empty();
    if !has_orgs && !has_peers {
        return Ok(vec![]);
    }
    sqlx::query_as(
        "WITH candidates AS MATERIALIZED (
            SELECT s.id,s.public_id,s.version,s.name,s.data_scope,a.statistical_year
            FROM scholars s JOIN achievements a ON a.id=$1 AND a.data_scope=s.data_scope
            WHERE s.publication_status='published' AND s.normalized_name=$2
              AND NOT EXISTS (SELECT 1 FROM contributions x WHERE x.achievement_id=$1
                  AND x.scholar_id=s.id AND x.status IN ('confirmed','rejected'))
         ), peers_works AS MATERIALIZED (
            SELECT DISTINCT c.achievement_id
            FROM contributions c
            WHERE $6 AND c.scholar_id=ANY($4::bigint[])
              AND c.status='confirmed' AND c.role_code='author' AND c.achievement_id<>$1
         ), matched_ids AS MATERIALIZED (
            SELECT DISTINCT p.id
            FROM candidates p
            JOIN contributions c ON c.scholar_id=p.id AND c.status='confirmed'
            JOIN achievements a ON a.id=c.achievement_id AND a.publication_status='published'
                AND a.data_scope=p.data_scope AND a.id<>$1
            WHERE $5 AND p.statistical_year=a.statistical_year AND c.affiliation_org_id=ANY($3::bigint[])
            UNION
            SELECT DISTINCT p.id
            FROM candidates p
            JOIN contributions c ON c.scholar_id=p.id AND c.status='confirmed'
            JOIN peers_works pw ON pw.achievement_id=c.achievement_id
            JOIN achievements a ON a.id=c.achievement_id AND a.publication_status='published'
                AND a.data_scope=p.data_scope AND a.type='paper'
            WHERE $6
         ), history AS MATERIALIZED (
            SELECT p.id,p.data_scope,c.achievement_id,c.affiliation_org_id,a.type,
                p.statistical_year=a.statistical_year AS contemporaneous
            FROM candidates p JOIN matched_ids m ON m.id=p.id
            JOIN contributions c ON c.scholar_id=p.id AND c.status='confirmed'
            JOIN achievements a ON a.id=c.achievement_id AND a.publication_status='published'
                AND a.data_scope=p.data_scope AND a.id<>$1
         ), affs AS (
            SELECT h.id,array_agg(DISTINCT o.id) AS ids
            FROM history h JOIN organizations o ON h.affiliation_org_id=o.id
            WHERE $5 AND h.contemporaneous AND o.status='active'
            GROUP BY h.id
         ), coauths AS (
            SELECT h.id,array_agg(DISTINCT other.id) AS ids
            FROM history h
            JOIN contributions c ON c.achievement_id=h.achievement_id
              AND c.status='confirmed' AND c.role_code='author'
            JOIN scholars other ON other.id=c.scholar_id AND other.publication_status='published'
              AND other.data_scope=h.data_scope AND other.id<>h.id
            WHERE $6 AND h.type='paper'
            GROUP BY h.id
         ), tops AS (
            SELECT h.id,array_agg(DISTINCT t.id) AS ids
            FROM history h
            JOIN achievement_classifications ac ON ac.achievement_id=h.achievement_id
            JOIN topics t ON t.id=ac.topic_id AND t.active AND t.code<>'unclassified'
            WHERE $7
            GROUP BY h.id
         )
         SELECT p.public_id,p.version,p.name,
            COALESCE(a.ids,'{}'::bigint[]) AS affiliations,
            COALESCE(co.ids,'{}'::bigint[]) AS coauthors,
            COALESCE(tp.ids,'{}'::bigint[]) AS topics
         FROM candidates p JOIN matched_ids m ON m.id=p.id
         LEFT JOIN affs a ON a.id=p.id
         LEFT JOIN coauths co ON co.id=p.id
         LEFT JOIN tops tp ON tp.id=p.id
         ORDER BY p.public_id",
    )
    .bind(work)
    .bind(&p.normalized)
    .bind(orgs)
    .bind(peers)
    .bind(has_orgs)
    .bind(has_peers)
    .bind(has_topics)
    .fetch_all(&mut **tx)
    .await
}

#[allow(clippy::too_many_arguments)]
async fn review(
    tx: &mut PgTx<'_>,
    record: &Source,
    work: i64,
    person: &Byline<'_>,
    orgs: Ids,
    id: Uuid,
    blocked: bool,
    signals_cache: Option<&mut Option<PaperReviewSignals>>,
) -> Result<Option<AutoReviewCaseInput>, sqlx::Error> {
    let mut ranked = Vec::new();
    if !blocked && !ambiguous(&person.normalized) {
        let owned_signals;
        let signals: &PaperReviewSignals = match signals_cache {
            Some(slot) => {
                if slot.is_none() {
                    *slot = Some(load_paper_signals(tx, work).await?);
                }
                slot.as_ref().unwrap()
            }
            None => {
                owned_signals = load_paper_signals(tx, work).await?;
                &owned_signals
            }
        };
        if !orgs.is_empty() || !signals.peers.is_empty() {
            let org_vec: Vec<i64> = orgs.iter().copied().collect();
            let peer_vec: Vec<i64> = signals.peers.iter().copied().collect();
            let profiles = prior_profiles(
                tx,
                work,
                person,
                &org_vec,
                &peer_vec,
                !signals.topics.is_empty(),
            )
            .await?;
            for profile in profiles {
                let score = rank(
                    similarity(&orgs, &Ids::from_iter(profile.affiliations)),
                    similarity(&signals.peers, &Ids::from_iter(profile.coauthors)),
                    similarity(&signals.topics, &Ids::from_iter(profile.topics)),
                );
                if score.score >= 0.60 {
                    ranked.push((
                        score.score,
                        json!({
                            "target_type":"scholar","target_id":profile.public_id,"version":profile.version,
                            "display_name":profile.name,"matched_fields":score.matched,"conflicting_fields":score.conflicts,
                            "evidence":record.evidence(&score.explanation)
                        }),
                    ));
                }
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
    ctx: Option<&BatchContext>,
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
            let key = external_key("org", &record.registered, raw, key);
            let org = match ctx {
                Some(batch) => batch.org_cache.get(&key).map(|v| v.0),
                None => confirmed_org(tx, record.source_id, &key).await?,
            };
            if let Some(id) = org {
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
    id: i64,
    name_orders: Vec<i32>,
    same_source: bool,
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
    old: &mut Prior,
    linked: Option<i64>,
    blocked: bool,
    result: &mut Contributions,
) -> sqlx::Result<bool> {
    let observed = old.evidence.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|v| v["source_record_id"] == json!(record.public_id))
    });
    if !observed {
        let agrees = !blocked
            && match linked {
                Some(id) => old.scholar_id == Some(id),
                None => old.status == "unresolved" && old.source_author_key == p.key,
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
                None,
            )
            .await?;
            result.reviews.extend(case);
            return Ok(false);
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
            (old.version, old.evidence) = sqlx::query_as(
                "UPDATE contributions SET evidence=evidence||$1::jsonb,version=version+1,updated_at=now()
                 WHERE public_id=$2 AND version=$3 RETURNING version,evidence")
                .bind(record.evidence("source_worker / SP02 补充署名来源"))
                .bind(old.public_id).bind(old.version).fetch_one(&mut **tx).await?;
        }
    }
    Ok(old.status == "confirmed" && linked.is_some() && old.scholar_id == linked)
}

// 姓名比较仍由 PostgreSQL 执行。前一署名补充证据后，后续匹配使用更新后的版本。
async fn prior(
    tx: &mut PgTx<'_>,
    work: i64,
    role: &str,
    people: &[Byline<'_>],
    record: &Source,
) -> sqlx::Result<Vec<Prior>> {
    let (names, orders): (Vec<_>, Vec<_>) = people.iter().map(|p| (p.name, p.order)).unzip();
    sqlx::query_as(
        "SELECT c.id,c.public_id,c.status,c.scholar_id,c.source_author_key,c.version,c.evidence,
            ARRAY(SELECT ord FROM unnest($3::text[],$4::integer[]) u(name,ord)
                WHERE lower(btrim(c.raw_name))=lower(btrim(name))
                  AND (c.author_order=ord OR c.author_order IS NULL OR c.status='rejected')) AS name_orders,
            EXISTS(SELECT 1 FROM source_records r WHERE r.achievement_id=$1 AND r.source_id=$5
                   AND c.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))) AS same_source
         FROM contributions c WHERE c.achievement_id=$1 AND c.role_code=$2 FOR UPDATE OF c")
        .bind(work).bind(role).bind(names).bind(orders).bind(record.source_id)
        .fetch_all(&mut **tx).await
}

fn best_prior<'a>(rows: &'a mut [Prior], p: &Byline<'_>) -> Option<&'a mut Prior> {
    rows.iter_mut()
        .filter(|c| {
            c.name_orders.contains(&p.order)
                || (p.key.is_some()
                    && c.source_author_key == p.key
                    && (c.status == "rejected" || c.version > 1 || c.same_source))
        })
        .max_by_key(|c| (c.status == "rejected", c.version, std::cmp::Reverse(c.id)))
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
    save_with_ctx(tx, source, cleaned, raw, None, None, false, None).await
}

struct Credit<'a> {
    person: Byline<'a>,
    identity: Identity,
    affiliation: Option<&'a str>,
    org: Option<i64>,
    orgs: Ids,
}

async fn insert_credits(
    tx: &mut PgTx<'_>,
    work: i64,
    role: &str,
    record: &Source,
    raw: &SourceRecord,
    identities: &Identities,
    credits: &[Credit<'_>],
) -> sqlx::Result<Vec<Uuid>> {
    if credits.is_empty() {
        return Ok(vec![]);
    }
    let mut scholars = vec![];
    let mut names = vec![];
    let mut keys = vec![];
    let mut orders = vec![];
    let mut orgs = vec![];
    let mut affiliations = vec![];
    let mut evidence = vec![];
    for c in credits {
        let (scholar, reason) = match c.identity {
            Identity::Linked(i) => (
                Some(identities.id(i).ok_or(sqlx::Error::RowNotFound)?),
                "source_worker / SP02 来源内稳定作者标识已确认",
            ),
            _ => (None, "source_worker / DI10 待复核署名"),
        };
        let mut signals = record.evidence(reason);
        merge_author_signals(
            &mut signals,
            c.person.orcid.as_deref(),
            &raw.source,
            &c.orgs,
        );
        scholars.push(scholar);
        names.push(c.person.name);
        keys.push(c.person.key.as_deref());
        orders.push(c.person.order);
        orgs.push(c.org);
        affiliations.push(c.affiliation);
        evidence.push(signals);
    }
    let ids = sqlx::query_scalar(
        "WITH saved AS (
             INSERT INTO contributions(achievement_id,scholar_id,raw_name,source_author_key,role_code,author_order,
                affiliation_org_id,raw_affiliation,status,evidence)
             SELECT $1,scholar,name,key,$2,ord,org,affiliation,
                CASE WHEN scholar IS NULL THEN 'unresolved' ELSE 'confirmed' END,signals
             FROM unnest($3::bigint[],$4::text[],$5::text[],$6::integer[],$7::bigint[],$8::text[],$9::jsonb[])
                  u(scholar,name,key,ord,org,affiliation,signals)
             ORDER BY ord RETURNING public_id,author_order
         ) SELECT public_id FROM saved ORDER BY author_order")
        .bind(work).bind(role).bind(scholars).bind(names).bind(keys).bind(orders)
        .bind(orgs).bind(affiliations).bind(evidence).fetch_all(&mut **tx).await?;
    if ids.len() != credits.len() {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(ids)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn save_with_ctx(
    tx: &mut PgTx<'_>,
    source: Uuid,
    cleaned: &Cleaned,
    raw: &SourceRecord,
    work_link: Option<(i64, i32, bool)>,
    mut batch: Option<&mut BatchContext>,
    is_new_achievement: bool,
    loaded: Option<Identities>,
) -> sqlx::Result<Contributions> {
    let record = match (work_link, batch.as_deref()) {
        (Some((work, content_version, _)), Some(b)) => {
            Source::new(source, content_version, Some(work), &b.meta, raw)
        }
        _ => context(tx, source, cleaned, raw).await?,
    };
    let work = record.achievement_id.ok_or(sqlx::Error::RowNotFound)?;
    let (kind, role, people) = bylines(&record, cleaned, raw);
    let published: bool = match work_link {
        Some((_, _, p)) if batch.is_some() => p,
        _ => {
            sqlx::query_scalar(
                "SELECT publication_status='published' FROM achievements
             WHERE id=$1 AND type=$2 AND data_scope=$3
               AND publication_status IN ('pending_review','published') FOR NO KEY UPDATE",
            )
            .bind(work)
            .bind(kind)
            .bind(&record.data_scope)
            .fetch_one(&mut **tx)
            .await?
        }
    };
    let mut result = Contributions::default();
    if people.is_empty() {
        return Ok(result);
    }
    let mut existing = if is_new_achievement {
        vec![]
    } else {
        prior(tx, work, role, &people, &record).await?
    };
    let mut identities = match (loaded, batch.as_deref()) {
        (Some(loaded), _) => loaded,
        (None, Some(b)) => Identities::load_from_cache(&b.scholar_cache, &people),
        (None, None) => Identities::load(tx, &record, &people).await?,
    };
    let mut pending = HashSet::new();
    let mut credits = Vec::new();
    for person in people {
        if let Some(old) = best_prior(&mut existing, &person) {
            if old.status == "rejected" {
                continue;
            }
            let mapped = identities.resolve(tx, &record, &person, None).await?;
            let linked = match mapped {
                Identity::Linked(i) => identities.id(i),
                _ => None,
            };
            let blocked = mapped != Identity::Unknown && linked.is_none();
            if corroborate(tx, &record, &person, old, linked, blocked, &mut result).await?
                && published
                && let Identity::Linked(i) = mapped
            {
                identities.publish(i, true);
            }
            continue;
        }
        // 同一来源键的首次署名已包含本次证据。后续出现仍可补录 ORCID。
        if let Some(key) = &person.key
            && !pending.insert(key.clone())
        {
            identities.resolve(tx, &record, &person, None).await?;
            continue;
        }
        let (affiliation, org, orgs) =
            organizations(tx, &record, raw, person.affiliations, batch.as_deref()).await?;
        let identity = identities
            .resolve(tx, &record, &person, Some(&orgs))
            .await?;
        if published && let Identity::Linked(i) = identity {
            identities.publish(i, false);
        }
        credits.push(Credit {
            person,
            identity,
            affiliation,
            org,
            orgs,
        });
    }
    result.scholars = identities.insert(tx, &record).await?;
    let ids = insert_credits(tx, work, role, &record, raw, &identities, &credits).await?;
    result.contributions = ids.len() as u64;
    result.published = identities.publish_all(tx, &record.data_scope).await?;
    if let Some(b) = batch.as_deref_mut() {
        identities.sync_to_cache(&mut b.scholar_cache);
    }
    let mut paper_signals: Option<PaperReviewSignals> = None;
    for (c, id) in credits.into_iter().zip(ids) {
        if !matches!(c.identity, Identity::Linked(_)) {
            result.reviews.extend(
                review(
                    tx,
                    &record,
                    work,
                    &c.person,
                    c.orgs,
                    id,
                    c.identity == Identity::Blocked,
                    Some(&mut paper_signals),
                )
                .await?,
            );
        }
    }
    if batch.is_none() && (result.contributions > 0 || !result.published.is_empty()) {
        crate::ai::indexer::wake_works(tx, &[work]).await?;
    }
    Ok(result)
}

#[cfg(test)]
#[path = "contributor_tests.rs"]
mod tests;
