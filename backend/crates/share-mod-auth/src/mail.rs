//! Account mail is delivered only to the stored recipient, never to a URL/host from a request.
mod transaction;
pub use transaction::{StagedMail, register_with_mail, with_token_mail};

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use rustls_pki_types::ServerName;
use share_core::AppError;
use share_storage::AppConfig;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, TcpStream as BlockingSocket};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use url::Url;
use zeroize::Zeroizing;

const SMTP_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn channel_unavailable() -> AppError {
    AppError::Unavailable {
        code: "CHANNEL_UNAVAILABLE",
        message: "账号邮件渠道不可用".into(),
        retryable: false,
    }
}

fn delivery_failed() -> AppError {
    AppError::Unavailable {
        code: "MAIL_DELIVERY_FAILED",
        message: "邮件发送失败，请稍后重试".into(),
        retryable: true,
    }
}

fn checked_base(base: &str) -> Result<&str, AppError> {
    let rest = base
        .strip_prefix("https://")
        .or_else(|| base.strip_prefix("http://"))
        .ok_or_else(channel_unavailable)?;
    // Reject inputs a forgiving browser URL parser would silently repair.
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || base.contains(['?', '#', '\\'])
        || base.chars().any(|c| c.is_control() || c.is_whitespace())
        || !Url::parse(base).is_ok_and(|url| url.has_host())
    {
        return Err(channel_unavailable());
    }
    Ok(base.trim_end_matches('/'))
}

fn link(base: &str, path: &str, token: &str) -> Result<String, AppError> {
    let base = checked_base(base)?;
    // Opaque ASCII unreserved bytes survive a browser's query-string decoding verbatim.
    if token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    {
        return Err(AppError::Internal("邮件链接令牌无效".into()));
    }
    Ok(format!("{base}{path}?token={token}"))
}

pub fn build_activation_url(public_base_url: &str, token: &str) -> Result<String, AppError> {
    link(public_base_url, "/console/activate", token)
}

pub fn build_password_reset_url(public_base_url: &str, token: &str) -> Result<String, AppError> {
    link(public_base_url, "/console/reset-password", token)
}

#[async_trait]
pub trait AuthMailer: Sync {
    async fn send_activation(&self, recipient: &str, token: &str) -> Result<(), AppError>;
    async fn send_password_reset(&self, recipient: &str, token: &str) -> Result<(), AppError>;
}

// No Debug/Serialize: the relay may hold credentials; the message contains a bearer token.
struct Relay {
    host: String,
    port: u16,
    from: String,
    username: String,
    password: Option<Zeroizing<String>>,
    tls: Option<(Arc<ClientConfig>, ServerName<'static>)>,
}

pub struct SmtpAuthMailer {
    relay: Arc<Relay>,
    base: String,
}

fn smtp_host(raw: &str) -> Option<String> {
    if let Some(v6) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return Some(v6.parse::<std::net::Ipv6Addr>().ok()?.to_string());
    }
    if let Ok(ip) = raw.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    let dns = raw.strip_suffix('.').unwrap_or(raw);
    (dns.len() <= 253
        && dns.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }))
    .then(|| raw.to_owned())
}

fn mailbox(raw: &str) -> Option<String> {
    if raw.trim() != raw || raw.chars().any(char::is_control) || raw.ends_with('@') {
        return None;
    }
    let (address, _) = crate::input_fields::canonical_email(raw)?;
    (address.len() <= 254).then_some(address)
}

