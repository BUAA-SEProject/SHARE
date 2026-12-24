use axum::http::{StatusCode, Uri};
use chrono::DateTime;
use serde_json::json;
use share_domain::AccountId;
use share_mod_auth::admin_inputs::*;
use uuid::Uuid;

fn query(s: &str) -> Result<AccountListParams, share_core::AppError> {
    AccountListParams::from_uri(&format!("/admin/accounts?{s}").parse::<Uri>().unwrap())
}

#[test]
fn list_uses_real_uri_decoder_and_default_page_size() {
    let params = query("").unwrap();
    assert_eq!(params.page_size, 20);
    assert!(params.q.is_none() && params.status.is_none() && params.cursor.is_none());
    for (input, expected) in [
        ("pending", AccountFilter::Pending),
        ("active", AccountFilter::Active),
        ("disabled", AccountFilter::Disabled),
    ] {
        let p = query(&format!("q=%E7%A0%94%E7%A9%B6&status={input}&page_size=50")).unwrap();
        assert_eq!(p.q.as_deref(), Some("研究"));
        assert_eq!(p.status, Some(expected));
        assert_eq!(p.page_size, 50);
    }
    assert!(matches!(
        query("role=admin").unwrap().role,
        Some(Role::Admin)
    ));
    assert!(matches!(query("role=user").unwrap().role, Some(Role::User)));
    assert_eq!(query("page_size=1").unwrap().page_size, 1);
    assert!(query(&format!("q={}", "%E7%A0%94".repeat(200))).is_ok());
    for bad in [
        "page_size=0",
        "page_size=51",
        "page_size=-1",
        "page_size=1.5",
        "page_size=1&page_size=2",
        "status=deleted",
        "role=unknown",
        "q=%00",
        &format!("q={}", "%E7%A0%94".repeat(201)),
    ] {
        assert_eq!(
            query(bad).err().unwrap().status_code(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}

#[test]
fn keyset_cursor_preserves_postgres_precision_and_public_id() {
    let cursor = AccountCursor {
        created_at: DateTime::from_timestamp_micros(1_733_333_333_123_456).unwrap(),
        id: AccountId::new(),
    };
    let encoded = cursor.encode();
    assert_eq!(
        query(&format!("cursor={encoded}")).unwrap().cursor,
        Some(cursor)
    );
    for broken in [
        String::new(),
        "0".into(),
        format!("{encoded}="),
        format!("__{}", &encoded[2..]),
    ] {
        let e = query(&format!("cursor={broken}")).err().unwrap();
        assert_eq!(e.status_code(), StatusCode::BAD_REQUEST);
        assert_eq!(e.to_response("test").code, "INVALID_CURSOR");
    }
}

#[test]
fn path_accepts_only_canonical_lowercase_public_uuid() {
    let id = Uuid::from_u128(0xabcdef1234567890abcdef1234567890);
    assert_eq!(
        serde_json::from_value::<AccountPath>(json!({"account_id":id}))
            .unwrap()
            .account_id,
        AccountId(id)
    );
    for bad in [
        id.to_string().to_uppercase(),
        id.simple().to_string(),
        id.braced().to_string(),
        "123".into(),
    ] {
        assert!(serde_json::from_value::<AccountPath>(json!({"account_id":bad})).is_err());
    }
    assert!(serde_json::from_value::<AccountPath>(json!({"account_id":id,"id":1})).is_err());
}

#[test]
fn status_update_validates_existing_version_target_and_reason() {
    let body = json!({"status":"disabled","expected_version":1,"reason":"复核"});
    for (status, expected) in [
        ("disabled", TargetStatus::Disabled),
        ("active", TargetStatus::Active),
    ] {
        let mut v = body.clone();
        v["status"] = json!(status);
        v["reason"] = json!("研".repeat(1000));
        let parsed: SetAccountStatusRequest = serde_json::from_value(v).unwrap();
        assert_eq!(parsed.status(), expected);
        assert_eq!(parsed.expected_version(), 1);
        assert_eq!(parsed.reason().chars().count(), 1000);
    }
    for (key, value) in [
        ("expected_version", json!(0)),
        ("expected_version", json!(-1)),
        ("expected_version", json!(1.5)),
        ("expected_version", json!("1")),
        ("status", json!("pending")),
        ("reason", json!(" ")),
        ("reason", json!("x\0y")),
        ("reason", json!("研".repeat(1001))),
        ("is_admin", json!(true)),
    ] {
        let mut v = body.clone();
        v[key] = value;
        assert!(serde_json::from_value::<SetAccountStatusRequest>(v).is_err());
    }
    for key in ["status", "expected_version", "reason"] {
        let mut v = body.clone();
        v.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<SetAccountStatusRequest>(v).is_err());
    }
    assert!(serde_json::from_value::<SetAccountStatusRequest>(json!([1, "active", "ok"])).is_err());
}
