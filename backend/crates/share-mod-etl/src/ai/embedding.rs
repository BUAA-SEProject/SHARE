use super::{budget, setting};
use crate::scholar_tx::{Result, db, invalid};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use tokio::sync::{Mutex, Semaphore};

const MAX_EMBED_CONCURRENCY: usize = 6;

pub(crate) struct Provider {
    pub model: String,
    pub dimensions: i32,
    key: Option<String>,
    locks: Mutex<HashMap<i64, Arc<Mutex<()>>>>,
}
impl Provider {
    pub fn load() -> Self {
        Self {
            model: setting("EMBEDDING_MODEL", "EMBEDDING_MODEL")
                .unwrap_or_else(|| "qwen3.7-text-embedding".into()),
            dimensions: std::env::var("EMBEDDING_DIMENSIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|v| *v > 0)
                .unwrap_or(512),
            locks: Mutex::default(),
            key: setting("EMBEDDING_API_KEY", "EMBEDDING_API_KEY"),
        }
    }
    pub fn status(&self) -> Value {
        json!({"configured":self.key.is_some(),"model":self.model,"dimensions":self.dimensions})
    }

    pub(super) async fn vectors(
        &self,
        pool: &PgPool,
        works: &HashMap<i64, String>,
    ) -> Result<Option<HashMap<i64, Vec<f32>>>> {
        let required: HashSet<i64> = works.keys().copied().collect();
        self.vectors_budgeted(pool, works, &required, &[], usize::MAX)
            .await
    }

    /// 优先复用 semantic_embeddings 中已缓存向量（最多 80 篇），对未命中学者按分层采样顺序封顶补算，
    /// 同时保证全部待消歧成果（required_ids）必然获得向量，并按最大 6 并发批次调用向量接口。
    pub(super) async fn vectors_budgeted(
        &self,
        pool: &PgPool,
        works: &HashMap<i64, String>,
        required_ids: &HashSet<i64>,
        scholar_groups: &[Vec<i64>],
        fresh_scholar_cap: usize,
    ) -> Result<Option<HashMap<i64, Vec<f32>>>> {
        let Some(key) = self.key.as_ref() else {
            return Ok(None);
        };
        if works.is_empty() {
            return Ok(Some(HashMap::new()));
        }
        let mut all_ids: Vec<i64> = works.keys().copied().collect();
        all_ids.sort_unstable();
        let hashes: HashMap<i64, String> = works
            .iter()
            .map(|(&id, text)| (id, share_storage::sha256_hex(text.as_bytes())))
            .collect();
        let cached: Vec<(i64, String, Vec<f32>)> = sqlx::query_as(
            "SELECT entity_id,content_hash::text,vector FROM semantic_embeddings
            WHERE entity_kind='achievement' AND entity_id=ANY($1) AND model_name=$2 AND dimensions=$3",
        )
        .bind(&all_ids)
        .bind(&self.model)
        .bind(self.dimensions)
        .fetch_all(pool)
        .await
        .map_err(db)?;
        let mut result: HashMap<i64, Vec<f32>> = cached
            .into_iter()
            .filter(|(id, h, _)| hashes.get(id).is_some_and(|want| want == h))
            .map(|(id, _, v)| (id, v))
            .collect();

        let to_fetch_set = select_missing_to_fetch(
            &all_ids,
            &result,
            required_ids,
            scholar_groups,
            fresh_scholar_cap,
        );
        if to_fetch_set.is_empty() {
            return Ok(Some(result));
        }

        // 仅对确实需要远端补算的成果按 ID 升序加锁，避免缓存命中项参与锁竞争，并在释放后清理空闲锁。
        let mut fetch_ids: Vec<i64> = to_fetch_set.into_iter().collect();
        fetch_ids.sort_unstable();
        let locks: Vec<_> = {
            let mut map = self.locks.lock().await;
            if map.len() > 8192 {
                map.retain(|_, v| Arc::strong_count(v) > 1);
            }
            fetch_ids
                .iter()
                .map(|&id| map.entry(id).or_default().clone())
                .collect()
        };
        let mut guards = Vec::with_capacity(locks.len());
        for lock in locks {
            guards.push(lock.lock_owned().await);
        }

        // 锁内二次检查缓存，复用同刻其他并发波次刚落库的向量。
        let rechecked: Vec<(i64, String, Vec<f32>)> = sqlx::query_as(
            "SELECT entity_id,content_hash::text,vector FROM semantic_embeddings
            WHERE entity_kind='achievement' AND entity_id=ANY($1) AND model_name=$2 AND dimensions=$3",
        )
        .bind(&fetch_ids)
        .bind(&self.model)
        .bind(self.dimensions)
        .fetch_all(pool)
        .await
        .map_err(db)?;
        for (id, h, v) in rechecked {
            if hashes.get(&id).is_some_and(|want| want == &h) {
                result.insert(id, v);
            }
        }
        let missing: Vec<i64> = fetch_ids
            .into_iter()
            .filter(|id| !result.contains_key(id))
            .collect();
        if missing.is_empty() {
            return Ok(Some(result));
        }

        // 批内按 content_hash 去重，相同文本仅发送一次向量请求，再回填全部对应成果。
        let mut by_hash: Vec<(String, Vec<i64>)> = Vec::new();
        let mut hash_pos: HashMap<String, usize> = HashMap::new();
        for id in missing {
            let h = hashes[&id].clone();
            if let Some(&pos) = hash_pos.get(&h) {
                by_hash[pos].1.push(id);
            } else {
                hash_pos.insert(h.clone(), by_hash.len());
                by_hash.push((h, vec![id]));
            }
        }
        let base = std::env::var("EMBEDDING_API_BASE")
            .unwrap_or_else(|_| "https://dashscope.aliyuncs.com/compatible-mode/v1".into());
        let url = url::Url::parse(&format!("{}/embeddings", base.trim_end_matches('/')))
            .map_err(|_| invalid("向量接口地址无效"))?;
        if super::completion_url(&base).is_none() {
            return Err(invalid("向量接口地址无效"));
        }

        let sem = Arc::new(Semaphore::new(MAX_EMBED_CONCURRENCY));
        let mut jobs = tokio::task::JoinSet::new();
        for batch in chunks(&by_hash) {
            let groups: Vec<(String, Vec<i64>, String)> = batch
                .iter()
                .map(|(h, ids)| (h.clone(), ids.clone(), works[&ids[0]].clone()))
                .collect();
            let pool = pool.clone();
            let model = self.model.clone();
            let dims = self.dimensions;
            let url = url.clone();
            let key = key.clone();
            let sem = sem.clone();
            jobs.spawn(async move {
                let _permit = sem
                    .acquire_owned()
                    .await
                    .map_err(|_| invalid("向量并发槽位中断"))?;
                let input: Vec<&str> = groups.iter().map(|(_, _, t)| t.as_str()).collect();
                let body = json!({"model":model,"dimensions":dims,"input":input}).to_string();
                let (v, _) =
                    budget::request(&pool, "embedding", &model, url, &key, body, 0).await?;
                let bad = || invalid("向量接口返回的顺序或维度无效");
                let rows = v["data"]
                    .as_array()
                    .filter(|a| a.len() == groups.len())
                    .ok_or_else(bad)?;
                let mut parsed: Vec<(i64, String, Vec<f32>)> = Vec::new();
                let mut seen = HashSet::new();
                for (pos, row) in rows.iter().enumerate() {
                    let idx = row["index"].as_u64().unwrap_or(pos as u64) as usize;
                    let (hash, group, _) = groups.get(idx).ok_or_else(bad)?;
                    let vector: Vec<f32> =
                        serde_json::from_value(row["embedding"].clone()).map_err(|_| bad())?;
                    if vector.len() != dims as usize || !vector.iter().all(|x| x.is_finite()) {
                        return Err(bad());
                    }
                    for &id in group {
                        if !seen.insert(id) {
                            return Err(bad());
                        }
                        parsed.push((id, hash.clone(), vector.clone()));
                    }
                }
                let mut query = sqlx::QueryBuilder::new(
                    "INSERT INTO semantic_embeddings(entity_kind,entity_id,model_name,dimensions,content_hash,vector) ",
                );
                query.push_values(&parsed, |mut row, (id, hash, vec)| {
                    row.push("'achievement'")
                        .push_bind(*id)
                        .push_bind(&model)
                        .push_bind(dims)
                        .push_bind(hash)
                        .push_bind(vec);
                });
                query
                    .push(
                        " ON CONFLICT(entity_kind,entity_id,model_name,dimensions)
              DO UPDATE SET content_hash=excluded.content_hash,vector=excluded.vector,updated_at=now()",
                    )
                    .build()
                    .execute(&pool)
                    .await
                    .map_err(db)?;
                Ok::<_, share_core::AppError>(parsed)
            });
        }
        while let Some(res) = jobs.join_next().await {
            let chunk_rows = res.map_err(|_| invalid("向量任务异常终止"))??;
            for (id, _, vec) in chunk_rows {
                result.insert(id, vec);
            }
        }
        drop(guards);
        Ok(Some(result))
    }
}

pub(crate) fn select_missing_to_fetch(
    all_ids: &[i64],
    cached: &HashMap<i64, Vec<f32>>,
    required_ids: &HashSet<i64>,
    scholar_groups: &[Vec<i64>],
    fresh_scholar_cap: usize,
) -> HashSet<i64> {
    let mut selected = HashSet::new();
    for &id in all_ids {
        if required_ids.contains(&id) && !cached.contains_key(&id) {
            selected.insert(id);
        }
    }
    if fresh_scholar_cap == 0 {
        return selected;
    }
    for group in scholar_groups {
        let mut covered = group
            .iter()
            .filter(|id| cached.contains_key(id) || selected.contains(id))
            .count();
        if covered >= fresh_scholar_cap {
            continue;
        }
        for &id in group {
            if covered >= fresh_scholar_cap {
                break;
            }
            if !cached.contains_key(&id) && selected.insert(id) {
                covered += 1;
            }
        }
    }
    selected
}

pub fn chunks<T>(values: &[T]) -> std::slice::Chunks<'_, T> {
    values.chunks(20)
}
pub(super) fn cosine(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.len() != b.len() {
        return None;
    }
    let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f32>();
    let norm = (dot(a, a) * dot(b, b)).sqrt();
    (norm > 0.).then(|| (dot(a, b) / norm).clamp(-1., 1.))
}
pub(super) fn mean(ids: &[i64], cache: &HashMap<i64, Vec<f32>>) -> Vec<f32> {
    let mut result = vec![];
    for v in ids.iter().filter_map(|id| cache.get(id)) {
        if result.is_empty() {
            result.resize(v.len(), 0.);
        }
        for (x, y) in result.iter_mut().zip(v) {
            *x += y / ids.len() as f32;
        }
    }
    result
}
