use chrono::{DateTime, Utc};
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
};
use share_core::{AppError, AppState};
use share_domain::{
    OutboxConsumer,
    outbox_events::{event_type, object_kind},
};
use share_storage::{AppConfig, StorageError};
use std::time::Duration;
use uuid::Uuid;

const RETRY_SECONDS: [i64; 5] = [60, 300, 1_800, 7_200, 43_200];
const SMTP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(sqlx::FromRow)]
struct Job {
    id: i64,
    delivery_id: i64,
    public_id: Uuid,
    lease_until: DateTime<Utc>,
    sequence: i32,
    previous_sequence: i32,
    recipient_id: i64,
    summary: String,
}

pub(crate) async fn tick(state: &AppState) -> Result<usize, AppError> {
    let mut processed = 0;
    let mut shared_transport: Option<(Mailbox, AsyncSmtpTransport<Tokio1Executor>)> = None;
    for _ in 0..16 {
        let Some(job) = claim(state).await? else {
            break;
        };
        let recipient: Option<String> =
            sqlx::query_scalar("SELECT email FROM accounts WHERE id = $1 AND status <> 'disabled'")
                .bind(job.recipient_id)
                .fetch_optional(&state.pool)
                .await
                .map_err(StorageError::Db)?;
        let outcome = match recipient {
            Some(email) => {
                if !state.config.email_channel_ready() {
                    Err("SMTP_UNAVAILABLE")
                } else {
                    if shared_transport.is_none() {
                        match build_transport(&state.config) {
                            Ok(built) => shared_transport = Some(built),
                            Err(code) => {
                                finish(state, job, Err(code)).await?;
                                processed += 1;
                                continue;
                            }
                        }
                    }
                    let (sender, transport) = shared_transport.as_ref().expect("transport built");
                    deliver_with_transport(
                        &state.config,
                        sender.clone(),
                        transport,
                        job.public_id,
                        &email,
                        "SHARE 通知",
                        job.summary.clone(),
                    )
                    .await
                }
            }
            None => Err("RECIPIENT_DISABLED"),
        };
        finish(state, job, outcome).await?;
        processed += 1;
    }
    Ok(processed)
}

