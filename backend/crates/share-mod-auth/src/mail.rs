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

const SENDER_DISPLAY_NAME: &str = "SHARE 学术成果共享平台";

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

fn render_auth_mail(
    heading: &str,
    lead: &str,
    cta_label: &str,
    url: &str,
    footnote: &str,
) -> (String, String) {
    let plain = format!(
        "SHARE 学术成果共享平台\r\n\r\n{heading}\r\n\r\n{lead}\r\n{url}\r\n\r\n{footnote}\r\n"
    );
    let safe_url = escape_html(url);
    let html = format!(
        concat!(
            "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">",
            "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1.0\">",
            "<title>{heading}</title></head>",
            "<body style=\"margin:0;padding:0;background-color:#f4f6f5;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','PingFang SC','Microsoft YaHei',sans-serif;color:#111816;\">",
            "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" style=\"background-color:#f4f6f5;padding:32px 16px;\">",
            "<tr><td align=\"center\">",
            "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" style=\"max-width:560px;background-color:#ffffff;border:1px solid #e2e8e5;border-radius:12px;overflow:hidden;\">",
            "<tr><td style=\"background-color:#0f5142;padding:20px 28px;\">",
            "<div style=\"font-size:16px;font-weight:700;letter-spacing:0.6px;color:#ffffff;\">SHARE</div>",
            "<div style=\"font-size:12px;color:#cce3dc;margin-top:2px;\">学术成果共享平台 · Scholarly Achievement Hub</div>",
            "</td></tr>",
            "<tr><td style=\"padding:28px 28px 24px 28px;\">",
            "<h1 style=\"margin:0 0 12px 0;font-size:20px;line-height:1.4;font-weight:600;color:#111816;\">{heading}</h1>",
            "<p style=\"margin:0 0 22px 0;font-size:14px;line-height:1.7;color:#4a5954;\">{lead}</p>",
            "<table role=\"presentation\" cellpadding=\"0\" cellspacing=\"0\" style=\"margin:0 0 24px 0;\">",
            "<tr><td align=\"center\" style=\"border-radius:8px;background-color:#0f5142;\">",
            "<a href=\"{safe_url}\" target=\"_blank\" rel=\"noopener noreferrer\" style=\"display:inline-block;padding:12px 26px;font-size:14px;font-weight:600;color:#ffffff;text-decoration:none;border-radius:8px;\">{cta_label}</a>",
            "</td></tr></table>",
            "<p style=\"margin:0 0 8px 0;font-size:12px;color:#6e7d77;\">如果按钮无法点击，请将以下链接复制到浏览器打开：</p>",
            "<div style=\"padding:12px 14px;background-color:#f4f7f6;border:1px solid #e2e8e5;border-radius:6px;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:12px;line-height:1.6;color:#0f5142;word-break:break-all;\">",
            "<a href=\"{safe_url}\" target=\"_blank\" rel=\"noopener noreferrer\" style=\"color:#0f5142;text-decoration:none;\">{safe_url}</a>",
            "</div>",
            "</td></tr>",
            "<tr><td style=\"padding:16px 28px 20px 28px;border-top:1px solid #edf1ef;background-color:#fafcfb;\">",
            "<p style=\"margin:0;font-size:12px;line-height:1.6;color:#6e7d77;\">{footnote}</p>",
            "<p style=\"margin:8px 0 0 0;font-size:11px;color:#8fa099;\">此邮件由 SHARE 系统自动发送，请勿直接回复。</p>",
            "</td></tr>",
            "</table></td></tr></table></body></html>"
        ),
        heading = escape_html(heading),
        lead = escape_html(lead),
        cta_label = escape_html(cta_label),
        safe_url = safe_url,
        footnote = escape_html(footnote),
    );
    (plain, html)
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
        plain_body: String,
        html_body: String,
    ) -> Result<(), AppError> {
        let recipient = mailbox(recipient).ok_or_else(delivery_failed)?;
        let relay = Arc::clone(&self.relay);
        let result = tokio::time::timeout(SMTP_TIMEOUT, async move {
            let socket = TcpStream::connect((relay.host.as_str(), relay.port))
                .await?
                .into_std()?;
            socket.set_nonblocking(false)?;
            let _cancel = CancelSocket(socket.try_clone()?);
            tokio::task::spawn_blocking(move || {
                relay.session(socket, &recipient, subject, &plain_body, &html_body)
            })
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
        plain_body: &str,
        html_body: &str,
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
            self.deliver(&mut secure, ext, to, subject, plain_body, html_body)
        } else {
            self.deliver(&mut io, ext, to, subject, plain_body, html_body)
        }
    }

    fn deliver<S: Read + Write>(
        &self,
        io: &mut BufReader<S>,
        ext: Extensions,
        to: &str,
        subject: &str,
        plain_body: &str,
        html_body: &str,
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
        let boundary = format!("share-alt-{}", uuid::Uuid::new_v4().simple());
        let out = io.get_mut();
        write!(
            out,
            "Date: {}\r\nFrom: =?UTF-8?B?{}?= <{}>\r\nTo: {to}\r\nSubject: =?UTF-8?B?{}?=\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=\"{boundary}\"\r\n\r\n",
            chrono::Utc::now().to_rfc2822(),
            STANDARD.encode(SENDER_DISPLAY_NAME),
            self.from,
            STANDARD.encode(subject)
        )?;
        write!(
            out,
            "--{boundary}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n"
        )?;
        for line in STANDARD.encode(plain_body).as_bytes().chunks(76) {
            out.write_all(line)?;
            out.write_all(b"\r\n")?;
        }
        write!(
            out,
            "--{boundary}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n"
        )?;
        for line in STANDARD.encode(html_body).as_bytes().chunks(76) {
            out.write_all(line)?;
            out.write_all(b"\r\n")?;
        }
        write!(out, "--{boundary}--\r\n")?;
        command(io, ".", &[250])?;
        command(io, "QUIT", &[221])?;
        Ok(())
    }
}

#[async_trait]
impl AuthMailer for SmtpAuthMailer {
    async fn send_activation(&self, recipient: &str, token: &str) -> Result<(), AppError> {
        let url = build_activation_url(&self.base, token)?;
        let (plain, html) = render_auth_mail(
            "欢迎加入 SHARE，请激活您的账号",
            "感谢注册 SHARE 学术成果共享平台。请点击下方按钮完成邮箱验证并激活账号，开启学者门户认领与个人工作台功能。",
            "激活我的账号",
            &url,
            "此激活链接具有时效性且仅限使用一次。若非您本人注册，请忽略此邮件。",
        );
        self.send(recipient, "SHARE 账号激活", plain, html).await
    }

    async fn send_password_reset(&self, recipient: &str, token: &str) -> Result<(), AppError> {
        let url = build_password_reset_url(&self.base, token)?;
        let (plain, html) = render_auth_mail(
            "重置您的 SHARE 账号密码",
            "我们收到了您重置账号密码的请求。请点击下方按钮前往安全页面设置新密码。",
            "立即重置密码",
            &url,
            "此重置链接具有时效性且仅限使用一次。若非您本人操作，您的原密码不会被修改，请放心忽略此邮件。",
        );
        self.send(recipient, "SHARE 密码重置", plain, html).await
    }
}
