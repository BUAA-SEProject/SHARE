//! 策略行充当跨供应商的短事务互斥锁。网络请求不占用数据库连接。
use crate::scholar_tx::{Result, db, invalid};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;

#[derive(sqlx::FromRow, Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    pub auto_enabled: bool,
    pub auto_link_min_confidence: f32,
    pub auto_merge_min_confidence: f32,
    pub daily_token_limit: i64,
    pub daily_cost_limit_fen: i32,
    pub max_concurrency: i32,
}
impl Policy {
    pub async fn read(pool: &PgPool) -> Result<Self> {
        sqlx::query_as("SELECT * FROM ai_governance_policy WHERE id=1")
            .fetch_one(pool)
            .await
            .map_err(db)
    }
    pub async fn save(&self, pool: &PgPool) -> Result<()> {
        if !(0.0..=1.0).contains(&self.auto_link_min_confidence)
            || !(0.0..=1.0).contains(&self.auto_merge_min_confidence)
            || self.daily_token_limit < 0
            || self.daily_cost_limit_fen < 0
            || self.max_concurrency < 1
        {
            return Err(invalid(
                "置信度须在 0 到 1 之间，预算不能为负，并发数须为正数",
            ));
        }
        sqlx::query("UPDATE ai_governance_policy SET auto_enabled=$1,auto_link_min_confidence=$2,
          auto_merge_min_confidence=$3,daily_token_limit=$4,daily_cost_limit_fen=$5,max_concurrency=$6,updated_at=now() WHERE id=1")
            .bind(self.auto_enabled).bind(self.auto_link_min_confidence).bind(self.auto_merge_min_confidence)
            .bind(self.daily_token_limit).bind(self.daily_cost_limit_fen).bind(self.max_concurrency)
            .execute(pool).await.map_err(db)?;
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Usage {
    pub prompt: i32,
    pub completion: i32,
}
impl Usage {
    fn parse(kind: &str, v: &Value) -> Option<Self> {
        let read = |k: &str| i32::try_from(v[k].as_u64()?).ok();
        if kind == "embedding" {
            Some(Self {
                prompt: read("total_tokens")?,
                completion: 0,
            })
        } else {
            Some(Self {
                prompt: read("prompt_tokens")?,
                completion: read("completion_tokens")?,
            })
        }
    }
}

// 策略表没有模型单价，按每千 Token 一分向上取整估算。
fn cost(tokens: i64) -> i32 {
    ((tokens + 999) / 1000) as i32
}
fn fits(limit: i64, spent: i64, requested: i64) -> bool {
    requested <= limit - spent
}

async fn reserve(pool: &PgPool, kind: &str, model: &str, tokens: i64) -> Result<NaiveDate> {
    let mut tx = pool.begin().await.map_err(db)?;
    let (limit,fen):(i64,i32)=sqlx::query_as("SELECT daily_token_limit,daily_cost_limit_fen FROM ai_governance_policy WHERE id=1 FOR UPDATE")
        .fetch_one(&mut *tx).await.map_err(db)?;
    let (spent, paid): (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(prompt_tokens+completion_tokens+reserved_tokens),0)::bigint,
        coalesce(sum(estimated_cost_fen),0) FROM ai_usage_daily WHERE usage_date=current_date",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    if !fits(limit, spent, tokens) || !fits(fen.into(), paid, cost(tokens).into()) {
        return Err(invalid("每日模型预算已用尽"));
    }
    let date=sqlx::query_scalar("INSERT INTO ai_usage_daily(usage_date,provider_kind,model_name,reserved_tokens,estimated_cost_fen,request_count)
        VALUES(current_date,$1,$2,$3,$4,1) ON CONFLICT(usage_date,provider_kind,model_name) DO UPDATE SET
        reserved_tokens=ai_usage_daily.reserved_tokens+$3,estimated_cost_fen=ai_usage_daily.estimated_cost_fen+$4,
        request_count=ai_usage_daily.request_count+1,updated_at=now() RETURNING usage_date")
        .bind(kind).bind(model).bind(tokens).bind(cost(tokens)).fetch_one(&mut *tx).await.map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(date)
}
async fn settle(
    pool: &PgPool,
    date: NaiveDate,
    kind: &str,
    model: &str,
    tokens: i64,
    usage: Usage,
) -> Result<()> {
    sqlx::query("UPDATE ai_usage_daily SET reserved_tokens=reserved_tokens-$4,prompt_tokens=prompt_tokens+$5,
        completion_tokens=completion_tokens+$6,estimated_cost_fen=estimated_cost_fen+$7,updated_at=now()
        WHERE usage_date=$1 AND provider_kind=$2 AND model_name=$3")
        .bind(date).bind(kind).bind(model).bind(tokens).bind(usage.prompt).bind(usage.completion)
        .bind(cost(i64::from(usage.prompt)+i64::from(usage.completion))-cost(tokens))
        .execute(pool).await.map_err(db)?;
    Ok(())
}

pub(super) async fn request(
    pool: &PgPool,
    kind: &str,
    model: &str,
    url: url::Url,
    key: &str,
    body: String,
) -> Result<(Value, Usage)> {
    let client = super::shared_http_client().ok_or_else(|| invalid("无法初始化模型客户端"))?;
    let tokens = body.len() as i64 + if kind == "llm" { 4096 } else { 0 };
    for attempt in 0..=3 {
        let day = reserve(pool, kind, model, tokens).await?;
        let res = client
            .post(url.clone())
            .bearer_auth(key)
            .header("content-type", "application/json")
            .body(body.clone())
            .send()
            .await;
        let mut retry = true;
        let mut reply = None;
        if let Ok(response) = res {
            let status = response.status();
            retry = super::should_retry_status(status);
            if status.is_success() {
                retry = true;
                if let Ok(bytes) = response.bytes().await {
                    reply = serde_json::from_slice::<Value>(&bytes).ok();
                }
            }
        }
        let usage = reply.as_ref().and_then(|v| Usage::parse(kind, &v["usage"]));
        settle(pool, day, kind, model, tokens, usage.unwrap_or_default()).await?;
        if let (Some(v), Some(u)) = (reply, usage) {
            return Ok((v, u));
        }
        if !retry || attempt == 3 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500 << attempt)).await;
    }
    Err(invalid("模型请求失败或缺少用量"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_caps() {
        assert!(fits(100, 60, 40));
        assert!(!fits(100, 60, 41));
        assert!(!fits(1, 0, cost(1001).into()));
        assert_eq!(cost(0), 0);
    }
    #[tokio::test]
    #[ignore = "需要独立的已迁移 PostgreSQL 测试库"]
    async fn concurrent_cross_provider_cap() {
        let url = std::env::var("SHARE_DISPOSABLE_TEST_DB").unwrap();
        let schema = format!("budget_{}", uuid::Uuid::new_v4().simple());
        let root = PgPool::connect(&url).await.unwrap();
        sqlx::raw_sql(&format!("CREATE SCHEMA {schema};
            CREATE TABLE {schema}.ai_governance_policy (LIKE public.ai_governance_policy INCLUDING ALL);
            CREATE TABLE {schema}.ai_usage_daily (LIKE public.ai_usage_daily INCLUDING ALL);
            INSERT INTO {schema}.ai_governance_policy(id,daily_token_limit,daily_cost_limit_fen) VALUES(1,100,1);"))
            .execute(&root).await.unwrap();
        let options = url
            .parse::<sqlx::postgres::PgConnectOptions>()
            .unwrap()
            .options([("search_path", &schema)]);
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await
            .unwrap();
        let (a, b) = tokio::join!(
            reserve(&pool, "llm", "test", 60),
            reserve(&pool, "embedding", "test", 60)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let (kind, date) = if let Ok(day) = a {
            ("llm", day)
        } else {
            ("embedding", b.unwrap())
        };
        settle(&pool, date, kind, "test", 60, Usage::default())
            .await
            .unwrap();
        let day = reserve(&pool, "llm", "test", 100).await.unwrap();
        settle(
            &pool,
            day,
            "llm",
            "test",
            100,
            Usage {
                prompt: 30,
                completion: 10,
            },
        )
        .await
        .unwrap();
        assert!(reserve(&pool, "embedding", "test", 1).await.is_err());
        let totals:(i64,i64,i64)=sqlx::query_as("SELECT sum(reserved_tokens)::bigint,sum(prompt_tokens+completion_tokens)::bigint,sum(request_count) FROM ai_usage_daily")
             .fetch_one(&pool).await.unwrap();
        assert_eq!(totals, (0, 40, 2));
        pool.close().await;
        sqlx::query(&format!("DROP SCHEMA {schema} CASCADE"))
            .execute(&root)
            .await
            .unwrap();
    }
}

#[cfg(test)]
#[test]
fn providers_report_distinct_usage_fields() {
    let value = serde_json::json!({"prompt_tokens":21,"completion_tokens":8,"total_tokens":29});
    let chat = Usage::parse("llm", &value).unwrap();
    let embedding = Usage::parse("embedding", &value).unwrap();
    assert_eq!((chat.prompt, chat.completion), (21, 8));
    assert_eq!((embedding.prompt, embedding.completion), (29, 0));
}