async fn claim(state: &AppState) -> Result<Option<Job>, AppError> {
    // 投递尝试持有租约，按尝试编号关联对应的 Outbox 记录。
    Ok(sqlx::query_as(r#"
        WITH due AS (
            SELECT a.id, d.id AS delivery_id, n.summary, COALESCE(prev.attempt_number, 0) AS previous_sequence
            FROM notification_delivery_attempts a
            JOIN notifications n ON n.id = a.notification_id
            LEFT JOIN notification_delivery_attempts prev ON prev.id = a.previous_attempt_id
            JOIN outbox_events e ON e.object_kind = $1 AND e.object_public_id = n.public_id
                AND e.event_type = $2 AND e.payload->>'delivery_attempt_id' = a.public_id::text
            JOIN outbox_consumer_deliveries d ON d.outbox_event_id = e.id AND d.consumer_name = $3
            WHERE a.is_latest AND a.status IN ('pending','sending') AND a.next_retry_at <= clock_timestamp()
              AND d.status IN ('pending','processing')
            ORDER BY a.next_retry_at, a.id LIMIT 1 FOR UPDATE OF a SKIP LOCKED
        )
        UPDATE notification_delivery_attempts a
        SET status = 'sending', next_retry_at = clock_timestamp() + interval '1 minute'
        FROM due WHERE a.id = due.id
        RETURNING a.id, due.delivery_id, a.public_id, a.next_retry_at AS lease_until, a.attempt_number AS sequence,
                  due.previous_sequence, a.recipient_account_id AS recipient_id, due.summary
    "#).bind(object_kind::NOTIFICATION).bind(event_type::NOTIFICATION_CREATED)
       .bind(OutboxConsumer::Notifier.as_str()).fetch_optional(&state.pool).await.map_err(StorageError::Db)?)
}

async fn finish(
    state: &AppState,
    job: Job,
    outcome: Result<(), &'static str>,
) -> Result<(), AppError> {
    let retry = usize::try_from(job.sequence - job.previous_sequence - 1)
        .ok()
        .and_then(|index| RETRY_SECONDS.get(index))
        .copied();
    let (status, error, delay) = match outcome {
        Ok(()) => ("sent", None, None),
        Err(code) if matches!(code, "RECIPIENT_DISABLED" | "SMTP_INVALID_ADDRESS") => {
            ("dead", Some(code), None)
        }
        Err(code) => match retry {
            Some(delay) => ("pending", Some(code), Some(delay)),
            None => ("dead", Some(code), None),
        },
    };
    let mut tx = state.pool.begin().await.map_err(StorageError::Db)?;
    let next: Option<DateTime<Utc>> = sqlx::query_scalar(
        r#"
        UPDATE notification_delivery_attempts
        SET status = $3, last_error_code = $4,
            next_retry_at = clock_timestamp() + COALESCE($5::bigint, 0) * interval '1 second',
            attempt_number = attempt_number + CASE WHEN $5::bigint IS NULL THEN 0 ELSE 1 END,
            sent_at = CASE WHEN $3 = 'sent' THEN clock_timestamp() ELSE NULL END
        WHERE id = $1 AND next_retry_at = $2 AND status = 'sending' AND is_latest
        RETURNING next_retry_at
    "#,
    )
    .bind(job.id)
    .bind(job.lease_until)
    .bind(status)
    .bind(error)
    .bind(delay)
    .fetch_optional(&mut *tx)
    .await
    .map_err(StorageError::Db)?;
    let Some(next) = next else {
        // 租约已被其他工作进程接管。
        return Ok(());
    };
    sqlx::query(
        "UPDATE outbox_consumer_deliveries
         SET status = $2, attempts = attempts + 1, available_at = $3,
             processed_at = CASE WHEN $2 = 'pending' THEN NULL ELSE clock_timestamp() END,
             last_error_code = $4, last_error_message = NULL
         WHERE id = $1 AND consumer_name = 'notifier' AND status IN ('pending','processing')
         RETURNING id",
    )
    .bind(job.delivery_id)
    .bind(if status == "sent" {
        "succeeded"
    } else {
        status
    })
    .bind(next)
    .bind(error)
    .fetch_one(&mut *tx)
    .await
    .map_err(StorageError::Db)?;
    tx.commit().await.map_err(StorageError::Db)?;
    Ok(())
}

pub async fn send_withdraw_token(
    config: &AppConfig,
    request: Uuid,
    contact: &str,
    token: &str,
) -> Result<(), &'static str> {
    let body = format!(
        "隐私异议编号：{request}\r\n撤回令牌：{token}\r\n请在异议处理前使用令牌撤回申请，请勿转发。"
    );
    send_message(config, request, contact, "SHARE 隐私异议撤回令牌", body).await
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn render_ops_html(subject: &str, body: &str, portal_url: Option<&str>) -> String {
    let paragraphs = body
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            format!(
                "<p style=\"margin:0 0 12px 0;font-size:14px;line-height:1.7;color:#2c3a35;word-break:break-word;\">{}</p>",
                escape_html(line)
            )
        })
        .collect::<Vec<_>>()
        .join("");
    let cta = portal_url
        .map(|url| {
            let safe = escape_html(url);
            format!(
                "<table role=\"presentation\" cellpadding=\"0\" cellspacing=\"0\" style=\"margin:20px 0 4px 0;\"><tr><td align=\"center\" style=\"border-radius:8px;background-color:#0f5142;\"><a href=\"{safe}\" target=\"_blank\" rel=\"noopener noreferrer\" style=\"display:inline-block;padding:10px 22px;font-size:13px;font-weight:600;color:#ffffff;text-decoration:none;border-radius:8px;\">前往 SHARE 平台查看</a></td></tr></table>"
            )
        })
        .unwrap_or_default();
    format!(
        concat!(
            "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">",
            "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1.0\">",
            "<title>{subject}</title></head>",
            "<body style=\"margin:0;padding:0;background-color:#f4f6f5;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','PingFang SC','Microsoft YaHei',sans-serif;color:#111816;\">",
            "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" style=\"background-color:#f4f6f5;padding:32px 16px;\">",
            "<tr><td align=\"center\">",
            "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" style=\"max-width:560px;background-color:#ffffff;border:1px solid #e2e8e5;border-radius:12px;overflow:hidden;\">",
            "<tr><td style=\"background-color:#0f5142;padding:20px 28px;\">",
            "<div style=\"font-size:16px;font-weight:700;letter-spacing:0.6px;color:#ffffff;\">SHARE</div>",
            "<div style=\"font-size:12px;color:#cce3dc;margin-top:2px;\">学术成果共享平台 · 站内通知</div>",
            "</td></tr>",
            "<tr><td style=\"padding:28px 28px 24px 28px;\">",
            "<h1 style=\"margin:0 0 16px 0;font-size:19px;line-height:1.4;font-weight:600;color:#111816;\">{subject}</h1>",
            "{paragraphs}{cta}",
            "</td></tr>",
            "<tr><td style=\"padding:16px 28px 20px 28px;border-top:1px solid #edf1ef;background-color:#fafcfb;\">",
            "<p style=\"margin:0;font-size:11px;color:#8fa099;\">此邮件由 SHARE 系统自动发送，请勿直接回复。</p>",
            "</td></tr>",
            "</table></td></tr></table></body></html>"
        ),
        subject = escape_html(subject),
        paragraphs = paragraphs,
        cta = cta,
    )
}