// A dropped timeout/transaction must also interrupt a worker blocked in rustls or SMTP I/O.
struct CancelSocket(BlockingSocket);
impl Drop for CancelSocket {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

impl SmtpAuthMailer {
    pub fn from_config(config: &AppConfig) -> Result<Self, AppError> {
        if !config.email_channel_ready() {
            return Err(channel_unavailable());
        }
        let (Some(host), Some(port), Some(from), Some(base)) = (
            config.smtp_host.as_deref().and_then(smtp_host),
            config.smtp_port.filter(|port| *port != 0),
            config.smtp_from.as_deref().and_then(mailbox),
            config.public_base_url.as_deref(),
        ) else {
            return Err(channel_unavailable());
        };
        let base = checked_base(base)?.to_owned();
        if config
            .smtp_password
            .as_ref()
            .is_some_and(|p| p.is_empty() || p.contains('\0'))
        {
            return Err(channel_unavailable());
        }
        let tls = if config.smtp_tls_enabled {
            let name = ServerName::try_from(host.clone()).map_err(|_| channel_unavailable())?;
            let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let client = ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .map_err(|_| channel_unavailable())?
            .with_root_certificates(roots)
            .with_no_client_auth();
            Some((Arc::new(client), name))
        } else {
            None
        };
        let username = config.smtp_login_username(&from);
        Ok(Self {
            relay: Arc::new(Relay {
                host,
                port,
                from,
                username,
                tls,
                password: config.smtp_password.clone().map(Zeroizing::new),
            }),
            base,
        })
    }

    async fn send(
        &self,
        recipient: &str,
        subject: &'static str,
        url: String,
    ) -> Result<(), AppError> {
        let recipient = mailbox(recipient).ok_or_else(delivery_failed)?;
        let relay = Arc::clone(&self.relay);
        let result = tokio::time::timeout(SMTP_TIMEOUT, async move {
            let socket = TcpStream::connect((relay.host.as_str(), relay.port))
                .await?
                .into_std()?;
            socket.set_nonblocking(false)?;
            let _cancel = CancelSocket(socket.try_clone()?);
            tokio::task::spawn_blocking(move || relay.session(socket, &recipient, subject, &url))
                .await
                .map_err(io::Error::other)?
        })
        .await;
        result
            .map_err(|_| delivery_failed())?
            .map_err(|_| delivery_failed())
    }
}

#[derive(Default)]
struct Extensions {
    starttls: bool,
    plain: bool,
    smtp_utf8: bool,
}

// Limit each reply line (including CRLF) and the number of continuation lines. Never
// propagate peer text: even an error reply may echo an AUTH command or message body.
fn reply(reader: &mut impl BufRead, expected: &[u16]) -> io::Result<Extensions> {
    let invalid = io::ErrorKind::InvalidData;
    let mut code = None;
    let mut ext = Extensions::default();
    let mut line = Vec::new();
    for index in 0..100 {
        line.clear();
        (&mut *reader).take(512).read_until(b'\n', &mut line)?;
        let text = line.strip_suffix(b"\r\n").ok_or(invalid)?;
        let (digits, tail) = std::str::from_utf8(text)
            .ok()
            .and_then(|s| s.split_at_checked(3))
            .ok_or(invalid)?;
        let current = digits.parse::<u16>().map_err(|_| invalid)?;
        if !expected.contains(&current) || code.replace(current).is_some_and(|c| c != current) {
            return Err(invalid.into());
        }
        let more = tail.starts_with('-');
        if !more && !tail.is_empty() && !tail.starts_with(' ')
            || tail.chars().any(|c| c.is_control() && c != '\t')
        {
            return Err(invalid.into());
        }
        // The first EHLO line identifies the server, not an advertised extension.
        if index > 0 {
            let mut words = tail.get(1..).unwrap_or_default().split_ascii_whitespace();
            let key = words.next().unwrap_or_default();
            ext.starttls |= key.eq_ignore_ascii_case("STARTTLS");
            ext.smtp_utf8 |= key.eq_ignore_ascii_case("SMTPUTF8");
            ext.plain |=
                key.eq_ignore_ascii_case("AUTH") && words.any(|w| w.eq_ignore_ascii_case("PLAIN"));
        }
        if !more {
            return Ok(ext);
        }
    }
    Err(invalid.into())
}

fn command<S: Read + Write>(
    io: &mut BufReader<S>,
    line: &str,
    codes: &[u16],
) -> io::Result<Extensions> {
    let out = io.get_mut();
    out.write_all(line.as_bytes())?;
    out.write_all(b"\r\n")?;
    out.flush()?;
    reply(io, codes)
}

impl Relay {
    fn session(
        &self,
        socket: BlockingSocket,
        to: &str,
        subject: &str,
        body: &str,
    ) -> io::Result<()> {
        let hello = match socket.local_addr()?.ip() {
            IpAddr::V4(ip) => format!("EHLO [{ip}]"),
            IpAddr::V6(ip) => format!("EHLO [IPv6:{ip}]"),
        };
        let mut io = BufReader::new(socket);
        reply(&mut io, &[220])?;
        let ext = command(&mut io, &hello, &[250])?;
        if let Some((config, name)) = &self.tls {
            if !ext.starttls {
                return Err(io::ErrorKind::InvalidData.into());
            }
            command(&mut io, "STARTTLS", &[220])?;
            if !io.buffer().is_empty() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let tls = ClientConnection::new(Arc::clone(config), name.clone())
                .map_err(io::Error::other)?;
            // StreamOwned drives the verified handshake before writing application data.
            let mut secure = BufReader::new(StreamOwned::new(tls, io.into_inner()));
            let ext = command(&mut secure, &hello, &[250])?;
            self.deliver(&mut secure, ext, to, subject, body)
        } else {
            self.deliver(&mut io, ext, to, subject, body)
        }
    }

