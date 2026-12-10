//! Validation shared by registration, login and account recovery.

use email_address::EmailAddress;
use std::net::{Ipv4Addr, Ipv6Addr};

pub(crate) fn valid_username(value: &str) -> bool {
    (3..=32).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphabetic()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

pub(crate) fn valid_password_length(value: &str) -> bool {
    (12..=128).contains(&value.chars().count())
}

// Parse the JSON envelope before validating its shape. Malformed JSON retains
// its syntax/EOF category (400). Valid JSON of the wrong shape gets a fixed,
// non-sensitive data error (422), even if the unknown *key* is sensitive.
// RawValue also keeps duplicate keys, unlike an intermediate serde_json::Value.
pub(crate) fn object_fields<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let raw = <Box<serde_json::value::RawValue> as serde::Deserialize>::deserialize(de)?;
    if raw.get().starts_with('{')
        && let Ok(input) = serde_json::from_str(raw.get())
    {
        return Ok(input);
    }
    Err(serde::de::Error::custom("invalid request fields"))
}

pub(crate) fn canonical_email(raw: &str) -> Option<(String, String)> {
    if raw.chars().count() > 254 {
        return None;
    }
    let raw = raw.trim();
    if raw.chars().any(char::is_control) {
        return None;
    }
    let (local, domain) = raw.rsplit_once('@')?;
    if !EmailAddress::is_valid_local_part(local) {
        return None;
    }
    // Address literals are not DNS names; never feed them to IDNA.
    let domain = if let Some(literal) = domain.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Some((prefix, addr)) = literal.split_once(':') {
            if !prefix.eq_ignore_ascii_case("IPv6") {
                return None;
            }
            format!("[ipv6:{}]", addr.parse::<Ipv6Addr>().ok()?)
        } else {
            format!("[{}]", literal.parse::<Ipv4Addr>().ok()?)
        }
    } else {
        idna::domain_to_ascii_strict(domain).ok()?
    };
    let email = format!("{local}@{domain}");
    let normalized = email.to_lowercase();
    (email.chars().count() <= 254 && normalized.chars().count() <= 254)
        .then_some((email, normalized))
}
