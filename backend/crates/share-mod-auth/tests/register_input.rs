use serde_json::{Value, json};
use share_mod_auth::registration::RegisterRequest;

fn wire() -> Value {
    json!({"username":"Research_01", "display_name":"研究员", "email":"Study.Name+Lab@EXAMPLE.org", "password":"样".repeat(12)})
}

fn accepts(field: &str, value: &str) -> bool {
    let mut doc = wire();
    doc[field] = json!(value);
    serde_json::from_value::<RegisterRequest>(doc).is_ok()
}

#[test]
fn schema_checks_required_fields_and_types() {
    for field in ["username", "display_name", "email", "password"] {
        let mut doc = wire();
        doc.as_object_mut().unwrap().remove(field);
        let parsed = serde_json::from_value::<RegisterRequest>(doc);
        if field == "display_name" {
            assert_eq!(parsed.unwrap().display_name(), "Research_01");
        } else {
            assert!(parsed.is_err());
        }
        for bad_type in [Value::Null, json!(true)] {
            let mut doc = wire();
            doc[field] = bad_type;
            assert!(serde_json::from_value::<RegisterRequest>(doc).is_err());
        }
    }
    for unknown in ["role", "is_admin", "public_id"] {
        let mut doc = wire();
        doc[unknown] = json!(true);
        assert!(serde_json::from_value::<RegisterRequest>(doc).is_err());
    }
}

#[test]
fn username_uses_ascii_grammar_and_preserves_display_case() {
    for good in ["a_0", &"Z".repeat(32)] {
        assert!(accepts("username", good));
    }
    for bad in [
        "",
        "ab",
        "1abc",
        "_abc",
        "a-b",
        "a中b",
        "abc ",
        &"x".repeat(33),
    ] {
        assert!(!accepts("username", bad));
    }
    assert_eq!(
        serde_json::from_value::<RegisterRequest>(wire())
            .unwrap()
            .username(),
        "Research_01"
    );
}

#[test]
fn password_counts_scalars_without_trimming_or_truncation() {
    for size in [12, 128] {
        assert!(accepts("password", &"研".repeat(size)));
    }
    for size in [11, 129] {
        assert!(!accepts("password", &"研".repeat(size)));
    }
    let mut doc = wire();
    let spaced = format!(" {} ", "研".repeat(10));
    doc["password"] = json!(spaced);
    let parsed: RegisterRequest = serde_json::from_value(doc).unwrap();
    assert!(parsed.password_for_hashing() == spaced);
    let mut doc = wire();
    doc["username"] = json!("a".repeat(12));
    doc["password"] = doc["username"].clone();
    assert!(serde_json::from_value::<RegisterRequest>(doc).is_err());
}

#[test]
fn display_name_counts_unicode_and_defaults_blank_values() {
    for good in ["中", &"研".repeat(80)] {
        assert!(accepts("display_name", good));
    }
    for blank in ["", " \t "] {
        let mut doc = wire();
        doc["display_name"] = json!(blank);
        assert_eq!(
            serde_json::from_value::<RegisterRequest>(doc)
                .unwrap()
                .display_name(),
            "Research_01"
        );
    }
    for bad in ["a\0b", &"研".repeat(81)] {
        assert!(!accepts("display_name", bad));
    }
}

#[test]
fn email_separates_delivery_address_from_case_insensitive_uniqueness_key() {
    let mut doc = wire();
    doc["email"] = json!("  Study.Name+Lab@BÜCHER.Example  ");
    let parsed: RegisterRequest = serde_json::from_value(doc).unwrap();
    assert_eq!(parsed.email(), "Study.Name+Lab@xn--bcher-kva.example");
    assert_eq!(
        parsed.email_normalized(),
        "study.name+lab@xn--bcher-kva.example"
    );
}

#[test]
fn email_enforces_wire_and_canonical_length_and_rejects_malformed_mailboxes() {
    let at_limit = format!(
        "{}@{}.{}.{}",
        "a".repeat(64),
        "x".repeat(63),
        "y".repeat(63),
        "z".repeat(61)
    );
    assert_eq!(at_limit.len(), 254);
    assert!(accepts("email", &at_limit));
    assert!(!accepts("email", &format!("{at_limit}z")));
    // 14 × bücher → 14 × xn--bcher-kva; normalizing crosses 254 characters.
    let expanded = format!("{}@{}", "a".repeat(63), ["bücher"; 14].join("."));
    assert!(expanded.chars().count() < 254);
    assert!(!accepts("email", &expanded));
    for bad in [
        "missing-at",
        "@example.org",
        "a@",
        "a@@example.org",
        "a..b@example.org",
        "a@two..labels",
        "a@-label.org",
        "A <a@example.org>",
        "a\r\nBcc:x@example.org",
    ] {
        assert!(!accepts("email", bad));
    }
}

#[test]
fn address_literals_are_validated_without_dns_rewriting() {
    assert!(accepts("email", "a@[127.0.0.1]"));
    assert!(accepts("email", "a@[IPv6:2001:db8::1]"));
    assert!(!accepts("email", "a@[300.0.0.1]"));
    assert!(!accepts("email", "a@[IPv6:not-an-address]"));
}
