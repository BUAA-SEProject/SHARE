//! 策略行充当跨供应商的短事务互斥锁。网络请求不占用数据库连接。
use crate::scholar_tx::{Result, db, invalid};
use chrono::{Datelike, FixedOffset, NaiveDate, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;

/// 1 元 = 100_000_000 nano_cny；1 分 = 1_000_000 nano_cny。
/// 例如 ¥0.50 / 百万 Token = 50 nano_cny / Token，无舍入误差。
const NANO_PER_FEN: i64 = 1_000_000;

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
            || !(1..=48).contains(&self.max_concurrency)
        {
            return Err(invalid(
                "置信度须在 0 到 1 之间，预算不能为负，并发数须在 1 到 48 之间",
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
pub struct Usage {
    pub prompt: i32,
    pub cached_prompt: i32,
    pub completion: i32,
}
impl Usage {
    pub fn parse(kind: &str, v: &Value) -> Option<Self> {
        let read = |k: &str| i32::try_from(v[k].as_u64()?).ok();
        if kind == "embedding" {
            Some(Self {
                prompt: read("total_tokens")?,
                cached_prompt: 0,
                completion: 0,
            })
        } else {
            let prompt = read("prompt_tokens")?;
            let completion = read("completion_tokens")?;
            let cached_raw = v["prompt_cache_hit_tokens"]
                .as_u64()
                .or_else(|| v["prompt_tokens_details"]["cached_tokens"].as_u64())
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(0);
            Some(Self {
                prompt,
                cached_prompt: cached_raw.clamp(0, prompt),
                completion,
            })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ModelRates {
    /// 缓存未命中输入单价（nano_cny / token，100 = ¥1.00 / 百万 Token）
    input_miss: i64,
    /// 缓存命中输入单价（nano_cny / token）
    input_hit: i64,
    /// 输出单价（nano_cny / token）
    output: i64,
}

/// DeepSeek 官方高峰时段（北京时间 UTC+8：周一至周五 09:00-12:00、14:00-18:00）。
fn is_cn_peak(utc_now: chrono::DateTime<Utc>) -> bool {
    let cst = FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset");
    let local = utc_now.with_timezone(&cst);
    let weekday = !matches!(local.weekday(), Weekday::Sat | Weekday::Sun);
    let hour = local.hour();
    // 国办发明电〔2025〕7 号。调休上班的周末也按闲时计价。
    let holiday = local.year() == 2026
        && matches!(
            (local.month(), local.day()),
            (1, 1..=3)
                | (2, 15..=23)
                | (4, 4..=6)
                | (5, 1..=5)
                | (6, 19..=21)
                | (9, 25..=27)
                | (10, 1..=7)
        );
    weekday && !holiday && ((9..12).contains(&hour) || (14..18).contains(&hour))
}

fn peak_pause_enabled(allow_peak: Option<&str>) -> bool {
    allow_peak.is_some_and(|v| {
        let t = v.trim();
        t == "0" || t.eq_ignore_ascii_case("false")
    })
}

/// 高峰期暂停默认关闭（全天候允许调用 LLM）；仅在显式配置 `AI_GOVERNANCE_ALLOW_PEAK=false` / `0`
/// 时按工作日 09:00-12:00、14:00-18:00 暂缓调用。
pub(crate) fn llm_allowed_now() -> bool {
    !peak_pause_enabled(std::env::var("AI_GOVERNANCE_ALLOW_PEAK").ok().as_deref())
        || !is_cn_peak(Utc::now())
}

/// 若当前处于 DeepSeek 高峰时段，返回本段高峰结束（12:00 或 18:00 CST）对应的 UTC 时间，
/// 供调度器一次性退避到闲时，避免高峰期间每 5 分钟空转。
pub(crate) fn next_off_peak_utc(utc_now: chrono::DateTime<Utc>) -> chrono::DateTime<Utc> {
    if !is_cn_peak(utc_now) {
        return utc_now;
    }
    let cst = FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset");
    let local = utc_now.with_timezone(&cst);
    let resume_hour = if local.hour() < 12 { 12 } else { 18 };
    local
        .date_naive()
        .and_hms_opt(resume_hour, 0, 0)
        .and_then(|naive| naive.and_local_timezone(cst).single())
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or(utc_now + chrono::Duration::minutes(30))
}

/// 官方模型刊例单价（单位：nano_cny / token，即 元/百万Token × 100）：
/// - 阿里云百炼 `qwen3.7-text-embedding`：输入 ¥0.50 / 百万 Token（输出不计费）
/// - DeepSeek `deepseek-flash`（DeepSeek-V4.1-Flash）：
///   - 闲时：未命中输入 ¥1.00 / 命中 ¥0.02 / 输出 ¥4.00
///   - 高峰：未命中输入 ¥2.00 / 命中 ¥0.04 / 输出 ¥8.00
/// - DeepSeek `deepseek-v4-pro`：
///   - 闲时：未命中输入 ¥4.50 / 命中 ¥0.15 / 输出 ¥13.50
///   - 高峰：未命中输入 ¥9.00 / 命中 ¥0.30 / 输出 ¥27.00
fn rates_for(kind: &str, model: &str, peak: bool) -> ModelRates {
    let m = model.to_ascii_lowercase();
    if kind == "embedding" || m.contains("embedding") {
        return ModelRates {
            input_miss: 50,
            input_hit: 50,
            output: 0,
        };
    }
    if m.contains("deepseek") && m.contains("pro") {
        return if peak {
            ModelRates {
                input_miss: 900,
                input_hit: 30,
                output: 2700,
            }
        } else {
            ModelRates {
                input_miss: 450,
                input_hit: 15,
                output: 1350,
            }
        };
    }
    if m.contains("deepseek") {
        return if peak {
            ModelRates {
                input_miss: 200,
                input_hit: 4,
                output: 800,
            }
        } else {
            ModelRates {
                input_miss: 100,
                input_hit: 2,
                output: 400,
            }
        };
    }
    ModelRates {
        input_miss: 200,
        input_hit: 4,
        output: 800,
    }
}

pub fn usage_cost_nano(kind: &str, model: &str, usage: Usage, peak: bool) -> i64 {
    let r = rates_for(kind, model, peak);
    let hit = i64::from(usage.cached_prompt.clamp(0, usage.prompt));
    let miss = i64::from(usage.prompt) - hit;
    let out = i64::from(usage.completion.max(0));
    miss.saturating_mul(r.input_miss)
        .saturating_add(hit.saturating_mul(r.input_hit))
        .saturating_add(out.saturating_mul(r.output))
}

fn estimate_reserve_nano(
    kind: &str,
    model: &str,
    input_tokens: i64,
    out_tokens: i64,
    peak: bool,
) -> i64 {
    let r = rates_for(kind, model, peak);
    input_tokens
        .max(0)
        .saturating_mul(r.input_miss)
        .saturating_add(out_tokens.max(0).saturating_mul(r.output))
}

#[cfg(test)]
fn fits(limit: i64, spent: i64, requested: i64) -> bool {
    requested <= limit - spent
}

#[derive(Clone, Copy, Debug)]
struct Reservation {
    date: NaiveDate,
    tokens: i64,
    cost_nano: i64,
}

async fn reserve(
    pool: &PgPool,
    kind: &str,
    model: &str,
    tokens: i64,
    cost_nano: i64,
) -> Result<Reservation> {
    // 使用独立预算咨询锁替代 ai_governance_policy 行锁，避免被提交事务的 FOR SHARE 阻塞形成 4s+ 锁队。
    let mut tx = pool.begin().await.map_err(db)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('share_ai_budget:' || current_schema(), 0))")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let date: Option<NaiveDate> = sqlx::query_scalar(
        "WITH policy AS (
            SELECT daily_token_limit, daily_cost_limit_fen::bigint * $5 AS limit_nano
            FROM ai_governance_policy WHERE id=1
        ), spent AS (
            SELECT coalesce(sum(prompt_tokens+completion_tokens+reserved_tokens),0)::bigint AS tokens,
                   coalesce(sum(cost_nano_cny),0)::bigint AS paid_nano
            FROM ai_usage_daily WHERE usage_date=current_date
        ), allowed AS (
            SELECT 1 FROM policy p CROSS JOIN spent s
            WHERE $3 <= p.daily_token_limit - s.tokens AND $4 <= p.limit_nano - s.paid_nano
        )
        INSERT INTO ai_usage_daily(usage_date,provider_kind,model_name,reserved_tokens,cost_nano_cny,estimated_cost_fen,request_count)
        SELECT current_date,$1,$2,$3,$4,(($4+500000)/1000000)::int,1 FROM allowed
        ON CONFLICT(usage_date,provider_kind,model_name) DO UPDATE SET
            reserved_tokens=ai_usage_daily.reserved_tokens+$3,
            cost_nano_cny=ai_usage_daily.cost_nano_cny+$4,
            estimated_cost_fen=((ai_usage_daily.cost_nano_cny+$4+500000)/1000000)::int,
            request_count=ai_usage_daily.request_count+1,
            updated_at=now()
        RETURNING usage_date",
    )
    .bind(kind)
    .bind(model)
    .bind(tokens)
    .bind(cost_nano)
    .bind(NANO_PER_FEN)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?;
    let Some(date) = date else {
        return Err(share_core::AppError::Unprocessable {
            code: "BUDGET_EXHAUSTED",
            message: "每日模型预算已用尽".into(),
        });
    };
    tx.commit().await.map_err(db)?;
    Ok(Reservation {
        date,
        tokens,
        cost_nano,
    })
}

async fn settle(
    pool: &PgPool,
    resv: Reservation,
    kind: &str,
    model: &str,
    usage: Usage,
    actual_nano: i64,
) -> Result<()> {
    let delta_nano = actual_nano - resv.cost_nano;
    sqlx::query(
        "UPDATE ai_usage_daily SET
        reserved_tokens=greatest(0,reserved_tokens-$4),
        prompt_tokens=prompt_tokens+$5,
        completion_tokens=completion_tokens+$6,
        cost_nano_cny=greatest(0,cost_nano_cny+$7),
        estimated_cost_fen=((greatest(0,cost_nano_cny+$7)+500000)/1000000)::int,
        updated_at=now()
        WHERE usage_date=$1 AND provider_kind=$2 AND model_name=$3",
    )
    .bind(resv.date)
    .bind(kind)
    .bind(model)
    .bind(resv.tokens)
    .bind(usage.prompt)
    .bind(usage.completion)
    .bind(delta_nano)
    .execute(pool)
    .await
    .map_err(db)?;
    Ok(())
}

pub(super) async fn request(
    pool: &PgPool,
    kind: &str,
    model: &str,
    url: url::Url,
    key: &str,
    body: String,
    out_est: i64,
) -> Result<(Value, Usage)> {
    let client = super::shared_http_client().ok_or_else(|| invalid("无法初始化模型客户端"))?;
    // JSON + UTF-8 中文按约 3 字节/Token 预估，避免 1 字节=1 Token 导致预扣虚高 3 倍。
    let input_est = ((body.len() as i64 + 2) / 3).max(1);

    let tokens = input_est + out_est;
    let mut last_status_code: u16 = 0;
    for attempt in 0..=3 {
        let peak = is_cn_peak(Utc::now());
        let reserved_nano = estimate_reserve_nano(kind, model, input_est, out_est, peak);
        let resv = reserve(pool, kind, model, tokens, reserved_nano).await?;
        let res = client
            .post(url.clone())
            .bearer_auth(key)
            .header("content-type", "application/json")
            .body(body.clone())
            .send()
            .await;
        let mut retry = true;
        let mut reply = None;
        let mut status_code: u16 = 0;
        let mut retry_after_secs: Option<u64> = None;
        let mut err_summary = String::new();
        match res {
            Ok(response) => {
                let status = response.status();
                status_code = status.as_u16();
                retry = super::should_retry_status(status);
                if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                    retry_after_secs = response
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .map(|s| s.clamp(1, 10));
                }
                if let Ok(bytes) = response.bytes().await {
                    if status.is_success() {
                        reply = serde_json::from_slice::<Value>(&bytes).ok();
                        // HTTP 200 且已完整返回合法 JSON 时供应商已计费，缺 usage 不再盲目重发 3 次。
                        retry = reply.is_none();
                    } else if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                        let code = v["error"]["code"]
                            .as_str()
                            .or_else(|| v["error"]["type"].as_str())
                            .or_else(|| v["code"].as_str())
                            .unwrap_or("");
                        let msg = v["error"]["message"]
                            .as_str()
                            .or_else(|| v["message"].as_str())
                            .unwrap_or("");
                        let combined = if code.is_empty() {
                            msg.to_owned()
                        } else {
                            format!("{code}: {msg}")
                        };
                        err_summary = combined.chars().take(160).collect();
                    }
                }
            }
            Err(err) => {
                err_summary = if err.is_timeout() {
                    "request_timeout".into()
                } else if err.is_connect() {
                    "connect_error".into()
                } else {
                    "transport_error".into()
                };
            }
        }
        let usage = reply.as_ref().and_then(|v| Usage::parse(kind, &v["usage"]));
        let has_reply = reply.is_some();
        let actual = usage.unwrap_or_default();
        let actual_nano = usage_cost_nano(kind, model, actual, peak);
        last_status_code = status_code;
        settle(pool, resv, kind, model, actual, actual_nano).await?;
        if let (Some(v), Some(u)) = (reply, usage) {
            return Ok((v, u));
        }
        if !retry || attempt == 3 {
            tracing::warn!(
                kind,
                model,
                attempt,
                status_code,
                has_reply,
                has_usage = usage.is_some(),
                err_summary,
                "模型上游请求失败或缺少用量"
            );
            break;
        }
        let wait_ms = retry_after_secs
            .map(|s| s * 1000)
            .unwrap_or(if status_code == 429 {
                1000 << attempt
            } else {
                500 << attempt
            });
        tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
    }
    if last_status_code == 429 {
        return Err(share_core::AppError::Unavailable {
            code: "UPSTREAM_RATE_LIMITED",
            message: "模型上游并发限流，已退避等待重试".into(),
            retryable: true,
        });
    }
    Err(invalid("模型请求失败或缺少用量"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_caps_and_official_rates() {
        assert!(fits(100, 60, 40));
        assert!(!fits(100, 60, 41));
        // qwen3.7-text-embedding: ¥0.50 / 1M tokens -> 44,889 tokens = ¥0.0224445 (2.24 分)
        let emb_nano = usage_cost_nano(
            "embedding",
            "qwen3.7-text-embedding",
            Usage {
                prompt: 44_889,
                cached_prompt: 0,
                completion: 0,
            },
            true,
        );
        assert_eq!(emb_nano, 2_244_450);
        assert_eq!((emb_nano + 500_000) / NANO_PER_FEN, 2);

        // deepseek-flash off-peak: 1M miss in = ¥1.00, 1M hit = ¥0.02, 1M out = ¥4.00
        let off_peak = usage_cost_nano(
            "llm",
            "deepseek-flash",
            Usage {
                prompt: 1_000_000,
                cached_prompt: 500_000,
                completion: 250_000,
            },
            false,
        );
        // 0.5M * 1.00 + 0.5M * 0.02 + 0.25M * 4.00 = ¥0.50 + ¥0.01 + ¥1.00 = ¥1.51
        assert_eq!(off_peak, 151_000_000);
        // peak is exactly 2x off-peak for deepseek-flash
        let peak = usage_cost_nano(
            "llm",
            "deepseek-flash",
            Usage {
                prompt: 1_000_000,
                cached_prompt: 500_000,
                completion: 250_000,
            },
            true,
        );
        assert_eq!(peak, 302_000_000);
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
            reserve(&pool, "llm", "test", 60, 600_000),
            reserve(&pool, "embedding", "test", 60, 600_000)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let (kind, resv) = if let Ok(r) = a {
            ("llm", r)
        } else {
            ("embedding", b.unwrap())
        };
        settle(&pool, resv, kind, "test", Usage::default(), 0)
            .await
            .unwrap();
        let resv = reserve(&pool, "llm", "test", 100, 1_000_000).await.unwrap();
        settle(
            &pool,
            resv,
            "llm",
            "test",
            Usage {
                prompt: 30,
                cached_prompt: 0,
                completion: 10,
            },
            14_000,
        )
        .await
        .unwrap();
        assert!(
            reserve(&pool, "embedding", "test", 1, 1_000_000)
                .await
                .is_err()
        );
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
    let value = serde_json::json!({
        "prompt_tokens": 21,
        "prompt_cache_hit_tokens": 10,
        "completion_tokens": 8,
        "total_tokens": 29
    });
    let chat = Usage::parse("llm", &value).unwrap();
    let embedding = Usage::parse("embedding", &value).unwrap();
    assert_eq!(
        (chat.prompt, chat.cached_prompt, chat.completion),
        (21, 10, 8)
    );
    assert_eq!(
        (
            embedding.prompt,
            embedding.cached_prompt,
            embedding.completion
        ),
        (29, 0, 0)
    );
}

#[test]
fn holiday_and_weekend_are_off_peak() {
    use chrono::TimeZone;
    for (m, d) in [
        (1, 1),
        (2, 23),
        (4, 6),
        (5, 5),
        (6, 19),
        (9, 25),
        (10, 7),
        (10, 10),
    ] {
        assert!(!is_cn_peak(
            Utc.with_ymd_and_hms(2026, m, d, 2, 0, 0).unwrap()
        ));
    }
    assert!(is_cn_peak(
        Utc.with_ymd_and_hms(2026, 10, 8, 2, 0, 0).unwrap()
    ));
    // 2026-10-08 10:15 CST (02:15 UTC) -> 12:00 CST (04:00 UTC)
    assert_eq!(
        next_off_peak_utc(Utc.with_ymd_and_hms(2026, 10, 8, 2, 15, 0).unwrap()),
        Utc.with_ymd_and_hms(2026, 10, 8, 4, 0, 0).unwrap()
    );
    // 2026-10-08 15:30 CST (07:30 UTC) -> 18:00 CST (10:00 UTC)
    assert_eq!(
        next_off_peak_utc(Utc.with_ymd_and_hms(2026, 10, 8, 7, 30, 0).unwrap()),
        Utc.with_ymd_and_hms(2026, 10, 8, 10, 0, 0).unwrap()
    );
    // 闲时原样返回
    let off = Utc.with_ymd_and_hms(2026, 10, 8, 4, 30, 0).unwrap();
    assert_eq!(next_off_peak_utc(off), off);

    // 高峰期暂停默认关闭；仅显式设为 false / 0 时启用
    assert!(!peak_pause_enabled(None));
    assert!(!peak_pause_enabled(Some("true")));
    assert!(!peak_pause_enabled(Some("1")));
    assert!(peak_pause_enabled(Some("false")));
    assert!(peak_pause_enabled(Some("0")));
}
