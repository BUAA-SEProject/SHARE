//! 只预取本批共用的登记信息和字典。成果、署名、学者及其版本留在记录保存点内。
use super::*;
use crate::{details, registration::Registration, source::PreparedSource};
use share_domain::AuditResult;
use std::collections::{HashMap, HashSet};

#[derive(FromRow)]
pub(crate) struct Metadata {
    pub source_id: i64,
    #[sqlx(flatten)]
    pub registration: Registration,
    pub mapping_version: String,
    pub started_at: Option<DateTime<Utc>>,
    pub trusted: bool,
}

#[derive(FromRow)]
pub(crate) struct SourceBatchMeta {
    pub task_id: i64,
    pub data_scope: String,
    pub use_basis: String,
    pub allowed_types: Vec<String>,
}

#[derive(FromRow)]
struct PreloadMetaRow {
    #[sqlx(flatten)]
    meta: Metadata,
    #[sqlx(flatten)]
    source: SourceBatchMeta,
}

pub(crate) struct PendingAudit {
    pub target_public_id: Uuid,
    pub before_version: Option<i64>,
    pub after_version: i64,
    pub request_id: String,
    pub details: Value,
}

#[derive(Clone)]
pub(crate) struct CachedScholar {
    pub id: i64,
    pub public_id: Option<Uuid>,
    pub version: i64,
    pub name: String,
    pub publication_status: String,
    pub orcid: Option<String>,
}

#[derive(Clone, Copy)]
pub(crate) enum CachedKey {
    Linked(i64),
    Blocked,
}

#[derive(Default)]
pub(crate) struct BatchScholarCache {
    pub scholars: HashMap<i64, CachedScholar>,
    pub keys: HashMap<String, CachedKey>,
    pub orcids: HashMap<String, i64>,
}

impl Metadata {
    pub fn trusts(&self, raw: &SourceRecord) -> bool {
        self.trusted
            && match self.registration.acquisition_method.as_str() {
                "api" => self.registration.adapter() == raw.source,
                "html" => self.registration.source_code == raw.source,
                _ => true,
            }
    }
}

// 来源记录和批次查询共用同一套预览、文件和模拟数据规则。
pub(crate) const SOURCE_COLUMNS: &str = "
    d.id AS source_id,d.source_code,d.name,d.acquisition_method,d.entrypoints,d.allowed_hosts,
    t.mapping_version,t.started_at,
    t.preview_id IS NULL AND CASE d.acquisition_method
        WHEN 'api' THEN true
        WHEN 'html' THEN true
        WHEN 'file' THEN COALESCE(CASE WHEN t.data_scope='simulated'
            THEN btrim(t.scope_params->>'dataset_name')<>''
            ELSE (d.source_code='real_seed_487' AND t.scope_params->>'dataset_name'='real-seed-487-v1')
            OR t.scope_params->>'dataset_name' IN ('normalized-records.jsonl',
            'docs/dev/evidence/data-source-tests/2026-10-24/normalized-records.jsonl')
            END,false)
        ELSE false END AS trusted";

pub(crate) struct BatchContext {
    pub meta: Metadata,
    pub source: SourceBatchMeta,
    pub org_cache: HashMap<String, (i64, Uuid)>,
    pub(super) topic_cache: TopicCache,
    pub existing_source_keys: HashSet<String>,
    pub existing_dois: HashSet<String>,
    pub existing_primaries: HashSet<(String, String)>,
    pub scholar_cache: BatchScholarCache,
    pub pending_audits: Vec<PendingAudit>,
}

