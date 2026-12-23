#[path = "support/smtp.rs"]
mod smtp;

use serde_json::json;
use share_core::AppError;
use share_mod_auth::mail::{
    SmtpAuthMailer, StagedMail, build_activation_url, build_password_reset_url, register_with_mail,
    with_token_mail,
};
use share_mod_auth::rate_limit::{AccountMailBucket, AccountMailOp};
use share_mod_auth::registration::RegisterRequest;
use share_storage::{AppConfig, ensure_initial_schema, sha256_hex};
use smtp::{BASE, IP, Reply, TO, config, counts, peer};
use sqlx::PgPool;
use uuid::Uuid;
use zeroize::Zeroizing;

const INSERT_TOKEN: &str = "INSERT INTO auth_tokens(account_id,token_kind,token_hash,expires_at)
    VALUES ($1,$2,$3,now()+interval '15 minutes')";

fn input() -> RegisterRequest {
    serde_json::from_value(json!({
        "username": "Author_01", "email": TO, "password": Uuid::new_v4().to_string(),
        "display_name": "Author"
    }))
    .unwrap()
}

fn unavailable<T>(result: Result<T, AppError>, expected: &'static str, retry: bool) {
    assert!(
        matches!(result, Err(AppError::Unavailable { code, retryable, .. })
        if code == expected && retryable == retry)
    );
}

#[test]
fn console_links_accept_only_an_http_base_and_one_opaque_query_value() {
    for (build, route) in [
        (build_activation_url as fn(&str, &str) -> _, "activate"),
        (build_password_reset_url, "reset-password"),
    ] {
        for base in [BASE, "http://[::1]:8080/app///"] {
            let url = build(base, "a-Z_0.~").unwrap();
            assert!(
                url == format!(
                    "{}/console/{route}?token=a-Z_0.~",
                    base.trim_end_matches('/')
                )
            );
        }
        for base in [
            "",
            "https://",
            "//host",
            "file://host",
            "javascript:foo",
            "https:///x",
            "https://user@host",
            "https://x:bad",
            "https://x?",
            "https://x/#y",
            "https://x/has space",
            "https://x/\nnext",
            "https://x\\else",
        ] {
            assert!(build(base, "opaque").is_err());
        }
        for token in [
            "", "a b", "a\tb", "a\0b", "a\u{a0}b", "a&b", "a#b", "a?b", "a%26b", "a+b",
        ] {
            assert!(build(BASE, token).is_err());
        }
    }
}

#[sqlx::test(migrations = false)]
async fn closed_channel_never_touches_registration_storage(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    // No call to from_env: these configurations never load the real .env or need a real secret.
    let cases: [fn(&mut AppConfig); 12] = [
        |c| c.smtp_host = None,
        |c| c.smtp_port = None,
        |c| c.smtp_from = None,
        |c| c.public_base_url = None,
        |c| c.public_base_url = Some("https:///missing-host".into()),
        |c| c.smtp_port = Some(0),
        |c| c.smtp_host = Some("localhost:25".into()),
        |c| c.smtp_host = Some("localhost\r\nQUIT".into()),
        |c| c.smtp_from = Some("missing-domain@".into()),
        |c| c.smtp_from = Some("a@example.test\r\nBcc: b@example.test".into()),
        |c| {
            c.app_env = "production".into();
            c.smtp_secret_configured = true;
        },
        |c| {
            c.app_env = "production".into();
            c.smtp_tls_enabled = true;
        },
    ];
    for change in cases {
        let mut cfg = config(1);
        change(&mut cfg);
        unavailable(
            SmtpAuthMailer::from_config(&cfg),
            "CHANNEL_UNAVAILABLE",
            false,
        );
        unavailable(
            register_with_mail(&db, &cfg, input(), None, "closed").await,
            "CHANNEL_UNAVAILABLE",
            false,
        );
    }
    let mut maintenance = config(1);
    maintenance.maintenance_mode = true;
    unavailable(
        register_with_mail(&db, &maintenance, input(), None, "maintenance").await,
        "CHANNEL_UNAVAILABLE",
        false,
    );
    assert_eq!(counts(&db).await, (0, 0, 0));
}

async fn private_audits(db: &PgPool, token: &str) {
    let rows: Vec<String> = sqlx::query_scalar("SELECT to_jsonb(a)::text FROM audit_logs a")
        .fetch_all(db)
        .await
        .unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        assert!(!row.to_lowercase().contains(&TO.to_lowercase()));
        assert!(!row.contains(IP) && !row.contains(token));
    }
}

#[sqlx::test(migrations = false)]
async fn smtp_ack_precedes_commit_duplicate_and_rate_rejections_do_not_send(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let (cfg, wire) = peer(&db, Reply::Accept, "activate").await;
    let ip = Some(IP.parse().unwrap());
    let view = register_with_mail(&db, &cfg, input(), ip, "register-ok")
        .await
        .unwrap();
    let receipt = wire.await.unwrap();
    assert_eq!(receipt.before_ack, (0, 0, 0));
    assert_eq!(counts(&db).await, (1, 1, 1));
    let matched: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM accounts a JOIN auth_tokens t ON t.account_id=a.id
         WHERE a.public_id=$1 AND a.status='pending' AND t.token_kind='activation' AND t.token_hash=$2)",
    )
    .bind(view.id.0)
    .bind(sha256_hex(receipt.token.as_bytes()))
    .fetch_one(&db)
    .await
    .unwrap();
    assert!(matched);
    // The peer has exited. A second SMTP call would fail (503), not return the expected 409/429.
    for _ in 0..4 {
        assert!(matches!(
            register_with_mail(&db, &cfg, input(), ip, "duplicate").await,
            Err(AppError::Conflict {
                code: "DUPLICATE",
                ..
            })
        ));
    }
    assert!(matches!(
        register_with_mail(&db, &cfg, input(), ip, "limited").await,
        Err(AppError::RateLimited { .. })
    ));
    let tally: (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE result='succeeded' AND reason IS NULL AND details->'rate_counted'='true'::jsonb),
                count(*) FILTER (WHERE reason='duplicate' AND details->'rate_counted'='true'::jsonb),
                count(*) FILTER (WHERE reason='rate_limited' AND details->'rate_counted'='false'::jsonb)
         FROM audit_logs WHERE operation_id='register'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(tally, (1, 4, 1));
    assert_eq!(counts(&db).await, (1, 1, 6));
    private_audits(&db, &receipt.token).await;
}

