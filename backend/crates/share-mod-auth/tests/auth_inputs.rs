use serde::de::DeserializeOwned;
use serde_json::{Value, error::Category, json};
use share_mod_auth::{auth_inputs::*, registration::RegisterRequest};

// All inputs are synthetic and generated locally. Failed assertions never print a body.
fn shape<T: DeserializeOwned>(valid: Value) {
    let read = |text: &str| serde_json::from_str::<T>(text);
    assert!(read(&valid.to_string()).is_ok());
    let obj = valid.as_object().unwrap();
    let keys: Vec<_> = obj.keys().collect();
    let extra = "never-copy-this-input-marker";
    let mut bad = valid.clone();
    bad[extra] = json!(extra);
    let mut cases = vec![
        bad.to_string(),
        json!(obj.values().collect::<Vec<_>>()).to_string(),
        json!(extra).to_string(),
    ];
    for key in keys {
        let mut missing = valid.clone();
        missing.as_object_mut().unwrap().remove(key);
        cases.push(missing.to_string());
        for wrong in [
            Value::Null,
            json!(false),
            json!([extra]),
            json!({extra: extra}),
        ] {
            let mut invalid = valid.clone();
            invalid[key] = wrong;
            cases.push(invalid.to_string());
        }
        let original = valid.to_string();
        cases.push(format!(r#"{{"{key}":{},{}"#, obj[key], &original[1..]));
    }
    for invalid in cases {
        let err = read(&invalid).err().expect("must reject invalid shape");
        assert_eq!(err.classify(), Category::Data);
        assert!(err.to_string().starts_with("invalid request fields"));
        assert!(!err.to_string().contains(extra));
    }
    for malformed in ["{", r#"{"email":}"#, r#"{"email":1,}"#] {
        let err = read(malformed).err().expect("must reject malformed JSON");
        assert!(err.is_eof() || err.is_syntax());
    }
}

#[test]
fn activation_and_recovery_are_strict_objects() {
    shape::<ActivateAccountRequest>(json!({"activation_token":"~".repeat(20)}));
    shape::<RecoveryEmailRequest>(json!({"email":"author@example.org"}));
}

#[test]
fn login_and_password_operations_are_strict_objects() {
    shape::<LoginRequest>(json!({"username":"Author_01","password":"样".repeat(12)}));
    shape::<ChangePasswordRequest>(
        json!({"old_password":" ".repeat(3),"new_password":"样".repeat(12)}),
    );
    shape::<ConfirmPasswordResetRequest>(
        json!({"reset_token":"~".repeat(20),"new_password":"样".repeat(12)}),
    );
}

#[test]
fn registration_uses_the_same_object_boundary() {
    shape::<RegisterRequest>(
        json!({"username":"Author_01","email":"author@example.org","password":"样".repeat(12)}),
    );
    let with_name: RegisterRequest = serde_json::from_value(
        json!({"username":"Author_01","email":"author@example.org","display_name":"作者","password":"样".repeat(12)}),
    )
    .unwrap();
    assert_eq!(with_name.display_name(), "作者");
}

#[test]
fn recovery_matches_registration_key_and_email_rejections() {
    for raw in [
        "  A.B+Lab@BÜCHER.Example  ",
        "a.b+lab@xn--bcher-kva.example",
    ] {
        let recovery: RecoveryEmailRequest = serde_json::from_value(json!({"email":raw})).unwrap();
        let register: RegisterRequest = serde_json::from_value(json!({"username":"Author_01","email":raw,"display_name":"作者","password":"样".repeat(12)})).unwrap();
        assert_eq!(recovery.email_normalized(), "a.b+lab@xn--bcher-kva.example");
        assert_eq!(recovery.email_normalized(), register.email_normalized());
    }
    for bad in [
        String::new(),
        "a..b@example.org".into(),
        format!("{}@{}", "a".repeat(63), ["bücher"; 14].join(".")),
    ] {
        assert!(serde_json::from_value::<RecoveryEmailRequest>(json!({"email":bad})).is_err());
    }
}

#[test]
fn token_kinds_are_not_interchangeable_and_values_are_not_rewritten() {
    let opaque = format!(" {} ", "~".repeat(20));
    let activation: ActivateAccountRequest =
        serde_json::from_value(json!({"activation_token":opaque})).unwrap();
    let reset: ConfirmPasswordResetRequest =
        serde_json::from_value(json!({"reset_token":opaque,"new_password":"样".repeat(12)}))
            .unwrap();
    assert!(activation.token_for_lookup() == opaque && reset.token_for_lookup() == opaque);
    assert!(
        serde_json::from_value::<ActivateAccountRequest>(json!({"activation_token":""})).is_err()
    );
    assert!(
        serde_json::from_value::<ConfirmPasswordResetRequest>(
            json!({"reset_token":"","new_password":"样".repeat(12)})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<ActivateAccountRequest>(json!({"reset_token":opaque})).is_err()
    );
    assert!(
        serde_json::from_value::<ConfirmPasswordResetRequest>(
            json!({"activation_token":opaque,"new_password":"样".repeat(12)})
        )
        .is_err()
    );
}

#[test]
fn login_username_uses_di02_without_mutating_login_proof() {
    let candidate = format!(" {} ", "研".repeat(10));
    for good in ["Ab_", &"Z".repeat(32)] {
        let parsed: LoginRequest =
            serde_json::from_value(json!({"username":good,"password":candidate})).unwrap();
        assert_eq!(parsed.username(), good);
        assert!(parsed.password_for_verification() == candidate);
    }
    for bad in ["", "aa", "1abc", "a中b", "abc ", &"a".repeat(33)] {
        assert!(
            serde_json::from_value::<LoginRequest>(json!({"username":bad,"password":candidate}))
                .is_err()
        );
    }
}

#[test]
fn length_policy_applies_to_login_and_new_passwords_but_not_old_proof() {
    for (count, allowed) in [(11, false), (12, true), (128, true), (129, false)] {
        let candidate = "研".repeat(count);
        assert_eq!(
            serde_json::from_value::<LoginRequest>(
                json!({"username":"Author_01","password":candidate})
            )
            .is_ok(),
            allowed
        );
        assert_eq!(
            serde_json::from_value::<ChangePasswordRequest>(
                json!({"old_password":"","new_password":candidate})
            )
            .is_ok(),
            allowed
        );
        assert_eq!(
            serde_json::from_value::<ConfirmPasswordResetRequest>(
                json!({"reset_token":"~".repeat(20),"new_password":candidate})
            )
            .is_ok(),
            allowed
        );
    }
    for old in [String::new(), "  ".into(), "研".repeat(129)] {
        let parsed: ChangePasswordRequest =
            serde_json::from_value(json!({"old_password":old,"new_password":"样".repeat(12)}))
                .unwrap();
        assert!(parsed.old_password_for_verification() == old);
    }
}

#[test]
fn new_password_requires_trusted_account_name_and_preserves_spaces() {
    let account = "A".repeat(12);
    let spaced = format!(" {} ", "研".repeat(10));
    for candidate in [&account, &spaced] {
        let change: ChangePasswordRequest =
            serde_json::from_value(json!({"old_password":"","new_password":candidate})).unwrap();
        let reset: ConfirmPasswordResetRequest =
            serde_json::from_value(json!({"reset_token":"~".repeat(20),"new_password":candidate}))
                .unwrap();
        let expected = (candidate != &account).then_some(candidate.as_str());
        assert!(
            change.new_password_for(&account) == expected
                && reset.new_password_for(&account) == expected
        );
    }
    assert!(
        serde_json::from_value::<ChangePasswordRequest>(
            json!({"old_password":"","new_password":spaced,"username":"Other"})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<ConfirmPasswordResetRequest>(
            json!({"reset_token":"~".repeat(20),"new_password":spaced,"username":"Other"})
        )
        .is_err()
    );
}
