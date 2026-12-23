use super::*;
use crate::input::{EmailChallenge, VerifyEmail};
use axum::http::StatusCode;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
};
use rand::{Rng, rngs::OsRng};
use share_domain::AccountId;
use share_storage::{AppConfig, complete_idempotency_in_tx};
use std::{net::IpAddr, time::Duration};

const REQUEST: &str = "request_email_challenge";
const VERIFY: &str = "verify_email_challenge";

fn unavailable() -> AppError {
    AppError::Unavailable {
        code: "CHANNEL_UNAVAILABLE",
        message: "机构邮箱验证渠道未就绪".into(),
        retryable: false,
    }
}

fn conflict(code: &'static str, message: &str) -> AppError {
    AppError::Conflict {
        code,
        message: message.into(),
    }
}

fn check_claim(row: &LockedClaim, evidence: i64) -> Result<(), AppError> {
    if row.evidence_version != evidence {
        return Err(conflict("VERSION_CONFLICT", "材料已更新，请重新验证"));
    }
    if row.control_channel != "email"
        || !matches!(
            row.claim_status.as_str(),
            "submitted" | "verifying" | "needs_supplement"
        )
    {
        return Err(conflict("STATE_CONFLICT", "申请当前无法使用机构邮箱验证"));
    }
    Ok(())
}

fn mac(config: &AppConfig, purpose: &[u8], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(config.app_secret.as_bytes()).expect("valid HMAC key");
    mac.update(purpose);
    for part in parts {
        mac.update(part);
    }
    mac
}

async fn deliver(config: &AppConfig, target: &str, code: &str) -> Result<(), AppError> {
    let host = config.smtp_host.as_deref().ok_or_else(unavailable)?;
    let port = config.smtp_port.ok_or_else(unavailable)?;
    let sender = config.smtp_from.as_deref().ok_or_else(unavailable)?;
    let mut transport = if config.smtp_tls_enabled {
        if port == 465 {
            AsyncSmtpTransport::<Tokio1Executor>::relay(host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)
        }
        .map_err(|_| unavailable())?
    } else if matches!(config.app_env.as_str(), "development" | "test")
        && config.smtp_password.is_none()
    {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
    } else {
        return Err(unavailable());
    };
    if let Some(password) = &config.smtp_password {
        let username = config.smtp_login_username(sender);
        transport = transport.credentials(Credentials::new(username, password.clone()));
    } else if !matches!(config.app_env.as_str(), "development" | "test") {
        return Err(unavailable());
    }
    let sender_addr: lettre::Address = sender.parse().map_err(|_| unavailable())?;
    let from_box = Mailbox::new(Some("SHARE 学术成果共享平台".into()), sender_addr);
    let plain_body = format!(
        "SHARE 学术成果共享平台 · 学者门户机构邮箱验证\r\n\r\nSHARE verification code: {code}\r\n验证码 5 分钟内有效，请勿向他人泄露。\r\n"
    );
    let html_body = format!(
        concat!(
            "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">",
            "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1.0\">",
            "<title>SHARE 机构邮箱验证码</title></head>",
            "<body style=\"margin:0;padding:0;background-color:#f4f6f5;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','PingFang SC','Microsoft YaHei',sans-serif;color:#111816;\">",
            "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" style=\"background-color:#f4f6f5;padding:32px 16px;\">",
            "<tr><td align=\"center\">",
            "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" style=\"max-width:560px;background-color:#ffffff;border:1px solid #e2e8e5;border-radius:12px;overflow:hidden;\">",
            "<tr><td style=\"background-color:#0f5142;padding:20px 28px;\">",
            "<div style=\"font-size:16px;font-weight:700;letter-spacing:0.6px;color:#ffffff;\">SHARE</div>",
            "<div style=\"font-size:12px;color:#cce3dc;margin-top:2px;\">学术成果共享平台 · 学者门户认领</div>",
            "</td></tr>",
            "<tr><td style=\"padding:28px 28px 24px 28px;\">",
            "<h1 style=\"margin:0 0 12px 0;font-size:20px;line-height:1.4;font-weight:600;color:#111816;\">机构邮箱验证码</h1>",
            "<p style=\"margin:0 0 20px 0;font-size:14px;line-height:1.7;color:#4a5954;\">您正在 SHARE 平台验证学者机构邮箱归属，请在页面中输入下方 6 位验证码：</p>",
            "<div style=\"margin:0 0 20px 0;padding:18px 16px;text-align:center;background-color:#f4f7f6;border:1px solid #d5e2dd;border-radius:8px;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:30px;font-weight:700;letter-spacing:8px;color:#0f5142;\">{code}</div>",
            "<p style=\"margin:0;font-size:13px;color:#6e7d77;\">验证码 <strong>5 分钟</strong> 内有效，请勿向他人泄露。</p>",
            "</td></tr>",
            "<tr><td style=\"padding:16px 28px 20px 28px;border-top:1px solid #edf1ef;background-color:#fafcfb;\">",
            "<p style=\"margin:0;font-size:12px;line-height:1.6;color:#6e7d77;\">若非您本人发起学者认领，请直接忽略此邮件。</p>",
            "</td></tr>",
            "</table></td></tr></table></body></html>"
        ),
        code = code
    );
    let message = Message::builder()
        .from(from_box)
        .to(target.parse().map_err(|_| unavailable())?)
        .subject("SHARE 机构邮箱验证码")
        .multipart(MultiPart::alternative_plain_html(plain_body, html_body))
        .map_err(|_| unavailable())?;
    transport
        .port(port)
        .timeout(Some(Duration::from_secs(8)))
        .build()
        .send(message)
        .await
        .map_err(|_| AppError::Unavailable {
            code: "UPSTREAM_UNAVAILABLE",
            message: "机构邮箱验证码发送失败，请稍后重试".into(),
            retryable: true,
        })?;
    Ok(())
}

