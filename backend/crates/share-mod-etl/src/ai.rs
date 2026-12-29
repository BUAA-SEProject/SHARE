//! 学者身份治理、管理员草稿和共用的模型客户端。
use std::sync::OnceLock;
use std::time::Duration;

use name_key::{name_match, normalized_name};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use url::Url;

pub(crate) mod apply;
pub(crate) mod awards;
pub(crate) mod batch;
pub(crate) mod budget;
pub(crate) mod candidates;
pub(crate) mod dismiss;
pub(crate) mod embedding;
pub(crate) mod external_enrich;
pub(crate) mod han_backfill;
pub mod identity_engine;
pub(crate) mod indexer;
pub mod name_key;
pub(crate) mod profiles;
pub(crate) mod repair;
pub(crate) mod runner;
pub(crate) mod runs;
pub(crate) mod worker;

fn selection(
    primary: Option<uuid::Uuid>,
    candidates: &[uuid::Uuid],
) -> crate::scholar_tx::Result<Vec<uuid::Uuid>> {
    let mut ids = candidates.to_vec();
    if let Some(primary) = primary {
        if !ids.is_empty() {
            return Err(crate::scholar_tx::invalid("请选择单个学者或一组候选学者"));
        }
        ids.push(primary);
    }
    if ids.is_empty() || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
        return Err(crate::scholar_tx::invalid("候选学者不能为空或重复"));
    }
    Ok(ids)
}
#[cfg(test)]
mod tests;

fn setting(primary: &str, fallback: &str) -> Option<String> {
    [primary, fallback].into_iter().find_map(|name| {
        let value = std::env::var(name).ok()?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

pub fn completion_url(base: &str) -> Option<Url> {
    let base = base.trim().trim_end_matches('/');
    let mut url = Url::parse(base).ok()?;
    if !(url.scheme() == "https"
        || (url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "localhost"))))
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let path = url.path().trim_end_matches('/');
    let suffix = if path.ends_with("/chat/completions") {
        ""
    } else if path.ends_with("/v1") {
        "/chat/completions"
    } else {
        "/v1/chat/completions"
    };
    url.set_path(&format!("{path}{suffix}"));
    Some(url)
}

pub fn parse_content(content: &str) -> Option<Value> {
    let text = content.trim();
    if let Ok(value) = serde_json::from_str::<Value>(text)
        && value.is_object()
    {
        return Some(value);
    }
    if let Some(block) = text.strip_prefix("```")
        && let Some(block) = block.strip_suffix("```")
    {
        let body = block.trim();
        let body = body
            .strip_prefix("json")
            .or_else(|| body.strip_prefix("JSON"))
            .unwrap_or(body)
            .trim();
        if let Ok(value) = serde_json::from_str::<Value>(body)
            && value.is_object()
        {
            return Some(value);
        }
    }
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end > start
        && let Ok(value) = serde_json::from_str::<Value>(&text[start..=end])
        && value.is_object()
    {
        return Some(value);
    }
    None
}

pub(crate) fn configured_model() -> Option<String> {
    setting("AI_API_KEY", "LLM_API_KEY")?;
    Some(setting("AI_API_MODEL", "LLM_MODEL").unwrap_or_else(|| "deepseek-chat".into()))
}

fn shared_http_client() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(50))
                .pool_max_idle_per_host(32)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

pub fn should_retry_status(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmOptions {
    pub thinking_disabled: bool,
    pub reasoning_effort: Option<String>,
    pub max_tokens: u32,
}

impl LlmOptions {
    pub fn batch_max_tokens(&self, items: usize) -> u32 {
        let count = u32::try_from(items.max(1)).unwrap_or(1);
        if self.thinking_disabled {
            (count * 80).clamp(self.max_tokens.min(256), 768)
        } else {
            self.max_tokens.saturating_add(count * 160).clamp(1536, 4096)
        }
    }
}

/// 根据 `AI_THINKING_MODE`（`smart` | `off` | `low` | `medium`，默认 `smart`）与可选 `AI_GOVERNANCE_MAX_TOKENS`
/// 返回 `(常规治理选项, 高风险身份/多ORCID合并选项)`，支持改 `.env` 后重启热切。
pub(crate) fn governance_options_from(
    mode: Option<&str>,
    max_override: Option<u32>,
) -> (LlmOptions, LlmOptions) {
    let off = LlmOptions {
        thinking_disabled: true,
        reasoning_effort: None,
        max_tokens: 256,
    };
    let low = LlmOptions {
        thinking_disabled: false,
        reasoning_effort: Some("low".into()),
        max_tokens: 1024,
    };
    let medium = LlmOptions {
        thinking_disabled: false,
        reasoning_effort: Some("medium".into()),
        max_tokens: 1536,
    };
    let normalized = mode.unwrap_or("smart").trim().to_ascii_lowercase();
    let (mut standard, mut high_stakes) = match normalized.as_str() {
        "off" | "disabled" | "none" | "false" | "0" => (off.clone(), off),
        "low" => (low.clone(), low),
        "medium" => (medium.clone(), medium),
        _ => (off, low),
    };
    if let Some(cap) = max_override.filter(|&v| v >= 64) {
        let cap = cap.clamp(64, 8192);
        standard.max_tokens = cap;
        high_stakes.max_tokens = cap;
    }
    (standard, high_stakes)
}

pub(crate) fn governance_options() -> (LlmOptions, LlmOptions) {
    let mode = setting("AI_THINKING_MODE", "AI_THINKING_MODE");
    let max_override = std::env::var("AI_GOVERNANCE_MAX_TOKENS")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok());
    governance_options_from(mode.as_deref(), max_override)
}

