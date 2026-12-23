//! Process boundary shared by the two internal-only maintenance binaries.
use crate::account_audit::audit_text;
use serde::Serialize;
use serde_json::json;
use share_core::AppError;
use share_storage::{AppConfig, connect_pg_pool};
use sqlx::PgPool;
use std::{collections::HashMap, env, io::Write, process::ExitCode};

pub fn invalid(message: &'static str) -> AppError {
    AppError::BadRequest {
        code: "INVALID_INPUT",
        message: message.into(),
    }
}

/// Only declared options may occur, each at most once. Never put argv into diagnostics.
pub fn parse_options(
    required: &[&str],
    allow_once: bool,
    request_id: &mut String,
) -> Result<HashMap<String, String>, AppError> {
    // args() panics (and may print the offending bytes) on invalid Unicode on Unix.
    if env::args_os().any(|arg| arg.to_str().is_none()) {
        return Err(invalid("参数必须是有效文本"));
    }
    let args: Vec<_> = env::args().skip(1).collect();
    // Retain a valid correlation ID even when an earlier command option is rejected.
    if let Some(index) = args.iter().position(|arg| arg == "--request-id") {
        let value = args
            .get(index + 1)
            .filter(|s| (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic()));
        let value = value.ok_or_else(|| invalid("请求标识必须为 1 至 64 个可见 ASCII 字符"))?;
        // A pasted URI or credential-shaped ID must not enter stderr or the audit log.
        if audit_text(value) == value && !value.contains("://") {
            request_id.clone_from(value);
        }
    }
    let mut args = args.into_iter();
    let mut options = HashMap::new();
    while let Some(flag) = args.next() {
        if options.contains_key(&flag) {
            return Err(invalid("参数不能重复"));
        }
        let value = if flag == "--once" && allow_once {
            String::new()
        } else if flag == "--request-id" || required.contains(&flag.as_str()) {
            args.next()
                .filter(|s| flag == "--request-id" || !s.starts_with("--"))
                .ok_or_else(|| invalid("缺少参数值"))?
        } else {
            return Err(invalid("未知参数"));
        };
        options.insert(flag, value);
    }
    if required.iter().any(|key| !options.contains_key(*key)) {
        return Err(invalid("缺少必需参数"));
    }
    Ok(options)
}

pub async fn pool() -> Result<PgPool, AppError> {
    let cfg = AppConfig::from_env().map_err(|_| AppError::Unavailable {
        code: "CONFIG_UNAVAILABLE",
        message: "维护配置不可用".into(),
        retryable: false,
    })?;
    connect_pg_pool(&cfg.database_url, 2)
        .await
        .map_err(|_| AppError::Unavailable {
            code: "DATABASE_UNAVAILABLE",
            message: "维护数据库不可用".into(),
            retryable: true,
        })
}

pub fn finish<T: Serialize>(result: Result<T, AppError>, request_id: &str) -> ExitCode {
    let error = match result {
        Ok(value) => {
            if let Ok(line) = serde_json::to_string(&value)
                && writeln!(std::io::stdout().lock(), "{line}").is_ok()
            {
                return ExitCode::SUCCESS;
            }
            AppError::Internal("无法输出维护结果".into())
        }
        Err(error) => error,
    };
    let response = error.to_response(request_id);
    let _ = writeln!(
        std::io::stderr().lock(),
        "{}",
        json!({"code": response.code, "message": response.message, "request_id": response.request_id})
    );
    ExitCode::FAILURE
}