impl BatchContext {
    pub(crate) async fn preload(
        tx: &mut PgTx<'_>,
        task_id: i64,
        envelopes: &[(PreparedSource, String)],
    ) -> sqlx::Result<Self> {
        // 整批一次性获取来源级事务咨询锁，避免 200 条记录逐条重复查任务表并加锁。
        let row: PreloadMetaRow = sqlx::query_as(&format!(
            "SELECT {SOURCE_COLUMNS}, t.id AS task_id, t.data_scope, d.use_basis, d.allowed_types,
                    pg_advisory_xact_lock(hashtextextended('share-mod-etl:source:'||d.id::text,0))
             FROM collection_tasks t JOIN data_sources d ON d.id=t.source_id
             WHERE t.id=$1 AND t.status='running' AND d.status='enabled'"
        ))
        .bind(task_id)
        .fetch_one(&mut **tx)
        .await?;
        let meta = row.meta;
        let source_meta = row.source;
        let mut keys = HashSet::new();
        let mut triples = HashSet::new();
        let mut source_keys = HashSet::new();
        let mut dois = HashSet::new();
        let mut primaries: HashSet<(String, String)> = HashSet::new();
        let mut author_keys: HashSet<String> = HashSet::new();
        let mut author_orcids: HashSet<String> = HashSet::new();
        for (source, _) in envelopes {
            source_keys.insert(source.db_key(&meta.registration.source_code));
            let Some(cleaned) = source.cleaned() else {
                continue;
            };
            let draft = details::project(cleaned);
            if let Some(doi) = draft.doi {
                dois.insert(doi);
            }
            if let Some(primary) = draft.primary {
                primaries.insert((draft.kind.to_owned(), primary));
            }
            let raw = source
                .raw_record()
                .map_err(|_| sqlx::Error::RowNotFound)?
                .ok_or(sqlx::Error::RowNotFound)?;
            let mut collect = |key: &str| {
                let key = external_key("org", &meta.registration.source_code, &raw, key);
                if valid_org_key(&key) {
                    keys.insert(key);
                }
            };
            if let Cleaned::Paper(p) = cleaned {
                for author in &p.authors {
                    if let Some(akey) = author.source_author_key.as_deref()
                        && !crate::contributor::ambiguous(&author.normalized_name)
                    {
                        author_keys.insert(external_key(
                            "author",
                            &meta.registration.source_code,
                            &raw,
                            akey,
                        ));
                        if let Some(orcid) = author
                            .orcid
                            .as_deref()
                            .and_then(crate::paper::normalize_orcid)
                        {
                            author_orcids.insert(orcid);
                        }
                    }
                    for item in &author.institutions {
                        for key in item.source_id.iter().chain(&item.ror) {
                            collect(key);
                        }
                    }
                }
            } else {
                for key in organizations(cleaned, &raw).iter().filter_map(|o| o.key) {
                    collect(key);
                }
            }
            if meta.started_at.is_some() {
                triples.extend(
                    topic_values(cleaned, &raw)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(topic_key),
                );
            }
        }
        let mut org_cache = HashMap::new();
        if !keys.is_empty() {
            let rows: Vec<(String, i64, Uuid)> = sqlx::query_as(
                "SELECT m.external_org_key,o.id,o.public_id FROM organization_source_mappings m
                 JOIN organizations o ON o.id=m.organization_id
                 WHERE m.source_id=$1 AND m.external_org_key=ANY($2) AND m.confirmed AND o.status='active'
                 FOR SHARE OF m,o")
                .bind(meta.source_id).bind(keys.into_iter().collect::<Vec<_>>())
                .fetch_all(&mut **tx).await?;
            org_cache.extend(rows.into_iter().map(|(k, id, uuid)| (k, (id, uuid))));
        }
        let topic_cache = load_topics(tx, meta.started_at, triples).await?;
        let existing_source_keys: HashSet<String> = if source_keys.is_empty() {
            HashSet::new()
        } else {
            sqlx::query_scalar(
                "SELECT DISTINCT source_record_key FROM source_records
                 WHERE source_id=$1 AND source_record_key=ANY($2)",
            )
            .bind(meta.source_id)
            .bind(source_keys.into_iter().collect::<Vec<_>>())
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect()
        };
        let existing_dois: HashSet<String> = if dois.is_empty() {
            HashSet::new()
        } else {
            sqlx::query_scalar(
                "SELECT doi FROM achievements
                 WHERE data_scope=$1 AND doi=ANY($2)
                   AND publication_status IN ('pending_review','published','hidden')",
            )
            .bind(&source_meta.data_scope)
            .bind(dois.into_iter().collect::<Vec<_>>())
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect()
        };
        let existing_primaries: HashSet<(String, String)> = if primaries.is_empty() {
            HashSet::new()
        } else {
            let (types, ids): (Vec<_>, Vec<_>) = primaries.into_iter().unzip();
            sqlx::query_as(
                "SELECT a.type,a.primary_identifier FROM unnest($2::text[],$3::text[]) u(t,p)
                 JOIN achievements a ON a.data_scope=$1 AND a.type=u.t AND a.primary_identifier=u.p
                 WHERE a.publication_status IN ('pending_review','published','hidden')",
            )
            .bind(&source_meta.data_scope)
            .bind(types)
            .bind(ids)
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect()
        };
        #[derive(FromRow)]
        struct PreloadedScholarRow {
            id: i64,
            public_id: Uuid,
            version: i64,
            name: String,
            publication_status: String,
            orcid: Option<String>,
            same_scope: bool,
        }
        // 整批一次性按 scholars.id 升序预锁并加载全部已有作者映射与 ORCID 学者：
        // 将 200 篇 × 2 次逐篇查询压为 2 次批量查询，并彻底消除与并行 AI 治理的学者乱序死锁。
        let mut scholar_cache = BatchScholarCache::default();
        if !author_keys.is_empty() || !author_orcids.is_empty() {
            let ak_vec: Vec<String> = author_keys.into_iter().collect();
            let ao_vec: Vec<String> = author_orcids.into_iter().collect();
            let locked_scholars: Vec<PreloadedScholarRow> = sqlx::query_as(
                "WITH target_ids AS (
                    SELECT scholar_id AS id FROM scholar_source_mappings
                    WHERE source_id=$1 AND external_author_key=ANY($2)
                    UNION
                    SELECT id FROM scholars
                    WHERE data_scope=$3 AND orcid=ANY($4)
                 )
                 SELECT s.id, s.public_id, s.version, s.name, s.publication_status, s.orcid,
                        s.data_scope=$3 AS same_scope
                 FROM scholars s JOIN target_ids t ON t.id=s.id
                 ORDER BY s.id FOR NO KEY UPDATE OF s",
            )
            .bind(meta.source_id)
            .bind(&ak_vec)
            .bind(&source_meta.data_scope)
            .bind(&ao_vec)
            .fetch_all(&mut **tx)
            .await?;
            for row in locked_scholars {
                if row.same_scope
                    && let Some(ref o) = row.orcid
                {
                    scholar_cache.orcids.insert(o.clone(), row.id);
                }
                scholar_cache.scholars.insert(
                    row.id,
                    CachedScholar {
                        id: row.id,
                        public_id: Some(row.public_id),
                        version: row.version,
                        name: row.name,
                        publication_status: row.publication_status,
                        orcid: row.orcid,
                    },
                );
            }
            if !ak_vec.is_empty() {
                let locked_mappings: Vec<(String, i64, bool)> = sqlx::query_as(
                    "SELECT m.external_author_key, m.scholar_id,
                            m.status='active' AND s.data_scope=$3
                            AND s.publication_status IN ('candidate','published') AS usable
                     FROM scholar_source_mappings m JOIN scholars s ON s.id=m.scholar_id
                     WHERE m.source_id=$1 AND m.external_author_key=ANY($2)
                     ORDER BY m.scholar_id, m.external_author_key FOR NO KEY UPDATE OF m",
                )
                .bind(meta.source_id)
                .bind(&ak_vec)
                .bind(&source_meta.data_scope)
                .fetch_all(&mut **tx)
                .await?;
                for (ext_key, scholar_id, usable) in locked_mappings {
                    scholar_cache.keys.insert(
                        ext_key,
                        if usable {
                            CachedKey::Linked(scholar_id)
                        } else {
                            CachedKey::Blocked
                        },
                    );
                }
            }
        }
        Ok(Self {
            meta,
            source: source_meta,
            org_cache,
            topic_cache,
            existing_source_keys,
            existing_dois,
            existing_primaries,
            scholar_cache,
            pending_audits: Vec::with_capacity(envelopes.len()),
        })
    }

