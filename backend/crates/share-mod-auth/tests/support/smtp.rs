//! Single-message SMTP peer: no logging, no environment access, no external services.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use share_storage::AppConfig;
use sqlx::PgPool;
use std::collections::BTreeMap;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

#[path = "config.rs"]
mod settings;
use settings::FROM;
pub use settings::{BASE, config};
pub const TO: &str = "Author@example.test";
pub const IP: &str = "192.0.2.15";

pub async fn counts(db: &PgPool) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM accounts), (SELECT count(*) FROM auth_tokens),
                (SELECT count(*) FROM audit_logs)",
    )
    .fetch_one(db)
    .await
    .unwrap()
}

pub enum Reply {
    Accept,
    Reject,
    Disconnect,
}

pub struct Receipt {
    pub token: Zeroizing<String>,
    pub before_ack: (i64, i64, i64),
}

// The mock only accepts our single-part text/plain messages. Parse fields before looking
// for the link so a token in an envelope, header or trailing second line cannot pass.
fn check_message(data: &str, route: &str) -> Zeroizing<String> {
    let (head, body) = data
        .split_once("\r\n\r\n")
        .expect("missing header separator");
    let mut fields = BTreeMap::new();
    for line in head.split("\r\n") {
        let (name, value) = line.split_once(':').expect("malformed header");
        assert!(
            fields
                .insert(name.to_ascii_lowercase(), value.trim())
                .is_none()
        );
    }
    let from = fields.get("from").copied().expect("missing From header");
    assert!(
        from == FROM || from.ends_with(&format!("<{FROM}>")),
        "unexpected From header: {from}"
    );
    assert_eq!(fields.get("to"), Some(&TO));
    assert_eq!(fields.get("mime-version"), Some(&"1.0"));
    let content_type = fields
        .get("content-type")
        .copied()
        .expect("missing Content-Type header");
    let boundary = content_type
        .strip_prefix("multipart/alternative; boundary=\"")
        .and_then(|s| s.strip_suffix('"'))
        .expect("expected multipart/alternative Content-Type");
    let subject = fields["subject"]
        .strip_prefix("=?UTF-8?B?")
        .and_then(|s| s.strip_suffix("?="))
        .expect("expected one UTF-8 encoded word");
    let expected = match route {
        "activate" => "SHARE 账号激活",
        "reset-password" => "SHARE 密码重置",
        _ => panic!("unknown console route"),
    };
    assert!(STANDARD.decode(subject).unwrap() == expected.as_bytes());
    let prefix = format!("{BASE}/console/{route}?token=");
    let delim = format!("--{boundary}");
    let mut parts = body.split(&delim).skip(1);
    let mut decoded_parts = Vec::new();
    for raw_part in &mut parts {
        if raw_part.starts_with("--") {
            break;
        }
        let part = raw_part.strip_prefix("\r\n").unwrap_or(raw_part);
        let (_, encoded) = part.split_once("\r\n\r\n").expect("missing MIME part body");
        let compact: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = STANDARD.decode(compact).expect("valid base64 MIME part");
        decoded_parts.push(String::from_utf8(bytes).expect("valid UTF-8 MIME part"));
    }
    assert_eq!(decoded_parts.len(), 2, "expected plain + html MIME parts");
    let plain_token = decoded_parts[0]
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .expect("expected frozen console link in plain text part");
    assert!(
        plain_token.len() == 64 && plain_token.bytes().all(|b| b.is_ascii_hexdigit()),
        "expected 64-hex token"
    );
    assert!(
        decoded_parts[1].contains(&format!("{prefix}{plain_token}")),
        "expected matching frozen console link in HTML part"
    );
    Zeroizing::new(plain_token.to_owned())
}

pub async fn peer(
    db: &PgPool,
    reply: Reply,
    route: &'static str,
) -> (AppConfig, JoinHandle<Receipt>) {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let mut cfg = config(listener.local_addr().unwrap().port());
    // Exercise authenticated acceptance as well as the unauthenticated failure paths.
    if matches!(reply, Reply::Accept) {
        cfg.smtp_password = Some(uuid::Uuid::new_v4().to_string());
    }
    let password = cfg.smtp_password.clone().map(Zeroizing::new);
    let db = db.clone();
    let handle = tokio::spawn(async move {
        tokio::time::timeout(Duration::from_secs(20), async {
            let (stream, _) = listener.accept().await.unwrap();
            let (rd, mut wr) = stream.into_split();
            let mut lines = BufReader::new(rd).lines();
            wr.write_all(b"220 mock ESMTP\r\n").await.unwrap();
            let command = lines.next_line().await.unwrap().unwrap();
            assert!(command.starts_with("EHLO "));
            wr.write_all(b"250-mock\r\n250-AUTH PLAIN\r\n250 8BITMIME\r\n")
                .await
                .unwrap();
            if let Some(password) = password {
                let auth = lines.next_line().await.unwrap().unwrap();
                let encoded = auth
                    .strip_prefix("AUTH PLAIN ")
                    .expect("expected AUTH PLAIN");
                let plain = STANDARD.decode(encoded).expect("invalid AUTH encoding");
                assert!(plain == format!("\0{FROM}\0{}", password.as_str()).as_bytes());
                wr.write_all(b"235 authenticated\r\n").await.unwrap();
            }
            let command = lines.next_line().await.unwrap().unwrap();
            assert!(command.starts_with(&format!("MAIL FROM:<{FROM}>")));
            wr.write_all(b"250 sender OK\r\n").await.unwrap();
            let command = lines.next_line().await.unwrap().unwrap();
            assert!(command.starts_with(&format!("RCPT TO:<{TO}>")));
            wr.write_all(b"250 recipient OK\r\n").await.unwrap();
            assert!(lines.next_line().await.unwrap().as_deref() == Some("DATA"));
            wr.write_all(b"354 send message\r\n").await.unwrap();
            let mut data = Zeroizing::new(String::new());
            loop {
                let line = lines.next_line().await.unwrap().expect("incomplete DATA");
                if line == "." {
                    break;
                }
                if let Some(rest) = line.strip_prefix('.') {
                    assert!(rest.starts_with('.'), "missing SMTP dot stuffing");
                    data.push_str(rest);
                } else {
                    data.push_str(&line);
                }
                data.push_str("\r\n");
            }
            let receipt = Receipt {
                token: check_message(&data, route),
                before_ack: counts(&db).await,
            };
            let response: &[u8] = match reply {
                Reply::Accept => b"250 queued\r\n",
                Reply::Reject => b"550 rejected\r\n",
                Reply::Disconnect => return receipt,
            };
            wr.write_all(response).await.unwrap();
            if matches!(reply, Reply::Accept) {
                assert!(lines.next_line().await.unwrap().as_deref() == Some("QUIT"));
                wr.write_all(b"221 bye\r\n").await.unwrap();
            }
            receipt
        })
        .await
        .expect("mock SMTP timed out")
    });
    (cfg, handle)
}
