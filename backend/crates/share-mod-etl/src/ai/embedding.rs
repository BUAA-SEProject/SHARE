use super::{budget, setting};
use crate::scholar_tx::{Result, db, invalid};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::Mutex;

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
        let Some(key) = self.key.as_ref() else {
            return Ok(None);
        };
        // 同轮多个署名桶共享成果。按 ID 顺序加锁，后到者读取已提交的缓存。
        let mut ids: Vec<_> = works.keys().copied().collect();
        ids.sort_unstable();
        let locks: Vec<_> = {
            let mut map = self.locks.lock().await;
            ids.iter()
                .map(|&id| map.entry(id).or_default().clone())
                .collect()
        };
        let mut guards = Vec::with_capacity(locks.len());
        for lock in locks {
            guards.push(lock.lock_owned().await);
        }

        let cached:Vec<(i64,String,Vec<f32>)>=sqlx::query_as("SELECT entity_id,content_hash::text,vector FROM semantic_embeddings
            WHERE entity_kind='achievement' AND entity_id=ANY($1) AND model_name=$2 AND dimensions=$3")
            .bind(&ids).bind(&self.model).bind(self.dimensions).fetch_all(pool).await.map_err(db)?;
        let hashes: HashMap<_, _> = works
            .iter()
            .map(|(&id, text)| (id, share_storage::sha256_hex(text.as_bytes())))
            .collect();
        let mut result: HashMap<_, _> = cached
            .into_iter()
            .filter(|(id, h, _)| hashes[id] == *h)
            .map(|(id, _, v)| (id, v))
            .collect();
        let missing: Vec<_> = ids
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
        for batch in chunks(&by_hash) {
            let input: Vec<_> = batch.iter().map(|(_, group)| &works[&group[0]]).collect();
            let body =
                json!({"model":self.model,"dimensions":self.dimensions,"input":input}).to_string();
            let (v, _) =
                budget::request(pool, "embedding", &self.model, url.clone(), key, body, 0).await?;
            let bad = || invalid("向量接口返回的顺序或维度无效");
            let rows = v["data"]
                .as_array()
                .filter(|a| a.len() == batch.len())
                .ok_or_else(bad)?;
            let mut batch_ids = Vec::new();
            for (pos, row) in rows.iter().enumerate() {
                let idx = row["index"].as_u64().unwrap_or(pos as u64) as usize;
                let (_, group) = batch.get(idx).ok_or_else(bad)?;
                let vector: Vec<f32> =
                    serde_json::from_value(row["embedding"].clone()).map_err(|_| bad())?;
                if vector.len() != self.dimensions as usize
                    || !vector.iter().all(|x| x.is_finite())
                {
                    return Err(bad());
                }
                for &id in group {
                    if result.contains_key(&id) {
                        return Err(bad());
                    }
                    result.insert(id, vector.clone());
                    batch_ids.push(id);
                }
            }
            let mut query = sqlx::QueryBuilder::new(
                "INSERT INTO semantic_embeddings(entity_kind,entity_id,model_name,dimensions,content_hash,vector) ",
            );
            query.push_values(batch_ids, |mut row, id| {
                row.push("'achievement'")
                    .push_bind(id)
                    .push_bind(&self.model)
                    .push_bind(self.dimensions)
                    .push_bind(&hashes[&id])
                    .push_bind(&result[&id]);
            });
            query.push(" ON CONFLICT(entity_kind,entity_id,model_name,dimensions)
              DO UPDATE SET content_hash=excluded.content_hash,vector=excluded.vector,updated_at=now()")
                .build().execute(pool).await.map_err(db)?;
        }
        Ok(Some(result))
    }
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
