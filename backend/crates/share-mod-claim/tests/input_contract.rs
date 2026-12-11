use axum::Json;
use chrono::{Duration, Utc};
use serde_json::{Value, from_value, json};
use share_mod_claim::input::{
    CreateClaim, DecideClaim, DecideDispute, EditPortal, EmailChallenge, ListClaims, ListDisputes,
    ManualProof, SupplementClaim, Validate, VerifyEmail, Withdraw, body,
};
use uuid::Uuid;

fn material() -> Value {
    json!({"kind":"institution_page","url":"https://example.edu/people/lin","explanation":"机构页面列出的作者"})
}

#[tokio::test]
async fn json_syntax_and_field_errors_have_distinct_status_codes() {
    use axum::{body::Body, extract::FromRequest, http::Request};
    for (payload, status) in [
        ("{", 400),
        (r#"{"expected_version":"one"}"#, 422),
        (r#"{"expected_version":0}"#, 422),
    ] {
        let request = Request::post("/")
            .header("content-type", "application/json")
            .body(Body::from(payload))
            .unwrap();
        let extracted = Json::<Withdraw>::from_request(request, &()).await;
        let error = body(extracted).err().expect("invalid body");
        assert_eq!(error.status_code().as_u16(), status);
    }
}

fn create_claim() -> Value {
    json!({"scholar_id":Uuid::new_v4(),"control_channel":"manual","materials":[material()]})
}

#[test]
fn claim_rejects_missing_extra_and_null_fields() {
    let base = create_claim();
    assert!(
        from_value::<CreateClaim>(base.clone())
            .unwrap()
            .validate()
            .is_ok()
    );
    for field in ["scholar_id", "control_channel", "materials"] {
        let mut missing = base.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert!(from_value::<CreateClaim>(missing).is_err());
    }
    for field in ["reviewer_id", "email", "multi_portal_reason"] {
        let mut extra = base.clone();
        extra[field] = Value::Null;
        assert!(from_value::<CreateClaim>(extra).is_err());
    }
    let mut attachment = base;
    attachment["materials"][0]["attachment"] = json!("example.pdf");
    assert!(from_value::<CreateClaim>(attachment).is_err());
}

#[test]
fn material_count_url_and_unicode_text_limits() {
    for count in [0, 1, 5, 6] {
        let mut claim = create_claim();
        claim["materials"] = json!(vec![material(); count]);
        let result = body(Ok(Json(from_value::<CreateClaim>(claim).unwrap())));
        assert_eq!(result.is_ok(), (1..=5).contains(&count));
        if let Err(error) = result {
            assert_eq!(error.status_code().as_u16(), 422);
        }
    }
    for (field, value, valid) in [
        ("url", "http://example.edu".to_owned(), false),
        ("url", "https://".to_owned(), false),
        ("explanation", "学".repeat(1000), true),
        ("explanation", "学".repeat(1001), false),
        ("explanation", "  ".to_owned(), false),
    ] {
        let mut claim = create_claim();
        claim["materials"][0][field] = json!(value);
        assert_eq!(
            from_value::<CreateClaim>(claim).unwrap().validate().is_ok(),
            valid
        );
    }
}

#[test]
fn email_channel_requires_an_address_and_normalizes_idna() {
    let mut claim = create_claim();
    claim["control_channel"] = json!("email");
    assert!(
        from_value::<CreateClaim>(claim.clone())
            .unwrap()
            .validate()
            .is_err()
    );
    claim["email"] = json!("  LIN+work@BÜCHER.example  ");
    let normalized: CreateClaim = from_value(claim).unwrap();
    assert!(normalized.validate().is_ok());
    assert_eq!(
        normalized.email.unwrap().as_str(),
        "lin+work@xn--bcher-kva.example"
    );
    assert!(
        from_value::<EmailChallenge>(json!({"email":"missing-domain", "evidence_version":1}))
            .is_err()
    );
}

#[test]
fn manual_evidence_uses_inclusive_24_hour_window() {
    let now = Utc::now();
    let mut proof: ManualProof = from_value(json!({"evidence_version":1,"expected_version":1,
        "contact_method":"institution_public_phone","public_source_url":"https://example.edu/contact",
        "note":"核对公开机构联系方式","checked_at":now})).unwrap();
    for (age, valid) in [
        (Duration::zero(), true),
        (Duration::hours(24), true),
        (Duration::hours(24) + Duration::microseconds(1), false),
        (Duration::microseconds(-1), false),
    ] {
        proof.checked_at = now - age;
        assert_eq!(proof.validate_at(now).is_ok(), valid);
    }
}

#[test]
fn version_and_decision_types_match_each_operation() {
    assert!(
        from_value::<Withdraw>(json!({"expected_version":0}))
            .unwrap()
            .validate()
            .is_err()
    );
    assert!(
        from_value::<DecideDispute>(
            json!({"expected_binding_version":1,"reason":"复核","decision":"approve"})
        )
        .is_err()
    );
    assert!(
        from_value::<DecideClaim>(
            json!({"expected_version":1,"reason":"复核","decision":"revoke"})
        )
        .is_err()
    );
    let supplement: SupplementClaim = from_value(
        json!({"expected_version":1,"control_channel":"email","materials":[material()]}),
    )
    .unwrap();
    assert!(supplement.validate().is_err());
    for (code, valid) in [("000000", true), ("12345", false), ("１２３４５６", false)] {
        let input: VerifyEmail =
            from_value(json!({"evidence_version":1,"challenge_id":Uuid::new_v4(),"code":code}))
                .unwrap();
        assert_eq!(input.validate().is_ok(), valid);
    }
}

#[test]
fn portal_and_page_boundaries_match_contract() {
    let mut portal: EditPortal =
        from_value(json!({"expected_version":1,"biography":"学".repeat(2000),
        "display_topic_ids":[],"ordered_achievement_ids":[]}))
        .unwrap();
    assert!(portal.validate().is_ok());
    portal.biography.push('学');
    assert!(portal.validate().is_err());
    assert_eq!(from_value::<ListClaims>(json!({})).unwrap().page_size, 20);
    for size in [0, 1, 50, 51] {
        let claims: ListClaims = from_value(json!({"page_size":size})).unwrap();
        let disputes: ListDisputes = from_value(json!({"page_size":size})).unwrap();
        assert_eq!(claims.validate().is_ok(), (1..=50).contains(&size));
        assert_eq!(disputes.validate().is_ok(), (1..=50).contains(&size));
    }
}
