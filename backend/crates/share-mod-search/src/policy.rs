//! 3.5 模块边界（proposal / DI17 / DI19）：
//! - 本模块 5 个 HTTP 操作为 `public` 且 `idempotent: no`：不强制 Idempotency-Key。
//! - HTTP 读路径严禁写入 PostgreSQL 业务权威表。
//! - 可观察写侧仅允许投影消费（`search_projector` Outbox），审计按 DI19 最小化；阶段 A 不实现写侧。

/// 本模块对外 HTTP 操作（与 OpenAPI `operationId` / proposal 表一致）。
pub const HTTP_OPERATIONS: &[&str] = &[
    "search_achievements",
    "search_scholars",
    "get_achievement",
    "get_scholar",
    "list_scholar_achievements",
];

/// 契约：鉴权均为 public。
pub const HTTP_AUTH: &str = "public";

/// 契约：幂等均为 no（不消费 Idempotency-Key）。
pub const HTTP_IDEMPOTENT: &str = "no";

/// Outbox 消费者名（写侧仅此路径；阶段 B 投影 tick 使用）。
pub const SEARCH_PROJECTOR_CONSUMER: &str = "search_projector";

/// HTTP 读路径是否允许写业务权威表（永远否）。
pub const HTTP_MAY_WRITE_AUTHORITY_TABLES: bool = false;

/// 是否在 HTTP 读路径强制 Idempotency-Key（永远否）。
pub const HTTP_REQUIRES_IDEMPOTENCY_KEY: bool = false;

/// 审计是否允许出现在纯 HTTP 读路径（否；仅投影消费可记最小审计）。
pub const HTTP_READ_PATH_EMITS_AUDIT: bool = false;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_boundary_matches_proposal_3_5() {
        assert_eq!(HTTP_OPERATIONS.len(), 5);
        assert_eq!(HTTP_AUTH, "public");
        assert_eq!(HTTP_IDEMPOTENT, "no");
        assert_eq!(SEARCH_PROJECTOR_CONSUMER, "search_projector");
        // 边界旗标以编译期常量形式钉死，避免被静默改成 true。
        const {
            assert!(!HTTP_MAY_WRITE_AUTHORITY_TABLES);
            assert!(!HTTP_REQUIRES_IDEMPOTENCY_KEY);
            assert!(!HTTP_READ_PATH_EMITS_AUDIT);
        };
    }
}