    pub(crate) async fn flush_audits(&mut self, tx: &mut PgTx<'_>) -> sqlx::Result<()> {
        if self.pending_audits.is_empty() {
            return Ok(());
        }
        let audits = std::mem::take(&mut self.pending_audits);
        // 1. 批量维护 O(1) 字段归属表，供同源重入时快速判断字段归属而无需扫描 audit_logs。
        let mut latest_owners: HashMap<(Uuid, String), (Uuid, i64)> = HashMap::new();
        let mut created_count = 0usize;
        let mut updated_count = 0usize;
        let mut duplicate_risk_count = 0usize;
        let first_req_id = audits[0].request_id.clone();
        for a in &audits {
            if a.before_version.is_some() {
                updated_count += 1;
            } else {
                created_count += 1;
            }
            if a.details.get("duplicate_risk").and_then(Value::as_bool) == Some(true) {
                duplicate_risk_count += 1;
            }
            if let Some(source_id) = a
                .details
                .get("source_record_id")
                .and_then(Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
                && let Some(fields) = a.details.get("fields").and_then(Value::as_array)
            {
                for field in fields.iter().filter_map(Value::as_str) {
                    let key = (a.target_public_id, field.to_string());
                    match latest_owners.get_mut(&key) {
                        Some(entry) if a.after_version >= entry.1 => {
                            *entry = (source_id, a.after_version);
                        }
                        None => {
                            latest_owners.insert(key, (source_id, a.after_version));
                        }
                        _ => {}
                    }
                }
            }
        }
        if !latest_owners.is_empty() {
            let mut ach_ids = Vec::with_capacity(latest_owners.len());
            let mut field_names = Vec::with_capacity(latest_owners.len());
            let mut src_ids = Vec::with_capacity(latest_owners.len());
            let mut versions = Vec::with_capacity(latest_owners.len());
            for ((ach_id, field), (src_id, ver)) in latest_owners {
                ach_ids.push(ach_id);
                field_names.push(field);
                src_ids.push(src_id);
                versions.push(ver);
            }
            sqlx::query(
                "INSERT INTO achievement_field_owners (
                    achievement_public_id, field_name, source_record_public_id, after_version
                 )
                 SELECT u.ach_id, u.field_name, u.src_id, u.ver
                 FROM unnest($1::uuid[], $2::text[], $3::uuid[], $4::bigint[])
                      AS u(ach_id, field_name, src_id, ver)
                 ON CONFLICT (achievement_public_id, field_name) DO UPDATE
                 SET source_record_public_id = EXCLUDED.source_record_public_id,
                     after_version = EXCLUDED.after_version,
                     updated_at = now()
                 WHERE EXCLUDED.after_version >= achievement_field_owners.after_version",
            )
            .bind(ach_ids)
            .bind(field_names)
            .bind(src_ids)
            .bind(versions)
            .execute(&mut **tx)
            .await?;
        }
        // 2. 按批写 1 条成果入库汇总审计（DI26/AC31），避免 100 万数据集产 100 万条重复审计行。
        let summary = serde_json::json!({
            "actor": "source_worker",
            "record_count": audits.len(),
            "created_count": created_count,
            "updated_count": updated_count,
            "duplicate_risk_count": duplicate_risk_count,
            "rule_version": "sp02-v1",
        });
        sqlx::query(
            "INSERT INTO audit_logs (
                actor_kind, actor_account_id, operator_id, operation_id,
                target_kind, target_public_id, result, before_version, after_version,
                reason, request_id, details
             )
             VALUES ('system', NULL, NULL, 'process_batch',
                     'achievement_batch', NULL, $1, NULL, NULL,
                     'batch_summary', $2, $3)",
        )
        .bind(AuditResult::Succeeded.as_str())
        .bind(first_req_id)
        .bind(summary)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}