impl ClaimWriter<'_> {
    async fn email_domain(
        &self,
        tx: &mut PgTx<'_>,
        claim: i64,
        address: &str,
    ) -> Result<(), AppError> {
        let domain = address
            .rsplit_once('@')
            .map(|(_, domain)| domain)
            .unwrap_or_default();
        let allowed:bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM claim_applications c JOIN contributions p ON p.scholar_id=c.scholar_id AND p.status='confirmed'
            JOIN organization_email_domains d ON d.organization_id=p.affiliation_org_id WHERE c.id=$1 AND d.status='active' AND d.domain=$2)")
            .bind(claim).bind(domain).fetch_one(&mut **tx).await.map_err(db)?;
        if !allowed {
            return Err(AppError::Unprocessable {
                code: "DOMAIN_NOT_ALLOWED",
                message: "该域名未登记为学者所属机构域名，可选 ORCID 或人工核实".into(),
            });
        }
        Ok(())
    }

    async fn check_rate(&self, tx: &mut PgTx<'_>, claim: i64, tag: &str) -> Result<(), AppError> {
        for lock in [
            format!("claim-email-account:{}", self.actor.account_db_id),
            format!("claim-email-ip:{tag}"),
        ] {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(lock)
                .execute(&mut **tx)
                .await
                .map_err(db)?;
        }
        let delay:i64=sqlx::query_scalar("WITH account_times AS (SELECT created_at FROM claim_email_challenges WHERE account_id=$1 ORDER BY created_at DESC LIMIT 5),
            ip_times AS (SELECT created_at FROM audit_logs WHERE operation_id='reserve_email_code' AND details->>'ip_tag'=$2 AND created_at>clock_timestamp()-interval '1 hour' ORDER BY created_at DESC LIMIT 20)
            SELECT ceil(extract(epoch FROM greatest((SELECT max(created_at)+interval '60 seconds' FROM account_times),
            (SELECT min(created_at)+interval '1 hour' FROM account_times HAVING count(*)=5),
            (SELECT min(created_at)+interval '1 hour' FROM ip_times HAVING count(*)=20),clock_timestamp())-clock_timestamp()))::bigint")
            .bind(self.actor.account_db_id).bind(tag).bind(claim).fetch_one(&mut **tx).await.map_err(db)?;
        if delay > 0 {
            return Err(AppError::RateLimited {
                message: "验证码发送过于频繁".into(),
                retry_after_seconds: delay as u64,
            });
        }
        Ok(())
    }

    pub(crate) async fn send_code(
        &self,
        id: ClaimId,
        input: &EmailChallenge,
        source: IpAddr,
        record: i64,
    ) -> Result<Value, AppError> {
        let config = &self.state.config;
        if !config.capabilities().claim_email {
            return Err(unavailable());
        }
        let mut tx = self.state.pool.begin().await.map_err(db)?;
        let row = self.lock_owned(&mut tx, id).await?;
        check_claim(&row, input.evidence_version)?;
        let address = input.email.as_str();
        self.email_domain(&mut tx, row.id, address).await?;
        let tag = self
            .email_tag(id, ControlChannel::Email, Some(&input.email))
            .expect("email supplied");
        if !self.matches_email_tag(&mut tx, id, &row, &tag).await? {
            return Err(conflict("VERSION_CONFLICT", "请先补正申请中的机构邮箱"));
        }
        let ip_tag = hex::encode(
            mac(
                config,
                b"claim-ip-v1\0",
                &[source.to_canonical().to_string().as_bytes()],
            )
            .finalize()
            .into_bytes(),
        );
        self.check_rate(&mut tx, row.id, &ip_tag).await?;
        let challenge = Uuid::new_v4();
        let code = format!("{:06}", OsRng.gen_range(0..1_000_000));
        let digest = hex::encode(
            mac(
                config,
                b"claim-code-v1\0",
                &[challenge.as_bytes(), code.as_bytes()],
            )
            .finalize()
            .into_bytes(),
        );
        let expires:DateTime<Utc>=sqlx::query_scalar("INSERT INTO claim_email_challenges(public_id,claim_id,account_id,evidence_version,target_email,code_hmac,expires_at,invalidated_at)
            VALUES($1,$2,$3,$4,$5,$6,clock_timestamp()+interval '5 minutes',clock_timestamp()) RETURNING expires_at")
            .bind(challenge).bind(row.id).bind(self.actor.account_db_id).bind(row.evidence_version).bind(address).bind(digest).fetch_one(&mut *tx).await.map_err(db)?;
        self.audit(
            &mut tx,
            Change {
                operation: "reserve_email_code",
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: Some(row.version),
                after: Some(row.version),
                failure: None,
                details: json!({"ip_tag":ip_tag}),
            },
        )
        .await?;
        tx.commit().await.map_err(db)?;
        deliver(config, address, &code).await?;

        let mut tx = self.state.pool.begin().await.map_err(db)?;
        let row = self.lock_owned(&mut tx, id).await?;
        check_claim(&row, input.evidence_version)?;
        let activated=sqlx::query("UPDATE claim_email_challenges SET invalidated_at=NULL WHERE public_id=$1 AND expires_at>clock_timestamp()
            AND id=(SELECT max(id) FROM claim_email_challenges WHERE claim_id=$2)").bind(challenge).bind(row.id).execute(&mut *tx).await.map_err(db)?;
        if activated.rows_affected() != 1 {
            return Err(conflict("STATE_CONFLICT", "验证码已失效，请重新发送"));
        }
        sqlx::query("UPDATE claim_email_challenges SET invalidated_at=clock_timestamp() WHERE claim_id=$1 AND public_id<>$2 AND invalidated_at IS NULL AND consumed_at IS NULL").bind(row.id).bind(challenge).execute(&mut *tx).await.map_err(db)?;
        let version:i64=sqlx::query_scalar("UPDATE claim_applications SET version=version+(claim_status<>'verifying' OR control_status<>'unverified')::int,claim_status='verifying',control_status='unverified',updated_at=clock_timestamp() WHERE id=$1 RETURNING version").bind(row.id).fetch_one(&mut *tx).await.map_err(db)?;
        self.audit(
            &mut tx,
            Change {
                operation: REQUEST,
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: Some(row.version),
                after: Some(version),
                failure: None,
                details: json!({"evidence_version":row.evidence_version}),
            },
        )
        .await?;
        let body = json!({"challenge_id":challenge,"expires_at":expires,"retry_after_seconds":60});
        complete_idempotency_in_tx(&mut tx, record, 200, &body).await?;
        tx.commit().await.map_err(db)?;
        Ok(body)
    }

    pub(crate) async fn verify_code(
        &self,
        tx: &mut PgTx<'_>,
        id: ClaimId,
        input: &VerifyEmail,
    ) -> Result<(StatusCode, WriteResult<Value>), AppError> {
        if !self.state.config.capabilities().claim_email {
            return Err(unavailable());
        }
        let row = self.lock_owned(tx, id).await?;
        check_claim(&row, input.evidence_version)?;
        let (digest,address,used,expired):(String,String,bool,bool)=sqlx::query_as("SELECT code_hmac,target_email,consumed_at IS NOT NULL OR invalidated_at IS NOT NULL OR attempts>=5,expires_at<=clock_timestamp()
            FROM claim_email_challenges WHERE public_id=$1 AND claim_id=$2 AND account_id=$3 AND evidence_version=$4 FOR UPDATE")
            .bind(input.challenge_id).bind(row.id).bind(self.actor.account_db_id).bind(row.evidence_version).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||conflict("STATE_CONFLICT","验证码记录无效"))?;
        if used {
            return Err(conflict("STATE_ALREADY_USED", "验证码已失效"));
        }
        if expired {
            return Err(AppError::Gone {
                code: "CHALLENGE_EXPIRED",
                message: "验证码已到期".into(),
            });
        }
        self.email_domain(tx, row.id, &address).await?;
        let digest =
            hex::decode(digest).map_err(|_| AppError::Internal("验证码记录异常".into()))?;
        if mac(
            &self.state.config,
            b"claim-code-v1\0",
            &[input.challenge_id.as_bytes(), input.code.as_bytes()],
        )
        .verify_slice(&digest)
        .is_err()
        {
            sqlx::query("UPDATE claim_email_challenges SET attempts=attempts+1,invalidated_at=CASE WHEN attempts=4 THEN clock_timestamp() END WHERE public_id=$1").bind(input.challenge_id).execute(&mut **tx).await.map_err(db)?;
            let error = AppError::Unprocessable {
                code: "WRONG_CODE",
                message: "验证码有误".into(),
            };
            self.audit(
                tx,
                Change {
                    operation: VERIFY,
                    target_kind: object_kind::CLAIM,
                    target: id.0,
                    before: Some(row.version),
                    after: Some(row.version),
                    failure: Some("WRONG_CODE"),
                    details: json!({}),
                },
            )
            .await?;
            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                WriteResult::Applied(json!(error.to_response(self.request_id))),
            ));
        }
        let consumed=sqlx::query("UPDATE claim_email_challenges SET consumed_at=clock_timestamp() WHERE public_id=$1 AND expires_at>clock_timestamp()").bind(input.challenge_id).execute(&mut **tx).await.map_err(db)?;
        if consumed.rows_affected() != 1 {
            return Err(AppError::Gone {
                code: "CHALLENGE_EXPIRED",
                message: "验证码已到期".into(),
            });
        }
        sqlx::query("INSERT INTO control_proofs(claim_id,account_id,evidence_version,channel,summary,verified_at,expires_at) VALUES($1,$2,$3,'email',$4,statement_timestamp(),statement_timestamp()+interval '168 hours')").bind(row.id).bind(self.actor.account_db_id).bind(row.evidence_version).bind(json!({"source":"institution_email","domain":address.rsplit_once('@').map(|(_,domain)|domain)})).execute(&mut **tx).await.map_err(db)?;
        sqlx::query("UPDATE claim_applications SET version=version+1,claim_status='pending_review',control_status='verified',reason=NULL,updated_at=clock_timestamp() WHERE id=$1").bind(row.id).execute(&mut **tx).await.map_err(db)?;
        self.audit(
            tx,
            Change {
                operation: VERIFY,
                target_kind: object_kind::CLAIM,
                target: id.0,
                before: Some(row.version),
                after: Some(row.version + 1),
                failure: None,
                details: json!({"evidence_version":row.evidence_version}),
            },
        )
        .await?;
        let reviewers:Vec<Uuid>=sqlx::query_scalar("SELECT public_id FROM accounts WHERE status='active' AND is_admin AND id<>$1 ORDER BY id").bind(self.actor.account_db_id).fetch_all(&mut **tx).await.map_err(db)?;
        let event_id = Uuid::new_v4();
        for reviewer in reviewers {
            self.state
                .tx_services
                .notification
                .enqueue_in_app_and_email(
                    tx,
                    NotificationEnqueueInput {
                        recipient_account_id: AccountId(reviewer),
                        event_id,
                        template_code: "claim_pending_review".into(),
                        target_kind: Some(object_kind::CLAIM.into()),
                        target_public_id: Some(id.0),
                        summary: "认领申请待审核".into(),
                        enqueue_email: true,
                    },
                )
                .await?;
        }
        Ok((
            StatusCode::OK,
            WriteResult::Applied(json!(get(tx, self.actor, id).await?)),
        ))
    }
}
