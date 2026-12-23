use serde_json::Value;
use share_domain::AuditResult;
use share_storage::AuditLogInput;

/// Anonymous by default. Never take usernames, email addresses, IPs or credentials as reasons.
pub(crate) fn account_audit<'a>(
    operation_id: &'static str,
    request_id: &'a str,
    reason: Option<&'static str>,
    details: Value,
) -> AuditLogInput<'a> {
    AuditLogInput {
        actor_kind: "system",
        actor_account_db_id: None,
        operator_id: None,
        operation_id,
        target_kind: "account",
        target_public_id: None,
        result: if reason.is_some() {
            AuditResult::Failed
        } else {
            AuditResult::Succeeded
        },
        before_version: None,
        after_version: None,
        reason,
        request_id,
        details,
    }
}

// Free text and caller-supplied correlation IDs must not smuggle an address, PHC string,
// or SHA-256 digest into the audit. Normal operator reasons are retained unchanged.
pub(crate) fn audit_text(text: &str) -> &str {
    let lower = text.to_ascii_lowercase();
    if text.contains(['@', '$'])
        || text
            .split(|c: char| !c.is_ascii_hexdigit())
            .any(|run| run.len() >= 64)
        || [
            "password_hash",
            "secret_hash",
            "token_hash",
            "password=",
            "password:",
            "token=",
            "token:",
            "secret=",
            "bearer ",
        ]
        .iter()
        .any(|&key| lower.contains(key))
    {
        "[redacted]"
    } else {
        text
    }
}