pub(crate) fn apply_thinking_options(body: &mut Value, base_url: &Url, opts: &LlmOptions) {
    if opts.thinking_disabled {
        body["thinking"] = json!({"type":"disabled"});
        // 官方直连 api.deepseek.com 原生识别 thinking.type=disabled；
        // 第三方中转/OpenAI 兼容网关（如 sub2api / OpenCode / DashScope）常忽略 thinking 字段，
        // 需同时附带 enable_thinking=false 与 reasoning_effort="none" 才能真正关闭推理链。
        let is_official_deepseek = base_url
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("api.deepseek.com"));
        if !is_official_deepseek {
            body["enable_thinking"] = json!(false);
            body["reasoning_effort"] = json!("none");
        }
    } else if let Some(effort) = &opts.reasoning_effort {
        body["reasoning_effort"] = json!(effort);
    }
}

async fn complete_with_options<T: DeserializeOwned>(
    pool: &sqlx::PgPool,
    model: &str,
    system: &str,
    data: Value,
    opts: &LlmOptions,
) -> crate::scholar_tx::Result<(T, budget::Usage)> {
    let invalid = || crate::scholar_tx::invalid("模型配置或响应无效");
    let base =
        setting("AI_API_URL", "LLM_API_BASE").unwrap_or_else(|| "https://api.deepseek.com".into());
    let url = completion_url(&base).ok_or_else(invalid)?;
    let key = setting("AI_API_KEY", "LLM_API_KEY").ok_or_else(invalid)?;
    let mut body = json!({"model":model,"temperature":0.1,"max_tokens":opts.max_tokens,"response_format":{"type":"json_object"},
       "messages":[{"role":"system","content":system},{"role":"user","content":data.to_string()}]});
    apply_thinking_options(&mut body, &url, opts);
    let (reply, usage) = budget::request(
        pool,
        "llm",
        model,
        url,
        &key,
        body.to_string(),
        i64::from(opts.max_tokens),
    )
    .await?;
    let raw_content = reply["choices"][0]["message"]["content"].as_str();
    let parsed_value = raw_content.and_then(parse_content);
    let parsed_typed = parsed_value
        .as_ref()
        .map(|v| serde_json::from_value::<T>(v.clone()));
    match parsed_typed {
        Some(Ok(answer)) => Ok((answer, usage)),
        other => {
            let finish_reason = reply["choices"][0]["finish_reason"]
                .as_str()
                .unwrap_or("unknown");
            let reasoning_tokens = reply["usage"]["completion_tokens_details"]["reasoning_tokens"]
                .as_u64()
                .unwrap_or(0);
            let has_reasoning_content = reply["choices"][0]["message"]["reasoning_content"]
                .as_str()
                .is_some_and(|s| !s.is_empty());
            let parse_err = match other {
                Some(Err(err)) => err.to_string(),
                _ if raw_content.is_none() => "missing_content".into(),
                _ => "invalid_json_object".into(),
            };
            tracing::warn!(
                model,
                finish_reason,
                prompt_tokens = usage.prompt,
                completion_tokens = usage.completion,
                reasoning_tokens,
                has_reasoning_content,
                content_len = raw_content.map_or(0, str::len),
                max_tokens = opts.max_tokens,
                parse_err,
                "模型响应 JSON 解析失败"
            );
            Err(invalid())
        }
    }
}

async fn draft<T: DeserializeOwned>(
    pool: &sqlx::PgPool,
    system: &str,
    data: Value,
    max_tokens: u32,
    build: impl FnOnce(Option<T>) -> Value,
) -> Value {
    let model = configured_model();
    let answer = match &model {
        Some(name) => complete_with_options(
            pool,
            name,
            system,
            data,
            &LlmOptions {
                thinking_disabled: true,
                reasoning_effort: None,
                max_tokens,
            },
        )
        .await
        .ok()
        .map(|v| v.0),
        None => None,
    };
    let used = answer.is_some();
    with_metadata(build(answer), model, used)
}

fn with_metadata(mut result: Value, model: Option<String>, used: bool) -> Value {
    let notice = match (model.is_some(), used) {
        (false, _) => Some("未配置 AI 服务，已使用本地规则生成建议。"),
        (true, false) => Some("AI 服务暂不可用或返回格式无效，已使用本地规则生成建议。"),
        (true, true) => None,
    };
    result["ai_configured"] = json!(model.is_some());
    result["model"] = json!(model);
    result["used_llm"] = json!(used);
    result["notice"] = json!(notice);
    result
}