    fn deliver<S: Read + Write>(
        &self,
        io: &mut BufReader<S>,
        ext: Extensions,
        to: &str,
        subject: &str,
        body: &str,
    ) -> io::Result<()> {
        if let Some(password) = &self.password {
            if !ext.plain {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let plain = Zeroizing::new(format!("\0{}\0{}", self.username, password.as_str()));
            let encoded = Zeroizing::new(STANDARD.encode(plain.as_bytes()));
            if "AUTH PLAIN \r\n".len() + encoded.len() <= 512 {
                let auth = Zeroizing::new(format!("AUTH PLAIN {}", encoded.as_str()));
                command(io, &auth, &[235])?;
            } else {
                command(io, "AUTH PLAIN", &[334])?;
                command(io, &encoded, &[235])?;
            }
        }
        let option = if self.from.is_ascii() && to.is_ascii() {
            ""
        } else if ext.smtp_utf8 {
            " SMTPUTF8"
        } else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        command(io, &format!("MAIL FROM:<{}>{option}", self.from), &[250])?;
        command(io, &format!("RCPT TO:<{to}>"), &[250, 251])?;
        command(io, "DATA", &[354])?;
        let out = io.get_mut();
        write!(
            out,
            "Date: {}\r\nFrom: {}\r\nTo: {to}\r\nSubject: =?UTF-8?B?{}?=\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n",
            chrono::Utc::now().to_rfc2822(),
            self.from,
            STANDARD.encode(subject)
        )?;
        // Frozen links normally fit on one ASCII line. Encode long or UTF-8 links
        // without requiring 8BITMIME or exceeding the DATA line length limit.
        if body.is_ascii() && body.lines().all(|line| line.len() <= 998) {
            out.write_all(b"\r\n")?;
            for line in body.lines() {
                if line.starts_with('.') {
                    out.write_all(b".")?;
                }
                write!(out, "{line}\r\n")?;
            }
        } else {
            out.write_all(b"Content-Transfer-Encoding: base64\r\n\r\n")?;
            for line in STANDARD.encode(body).as_bytes().chunks(76) {
                out.write_all(line)?;
                out.write_all(b"\r\n")?;
            }
        }
        command(io, ".", &[250])?;
        command(io, "QUIT", &[221])?;
        Ok(())
    }
}

#[async_trait]
impl AuthMailer for SmtpAuthMailer {
    async fn send_activation(&self, recipient: &str, token: &str) -> Result<(), AppError> {
        self.send(
            recipient,
            "SHARE 账号激活",
            build_activation_url(&self.base, token)?,
        )
        .await
    }

    async fn send_password_reset(&self, recipient: &str, token: &str) -> Result<(), AppError> {
        self.send(
            recipient,
            "SHARE 密码重置",
            build_password_reset_url(&self.base, token)?,
        )
        .await
    }
}
