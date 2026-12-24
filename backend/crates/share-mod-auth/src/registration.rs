//! DI02: the JSON boundary for `register`. No I/O or account state changes here.

pub mod pending;

use crate::input_fields::{canonical_email, object_fields, valid_password_length, valid_username};
use serde::Deserialize;

// Neither the wire nor the validated type implements Debug or Serialize.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRegistration {
    username: String,
    password: String,
    email: String,
    #[serde(default)]
    display_name: String,
}

#[derive(Deserialize)]
#[serde(transparent, deny_unknown_fields)]
struct RegistrationObject(#[serde(deserialize_with = "object_fields")] WireRegistration);

/// Successfully deserializing this type validates all registration fields.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, try_from = "RegistrationObject")]
pub struct RegisterRequest {
    username: String,
    password: String,
    email: String,
    email_normalized: String,
    display_name: String,
}

impl RegisterRequest {
    pub fn username(&self) -> &str {
        &self.username
    }
    pub fn display_name(&self) -> &str {
        &self.display_name
    }
    /// Delivery address: preserves the local part, with an ASCII domain.
    pub fn email(&self) -> &str {
        &self.email
    }
    /// Database uniqueness key, not the delivery address.
    pub fn email_normalized(&self) -> &str {
        &self.email_normalized
    }
    pub fn password_for_hashing(&self) -> &str {
        &self.password
    }
}

impl TryFrom<RegistrationObject> for RegisterRequest {
    type Error = &'static str;

    fn try_from(RegistrationObject(input): RegistrationObject) -> Result<Self, Self::Error> {
        let WireRegistration {
            username,
            password,
            email,
            display_name,
        } = input;
        if !valid_username(&username) {
            return Err("invalid username");
        }
        if !valid_password_length(&password) || password == username {
            return Err("invalid password");
        }
        let display_name = if display_name.trim().is_empty() {
            username.trim().to_owned()
        } else {
            display_name
        };
        if display_name.chars().count() > 80 || display_name.contains('\0') {
            return Err("invalid display_name");
        }
        let (email, email_normalized) = canonical_email(&email).ok_or("invalid email")?;
        Ok(Self {
            username,
            password,
            email,
            email_normalized,
            display_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_name_defaults_to_username() {
        let mut input = serde_json::json!({"username":"TestUser","email":"test@example.org","password":"样".repeat(12)});
        for name in [None, Some(""), Some("   "), Some("研究员")] {
            if let Some(name) = name {
                input["display_name"] = name.into();
            }
            let parsed: RegisterRequest = serde_json::from_value(input.clone()).unwrap();
            assert_eq!(
                parsed.display_name(),
                name.filter(|v| !v.trim().is_empty()).unwrap_or("TestUser")
            );
        }
    }
}