pub(super) type TopicKey = (String, String, String);
pub(super) type TopicCache = HashMap<TopicKey, Vec<PreloadedTopic>>;

pub(super) fn topic_key(v: &Value) -> Option<TopicKey> {
    classification_attributes(v).map(|(s, v, c, _)| (s.into(), v.into(), c.into()))
}

#[derive(FromRow)]
struct TopicRow {
    source_system: String,
    source_version: String,
    source_code: String,
    #[sqlx(flatten)]
    topic: PreloadedTopic,
}

pub(super) async fn load_topics(
    tx: &mut PgTx<'_>,
    started: Option<DateTime<Utc>>,
    triples: HashSet<TopicKey>,
) -> sqlx::Result<TopicCache> {
    let mut cache = TopicCache::new();
    let Some(started) = started.filter(|_| !triples.is_empty()) else {
        return Ok(cache);
    };
    let (mut systems, mut versions, mut codes) = (vec![], vec![], vec![]);
    for (s, v, c) in triples {
        systems.push(s);
        versions.push(v);
        codes.push(c);
    }
    let rows: Vec<TopicRow> = sqlx::query_as(
        "SELECT m.source_system,m.source_version,m.source_code,m.id AS mapping_id,
                t.id AS topic_id,t.public_id,t.system,t.system_version
         FROM unnest($1::text[],$2::text[],$3::text[]) k(source_system,source_version,source_code)
         JOIN classification_mappings m USING(source_system,source_version,source_code)
         JOIN topics t ON t.id=m.target_topic_id
         WHERE t.active AND t.system_version=m.target_system_version
           AND m.approved_at <= $4 AND ((m.status='approved' AND m.retired_at IS NULL)
             OR (m.status='retired' AND m.retired_at > $4))
         FOR SHARE OF m,t",
    )
    .bind(systems)
    .bind(versions)
    .bind(codes)
    .bind(started)
    .fetch_all(&mut **tx)
    .await?;
    for r in rows {
        cache
            .entry((r.source_system, r.source_version, r.source_code))
            .or_default()
            .push(r.topic);
    }
    Ok(cache)
}
