//! 学者身份治理、管理员草稿和共用的模型客户端。
use std::sync::OnceLock;
use std::time::Duration;

use pinyin::ToPinyin;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use url::Url;

pub(crate) mod awards;
pub(crate) mod batch;
#[cfg(test)]
mod batch_write;
pub(crate) mod budget;
pub(crate) mod candidates;
pub(crate) mod cases;
pub(crate) mod decisions;
pub(crate) mod dismiss;
pub(crate) mod embedding;
pub(crate) mod engine;
pub(crate) mod indexer;
pub(crate) mod profiles;
mod reviews;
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

fn completion_url(base: &str) -> Option<Url> {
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

fn parse_content(content: &str) -> Option<Value> {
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
                .pool_max_idle_per_host(16)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

fn should_retry_status(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
}

async fn complete<T: DeserializeOwned>(
    pool: &sqlx::PgPool,
    model: &str,
    system: &str,
    data: Value,
) -> crate::scholar_tx::Result<(T, budget::Usage)> {
    let invalid = || crate::scholar_tx::invalid("模型配置或响应无效");
    let base =
        setting("AI_API_URL", "LLM_API_BASE").unwrap_or_else(|| "https://api.deepseek.com".into());
    let url = completion_url(&base).ok_or_else(invalid)?;
    let key = setting("AI_API_KEY", "LLM_API_KEY").ok_or_else(invalid)?;
    let body=json!({"model":model,"temperature":0.1,"max_tokens":4096,"response_format":{"type":"json_object"},
       "messages":[{"role":"system","content":system},{"role":"user","content":data.to_string()}]}).to_string();
    let (reply, usage) = budget::request(pool, "llm", model, url, &key, body).await?;
    let answer = reply["choices"][0]["message"]["content"]
        .as_str()
        .and_then(parse_content)
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or_else(invalid)?;
    Ok((answer, usage))
}

async fn draft<T: DeserializeOwned>(
    pool: &sqlx::PgPool,
    system: &str,
    data: Value,
    build: impl FnOnce(Option<T>) -> Value,
) -> Value {
    let model = configured_model();
    let answer = match &model {
        Some(name) => complete(pool, name, system, data).await.ok().map(|v| v.0),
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

fn normalized_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn surname(name: &str) -> Option<(&'static str, &str)> {
    for (han, py) in [
        ("尉迟", "yuchi"),
        ("欧阳", "ouyang"),
        ("司马", "sima"),
        ("上官", "shangguan"),
        ("诸葛", "zhuge"),
        ("皇甫", "huangfu"),
    ] {
        if let Some(rest) = name.strip_prefix(han) {
            return Some((py, rest));
        }
    }
    let mut chars = name.chars();
    let py = match chars.next()? {
        '单' => "shan",
        '解' => "xie",
        '区' => "ou",
        '查' => "zha",
        '仇' => "qiu",
        '曾' => "zeng",
        '沈' => "shen",
        '任' => "ren",
        '盖' => "ge",
        '朴' => "piao",
        '柏' => "bai",
        '乐' => "yue",
        '缪' => "miao",
        '翟' => "zhai",
        '覃' => "qin",
        '贾' => "jia",
        '石' => "shi",
        '盛' => "sheng",
        ch => ch.to_pinyin()?.plain(),
    };
    Some((py, chars.as_str()))
}

type NameMatch = (&'static str, f64);

// 先用紧凑拼音查找候选，再核对姓氏边界，避免把 Wan Gan 识别成 Wang An。
struct PinyinName {
    family: &'static str,
    full: String,
    initials: String,
}

impl PinyinName {
    fn from_han(han: &str) -> Option<Self> {
        let name = normalized_name(han);
        let (family, given) = surname(&name)?;
        if given.is_empty() {
            return None;
        }
        let mut full = String::new();
        let mut initials = String::new();
        for c in given.chars() {
            let syllable = c.to_pinyin()?.plain();
            full.push_str(syllable);
            initials.push(syllable.chars().next()?);
        }
        Some(Self {
            family,
            full,
            initials,
        })
    }

    fn keys(&self) -> std::collections::BTreeSet<String> {
        let mut keys = std::collections::BTreeSet::new();
        for part in [
            self.full.as_str(),
            self.initials.as_str(),
            &self.initials[..1],
        ] {
            keys.insert(format!("{}{part}", self.family));
            keys.insert(format!("{part}{}", self.family));
        }
        keys
    }

    fn matches(&self, latin: &str) -> Option<NameMatch> {
        if !latin.is_ascii() {
            return None;
        }
        let lower = latin.to_ascii_lowercase();
        let tokens: Vec<_> = lower
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|s| !s.is_empty())
            .collect();
        for i in 1..tokens.len() {
            let (left, right) = tokens.split_at(i);
            for (family, given) in [(left, right), (right, left)] {
                if family.concat() != self.family {
                    continue;
                }
                let given = given.concat();
                if given == self.full {
                    return Some(("exact_full", 0.90));
                }
                if given == self.initials || given == self.initials[..1] {
                    return Some(("initial_match", 0.68));
                }
            }
        }
        None
    }
}

fn match_cross_lingual_name(han_name: &str, latin_name: &str) -> Option<NameMatch> {
    PinyinName::from_han(han_name)?.matches(latin_name)
}

pub(crate) fn name_match(a: &str, b: &str) -> Option<NameMatch> {
    let key = normalized_name(a);
    if !key.is_empty() && key == normalized_name(b) {
        return Some(("exact_name", 0.85));
    }
    if a.is_ascii() && b.is_ascii() {
        let tokens = |name: &str| {
            let mut parts = name
                .split(|c: char| !c.is_ascii_alphabetic())
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_lowercase)
                .collect::<Vec<_>>();
            parts.sort();
            parts
        };
        let parts = tokens(a);
        if parts.len() >= 2 && parts == tokens(b) {
            return Some(("reversed_name", 0.85));
        }
    }
    match_cross_lingual_name(a, b).or_else(|| match_cross_lingual_name(b, a))
}