fn build_transport(
    config: &AppConfig,
) -> Result<(Mailbox, AsyncSmtpTransport<Tokio1Executor>), &'static str> {
    if !matches!(config.app_env.as_str(), "development" | "test")
        && !(config.smtp_tls_enabled && config.smtp_secret_configured)
    {
        return Err("SMTP_UNAVAILABLE");
    }
    let (Some(host), Some(port), Some(from)) =
        (&config.smtp_host, config.smtp_port, &config.smtp_from)
    else {
        return Err("SMTP_UNAVAILABLE");
    };
    let mut sender = from.parse::<Mailbox>().map_err(|_| "SMTP_UNAVAILABLE")?;
    if sender.name.is_none() {
        sender.name = Some("SHARE 学术成果共享平台".into());
    }
    let mut builder = if config.smtp_tls_enabled {
        if port == 465 {
            AsyncSmtpTransport::<Tokio1Executor>::relay(host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)
        }
        .map_err(|_| "SMTP_UNAVAILABLE")?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
    };
    if let Some(password) = &config.smtp_password {
        if !config.smtp_tls_enabled {
            return Err("SMTP_UNAVAILABLE");
        }
        let username = config.smtp_login_username(sender.email.as_ref());
        builder = builder.credentials(Credentials::new(username, password.clone()));
    }
    let transport = builder
        .port(port)
        .timeout(Some(SMTP_TIMEOUT))
        .build();
    Ok((sender, transport))
}

async fn deliver_with_transport(
    config: &AppConfig,
    sender: Mailbox,
    transport: &AsyncSmtpTransport<Tokio1Executor>,
    id: Uuid,
    email: &str,
    subject: &str,
    body: String,
) -> Result<(), &'static str> {
    let recipient = email
        .parse::<Mailbox>()
        .map_err(|_| "SMTP_INVALID_ADDRESS")?;
    let html_body = render_ops_html(subject, &body, config.public_base_url.as_deref());
    let message = Message::builder()
        .from(sender)
        .to(recipient)
        .message_id(Some(format!("<{id}@share-notifications.local>")))
        .subject(subject)
        .multipart(MultiPart::alternative_plain_html(body, html_body))
        .map_err(|_| "SMTP_INVALID_ADDRESS")?;
    match tokio::time::timeout(SMTP_TIMEOUT, transport.send(message)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) if error.is_permanent() => Err("SMTP_REJECTED"),
        Ok(Err(_)) => Err("SMTP_UNAVAILABLE"),
        Err(_) => Err("SMTP_TIMEOUT"),
    }
}

async fn send_message(
    config: &AppConfig,
    id: Uuid,
    email: &str,
    subject: &str,
    body: String,
) -> Result<(), &'static str> {
    let (sender, transport) = build_transport(config)?;
    deliver_with_transport(config, sender, &transport, id, email, subject, body).await
}
