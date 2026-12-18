//! 契约错误码集中出口（2.7）：与 OpenAPI / DI20–DI21 对齐。

use axum::extract::rejection::JsonRejection;
use share_core::AppError;

pub fn invalid_argument(message: impl Into<String>) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_ARGUMENT",
        message: message.into(),
    }
}

pub fn invalid_cursor(message: impl Into<String>) -> AppError {
    AppError::BadRequest {
        code: "INVALID_CURSOR",
        message: message.into(),
    }
}

pub fn query_changed(message: impl Into<String>) -> AppError {
    AppError::Conflict {
        code: "QUERY_CHANGED",
        message: message.into(),
    }
}

pub fn cursor_expired(message: impl Into<String>) -> AppError {
    AppError::Gone {
        code: "CURSOR_EXPIRED",
        message: message.into(),
    }
}

pub fn not_found(message: impl Into<String>) -> AppError {
    AppError::NotFound(message.into())
}

pub fn search_backend_unavailable(message: impl Into<String>) -> AppError {
    AppError::Unavailable {
        code: "SEARCH_BACKEND_UNAVAILABLE",
        message: message.into(),
        retryable: true,
    }
}

pub fn map_json_rejection(err: JsonRejection) -> AppError {
    invalid_argument(err.body_text())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_contract_status_codes() {
        assert_eq!(
            invalid_argument("x").status_code(),
            axum::http::StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            invalid_cursor("x").status_code(),
            axum::http::StatusCode::BAD_REQUEST
        );
        assert_eq!(
            query_changed("x").status_code(),
            axum::http::StatusCode::CONFLICT
        );
        assert_eq!(
            cursor_expired("x").status_code(),
            axum::http::StatusCode::GONE
        );
        assert_eq!(
            not_found("x").status_code(),
            axum::http::StatusCode::NOT_FOUND
        );
        assert_eq!(
            search_backend_unavailable("x").status_code(),
            axum::http::StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