#[sqlx::test(migrations = false)]
async fn rejected_or_lost_data_ack_leaves_only_counted_failure_audit(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    for (idx, reply) in [Reply::Reject, Reply::Disconnect].into_iter().enumerate() {
        let (cfg, wire) = peer(&db, reply, "activate").await;
        let result = register_with_mail(
            &db,
            &cfg,
            input(),
            Some(IP.parse().unwrap()),
            "register-fail",
        )
        .await;
        let receipt = wire.await.unwrap();
        assert_eq!(receipt.before_ack, (0, 0, idx as i64));
        let Err(error) = result else {
            panic!("expected SMTP failure");
        };
        assert!(matches!(
            error,
            AppError::Unavailable { code: "MAIL_DELIVERY_FAILED", retryable: true, message }
                if message == "邮件发送失败，请稍后重试"
        ));
        assert_eq!(counts(&db).await, (0, 0, idx as i64 + 1));
        private_audits(&db, &receipt.token).await;
    }
    let failures: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE operation_id='register' AND result='failed'
         AND actor_kind='system' AND target_kind='account' AND target_public_id IS NULL
         AND reason='smtp_delivery_failed' AND details @> '{\"rate_bucket\":\"account_mail\",\"rate_counted\":true}'::jsonb
         AND length(details->>'email_hash')=64 AND length(details->>'ip_hash')=64",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(failures, 2);
}

#[sqlx::test(migrations = false)]
async fn failed_reissuance_restores_old_token_and_discards_wire_token(db: PgPool) {
    ensure_initial_schema(&db).await.unwrap();
    let account: i64 = sqlx::query_scalar(
        "INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,password_hash)
         VALUES ('Reader','reader','Reader',$1,lower($1),'unused-fixture') RETURNING id",
    )
    .bind(TO)
    .fetch_one(&db)
    .await
    .unwrap();
    for (op, kind, route) in [
        (AccountMailOp::ResendActivation, "activation", "activate"),
        (
            AccountMailOp::RequestPasswordReset,
            "password_reset",
            "reset-password",
        ),
    ] {
        // Simulate expiry of the admission cooldown between independent test cases.
        sqlx::query("UPDATE audit_logs SET created_at=now()-interval '61 seconds'")
            .execute(&db)
            .await
            .unwrap();
        if op == AccountMailOp::RequestPasswordReset {
            // A reset token belongs to an active account, unlike the pending activation case.
            sqlx::query("UPDATE accounts SET status='active' WHERE id=$1")
                .bind(account)
                .execute(&db)
                .await
                .unwrap();
        }
        let old_token = Zeroizing::new(sha256_hex(Uuid::new_v4().as_bytes()));
        let old_hash = sha256_hex(old_token.as_bytes());
        sqlx::query(INSERT_TOKEN)
            .bind(account)
            .bind(kind)
            .bind(&old_hash)
            .execute(&db)
            .await
            .unwrap();
        let before = counts(&db).await;
        let (cfg, wire) = peer(&db, Reply::Reject, route).await;
        let mailer = SmtpAuthMailer::from_config(&cfg).unwrap();
        let key = AccountMailBucket::new(
            &cfg.app_secret,
            &TO.to_lowercase(),
            Some(IP.parse().unwrap()),
        );
        // Test-only issuer, NOT the resend/reset business implementation. Both modifications must roll back.
        let result = with_token_mail(&db, &key, op, "reissue", &mailer, async |tx, _details| {
            let token = Zeroizing::new(sha256_hex(Uuid::new_v4().as_bytes()));
            let changed = sqlx::query(
                "UPDATE auth_tokens SET invalidated_at=now()
                     WHERE account_id=$1 AND token_kind=$2 AND invalidated_at IS NULL",
            )
            .bind(account)
            .bind(kind)
            .execute(&mut **tx)
            .await
            .unwrap();
            assert_eq!(changed.rows_affected(), 1);
            sqlx::query(INSERT_TOKEN)
                .bind(account)
                .bind(kind)
                .bind(sha256_hex(token.as_bytes()))
                .execute(&mut **tx)
                .await
                .unwrap();
            Ok(StagedMail::Deliver {
                recipient: TO.to_owned(),
                token,
                value: (),
            })
        })
        .await;
        unavailable(result, "MAIL_DELIVERY_FAILED", true);
        let receipt = wire.await.unwrap();
        assert_eq!(receipt.before_ack, before);
        assert_eq!(counts(&db).await, (before.0, before.1, before.2 + 1));
        let (old_valid, wire_exists): (bool, bool) = sqlx::query_as(
            "SELECT EXISTS(SELECT 1 FROM auth_tokens WHERE token_hash=$1 AND consumed_at IS NULL
             AND invalidated_at IS NULL AND expires_at>now()), EXISTS(SELECT 1 FROM auth_tokens WHERE token_hash=$2)",
        )
        .bind(&old_hash)
        .bind(sha256_hex(receipt.token.as_bytes()))
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(old_valid && !wire_exists);
        private_audits(&db, &old_token).await;
        private_audits(&db, &receipt.token).await;
    }
}
