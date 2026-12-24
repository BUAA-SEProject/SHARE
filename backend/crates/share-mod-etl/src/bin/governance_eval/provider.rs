use super::*;
use share_mod_etl::evaluation::*;
use std::{env, path::Path, sync::Mutex, time::Duration};
use url::Url;

fn setting(a: &str, b: &str) -> Option<String> {
    [a, b]
        .iter()
        .filter_map(|k| env::var(k).ok())
        .map(|s| s.trim().to_string())
        .find(|s| !s.is_empty())
}
struct Endpoint {
    url: Url,
    key: String,
    model: String,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Cache {
    model: String,
    dimensions: usize,
    vectors: HashMap<String, Vec<f32>>,
}
pub struct Client {
    http: reqwest::Client,
    llm: Endpoint,
    embedding: Endpoint,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    cache: tokio::sync::Mutex<Cache>,
}
#[derive(Clone, Default)]
pub struct Meter {
    pub prompt: i64,
    pub hit: i64,
    pub out: i64,
    pub off: i64,
    pub peak: i64,
    pub calls: usize,
}
pub fn cny(v: i64) -> f64 {
    v as f64 / 100_000_000.
}
impl Meter {
    pub fn json(&self) -> Value {
        json!({
            "calls": self.calls,
            "prompt_tokens": self.prompt,
            "cached_tokens": self.hit,
            "completion_tokens": self.out,
            "cost_offpeak_cny": cny(self.off),
            "cost_peak_cny": cny(self.peak),
        })
    }
    pub fn add(&mut self, m: &Self) {
        self.prompt += m.prompt;
        self.hit += m.hit;
        self.out += m.out;
        self.off += m.off;
        self.peak += m.peak;
        self.calls += m.calls;
    }
}
pub struct Reply {
    pub answer: Answer,
    pub latency: u128,
    pub usage: Meter,
}
pub fn answer(a: &Answer) -> Value {
    json!({"choice":a.choice,"confidence":a.confidence,"reason":a.reason,"model":a.model})
}
pub struct Call {
    pub block: String,
    pub kind: String,
    pub subject: i64,
    pub system: String,
    pub data: Value,
    pub a: Reply,
}
impl Call {
    pub fn json(&self) -> Value {
        json!({
            "block_id": self.block,
            "call_kind": self.kind,
            "subject_id": self.subject,
            "system": self.system,
            "user_json": self.data,
            "variant_a_answer": answer(&self.a.answer),
            "variant_a_latency_ms": self.a.latency,
            "variant_a_usage": self.a.usage.json(),
        })
    }
}
impl Client {
    pub fn load(path: &Path) -> Result<Self> {
        let base = setting("EMBEDDING_API_URL", "EMBEDDING_API_BASE")
            .unwrap_or_else(|| "https://dashscope.aliyuncs.com/compatible-mode/v1".into());
        completion_url(&base).ok_or("向量地址无效")?;
        let mut url = Url::parse(&base)?;
        let p = url.path().trim_end_matches('/');
        if !p.ends_with("/embeddings") {
            url.set_path(&format!("{p}/embeddings"));
        }
        let embedding = Endpoint {
            url,
            key: setting("EMBEDDING_API_KEY", "EMBEDDING_API_KEY").ok_or("缺少向量密钥")?,
            model: setting("EMBEDDING_MODEL", "EMBEDDING_MODEL")
                .unwrap_or_else(|| "qwen3.7-text-embedding".into()),
        };
        let dimensions = env::var("EMBEDDING_DIMENSIONS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(512);
        let llm = Endpoint {
            url: completion_url(
                &setting("AI_API_URL", "LLM_API_BASE")
                    .unwrap_or_else(|| "https://api.deepseek.com".into()),
            )
            .ok_or("模型地址无效")?,
            key: setting("AI_API_KEY", "LLM_API_KEY").ok_or("缺少模型密钥")?,
            model: setting("AI_API_MODEL", "LLM_MODEL").unwrap_or_else(|| "deepseek-chat".into()),
        };
        let mut cache = Cache {
            model: embedding.model.clone(),
            dimensions,
            vectors: HashMap::new(),
        };
        if path.try_exists()? {
            let old: Cache = serde_json::from_slice(&std::fs::read(path)?)?;
            if old.model == cache.model && old.dimensions == dimensions {
                cache = old;
                cache
                    .vectors
                    .retain(|_, v| v.len() == dimensions && v.iter().all(|x| x.is_finite()));
            }
        }
        Ok(Self {
            llm,
            embedding,
            locks: Mutex::default(),
            cache: cache.into(),
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(90))
                .build()?,
        })
    }
    pub async fn save(&self, path: &Path) -> Result<()> {
        let cache = self.cache.lock().await;
        std::fs::write(path, serde_json::to_vec(&*cache)?)?;
        Ok(())
    }
    async fn post(&self, e: &Endpoint, kind: &str, body: Value) -> Result<(Value, Meter)> {
        let body = body.to_string();
        for i in 0..4 {
            let response = self
                .http
                .post(e.url.clone())
                .bearer_auth(&e.key)
                .header("Content-Type", "application/json")
                .body(body.clone())
                .send()
                .await
                .map_err(|_| "模型请求失败")?;
            let status = response.status();
            if should_retry_status(status) && i < 3 {
                tokio::time::sleep(Duration::from_secs(1 << i)).await;
                continue;
            }
            if !status.is_success() {
                return Err(format!("模型接口 HTTP {status}").into());
            }
            let v: Value =
                serde_json::from_slice(&response.bytes().await.map_err(|_| "模型响应读取失败")?)?;
            let u = Usage::parse(kind, &v["usage"]).ok_or("模型缺少用量")?;
            let cost = |peak| usage_cost_nano(kind, &e.model, u, peak);
            return Ok((
                v,
                Meter {
                    prompt: u.prompt.into(),
                    hit: u.cached_prompt.into(),
                    out: u.completion.into(),
                    off: cost(false),
                    peak: cost(true),
                    calls: 1,
                },
            ));
        }
        unreachable!()
    }
    pub async fn complete(&self, system: &str, data: &Value, opts: &LlmOptions) -> Result<Reply> {
        let start = Instant::now();
        let mut body = json!({
            "model": self.llm.model,
            "temperature": 0.1,
            "max_tokens": opts.max_tokens,
            "response_format": {"type":"json_object"},
            "messages": [{"role":"system",
            "content": system},{"role":"user",
            "content": data.to_string()}],
        });
        if opts.thinking_disabled {
            body["thinking"] = json!({"type":"disabled"})
        } else {
            body["reasoning_effort"] = json!(opts.reasoning_effort)
        }
        let (v, usage) = self.post(&self.llm, "llm", body).await?;
        let finish = v["choices"][0]["finish_reason"].as_str().unwrap_or("");
        let raw_content = v["choices"][0]["message"]["content"].as_str().unwrap_or("");
        let mut answer: Answer = match parse_content(raw_content)
            .and_then(|a| serde_json::from_value(a).ok())
        {
            Some(a) => a,
            None => {
                let preview: String = raw_content.chars().take(160).collect();
                eprintln!(
                    "[WARN] 模型响应解析失败 finish={finish} out_tokens={} preview={preview:?}",
                    usage.out
                );
                Answer {
                    choice: 0,
                    confidence: 0.0,
                    reason: format!("parse_failed(finish={finish})"),
                    ..Default::default()
                }
            }
        };
        if !(0.0..=1.).contains(&answer.confidence) {
            answer.confidence = answer.confidence.clamp(0.0, 1.0);
        }
        answer.model = Some(self.llm.model.clone());
        answer.prompt_tokens = usage.prompt as i32;
        answer.completion_tokens = usage.out as i32;
        Ok(Reply {
            answer,
            usage,
            latency: start.elapsed().as_millis(),
        })
    }
}
#[derive(Default)]
pub struct Log {
    context: (String, i64),
    pub calls: Vec<Call>,
    pub embedding: Meter,
    pub embed_ms: u128,
    pub misses: usize,
}
pub struct Offline {
    pub client: Arc<Client>,
    pub block: String,
    pub log: Mutex<Log>,
}
#[async_trait::async_trait]
impl Models for Offline {
    type Error = Error;
    fn context(&self, kind: &str, id: i64) {
        self.log.lock().unwrap().context = (kind.into(), id)
    }
    async fn judge(&self, system: &str, data: Value, opts: &LlmOptions) -> Result<Answer> {
        let a = self.client.complete(system, &data, opts).await?;
        let answer = a.answer.clone();
        let mut log = self.log.lock().unwrap();
        let (kind, subject) = log.context.clone();
        log.calls.push(Call {
            block: self.block.clone(),
            kind,
            subject,
            system: system.into(),
            data,
            a,
        });
        Ok(answer)
    }
    async fn embed(&self, texts: &HashMap<i64, String>) -> Result<Vectors> {
        let start = Instant::now();
        let hashes: BTreeMap<_, _> = texts
            .iter()
            .map(|(&id, t)| (id, share_storage::sha256_hex(t.as_bytes())))
            .collect();
        // 哈希按固定顺序加锁，只有相同文本需要等待同一个请求。
        let locks: Vec<_> = {
            let mut map = self.client.locks.lock().unwrap();
            hashes
                .values()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|h| map.entry(h.clone()).or_default().clone())
                .collect()
        };
        let mut guards = Vec::new();
        for lock in locks {
            guards.push(lock.lock_owned().await);
        }
        let cache = self.client.cache.lock().await;
        let dimensions = cache.dimensions;
        let mut seen = BTreeSet::new();
        let missing: Vec<_> = hashes
            .iter()
            .filter(|(_, h)| !cache.vectors.contains_key(*h) && seen.insert(*h))
            .map(|(&id, _)| id)
            .collect();
        drop(cache);
        for batch in chunks(&missing) {
            let input: Vec<_> = batch.iter().map(|i| &texts[i]).collect();
            let (v, m) = self
                .client
                .post(
                    &self.client.embedding,
                    "embedding",
                    json!({"input":input,"model":self.client.embedding.model,"dimensions":dimensions}),
                )
                .await?;
            self.log.lock().unwrap().embedding.add(&m);
            let rows = v["data"]
                .as_array()
                .filter(|r| r.len() == batch.len())
                .ok_or("向量数量不符")?;
            let mut cache = self.client.cache.lock().await;
            for (i, row) in rows.iter().enumerate() {
                let id = batch
                    .get(row["index"].as_u64().unwrap_or(i as u64) as usize)
                    .ok_or("向量序号错误")?;
                let vec: Vec<f32> = serde_json::from_value(row["embedding"].clone())?;
                if vec.len() != cache.dimensions
                    || !vec.iter().all(|x| x.is_finite())
                    || cache.vectors.contains_key(&hashes[id])
                {
                    return Err("向量无效".into());
                }
                cache.vectors.insert(hashes[id].clone(), vec);
            }
        }
        let cache = self.client.cache.lock().await;
        let vectors = hashes
            .iter()
            .map(|(&id, h)| (id, cache.vectors[h].clone()))
            .collect();
        let mut log = self.log.lock().unwrap();
        log.embed_ms = start.elapsed().as_millis();
        log.misses = missing.len();
        Ok(vectors)
    }
}
