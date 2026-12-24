//! 只预取本批共用的登记信息和字典。成果、署名、学者及其版本留在记录保存点内。
use super::*;
use crate::{registration::Registration, source::PreparedSource};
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
    pub org_cache: HashMap<String, (i64, Uuid)>,
    pub(super) topic_cache: TopicCache,
}

impl BatchContext {
    pub(crate) async fn preload(
        tx: &mut PgTx<'_>,
        task_id: i64,
        envelopes: &[(PreparedSource, String)],
    ) -> sqlx::Result<Self> {
        let meta: Metadata = sqlx::query_as(&format!(
            "SELECT {SOURCE_COLUMNS} FROM collection_tasks t JOIN data_sources d ON d.id=t.source_id
             WHERE t.id=$1 AND d.status='enabled'"))
        .bind(task_id)
        .fetch_one(&mut **tx)
        .await?;
        let mut keys = HashSet::new();
        let mut triples = HashSet::new();
        for (source, _) in envelopes {
            let Some(cleaned) = source.cleaned() else {
                continue;
            };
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
                for item in p.authors.iter().flat_map(|p| &p.institutions) {
                    for key in item.source_id.iter().chain(&item.ror) {
                        collect(key);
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
        Ok(Self {
            meta,
            org_cache,
            topic_cache,
        })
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
