//! Strict JSON request bodies for activation, recovery, login and password changes.
//! These input types intentionally implement neither Debug nor Serialize.

use crate::input_fields::{canonical_email, object_fields, valid_password_length, valid_username};
use serde::{Deserialize, Deserializer, de::Error};

fn username<'de, D: Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let value = String::deserialize(de)?;
    valid_username(&value)
        .then_some(value)
        .ok_or_else(|| D::Error::custom("invalid username"))
}

fn password<'de, D: Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let value = String::deserialize(de)?;
    valid_password_length(&value)
        .then_some(value)
        .ok_or_else(|| D::Error::custom("invalid password"))
}

fn opaque_token<'de, D: Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let value = String::deserialize(de)?;
    // Neither assign a UUID format to the opaque value nor trim it before hashing.
    (!value.is_empty())
        .then_some(value)
        .ok_or_else(|| D::Error::custom("invalid token"))
}

fn email_key<'de, D: Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    canonical_email(&String::deserialize(de)?)
        .map(|(_, key)| key)
        .ok_or_else(|| D::Error::custom("invalid email"))
}

/// An activation token is checked for expiry/previous use inside the transaction, not here.
#[derive(Deserialize)]
#[serde(transparent, deny_unknown_fields)]
pub struct ActivateAccountRequest(
    #[serde(deserialize_with = "object_fields")] ActivateAccountFields,
);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActivateAccountFields {
    #[serde(deserialize_with = "opaque_token")]
    activation_token: String,
}
impl ActivateAccountRequest {
    pub fn token_for_lookup(&self) -> &str {
        &self.0.activation_token
    }
}

/// Both `resend_activation` and `request_password_reset` accept exactly this body.
/// Only the lookup key is needed: mail must go to the address on the stored account.
#[derive(Deserialize)]
#[serde(transparent, deny_unknown_fields)]
pub struct RecoveryEmailRequest(#[serde(deserialize_with = "object_fields")] RecoveryEmailFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecoveryEmailFields {
    #[serde(rename = "email", deserialize_with = "email_key")]
    email_normalized: String,
}
impl RecoveryEmailRequest {
    pub fn email_normalized(&self) -> &str {
        &self.0.email_normalized
    }
}

#[derive(Deserialize)]
#[serde(transparent, deny_unknown_fields)]
pub struct LoginRequest(#[serde(deserialize_with = "object_fields")] LoginFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginFields {
    #[serde(deserialize_with = "username")]
    username: String,
    #[serde(deserialize_with = "password")]
    password: String,
}
impl LoginRequest {
    pub fn username(&self) -> &str {
        &self.0.username
    }
    pub fn password_for_verification(&self) -> &str {
        &self.0.password
    }
}

// The caller must use the authoritative username obtained from the session or
// reset token. It is intentionally NOT a client-supplied field in either DTO.
fn password_for_account<'a>(new: &'a str, stored_username: &str) -> Option<&'a str> {
    (new != stored_username).then_some(new)
}

#[derive(Deserialize)]
#[serde(transparent, deny_unknown_fields)]
pub struct ChangePasswordRequest(#[serde(deserialize_with = "object_fields")] ChangePasswordFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangePasswordFields {
    // old_password is an unconstrained string: incorrect proof belongs to the
    // verifier (401); do not apply the new-password policy to it (422).
    old_password: String,
    #[serde(deserialize_with = "password")]
    new_password: String,
}
impl ChangePasswordRequest {
    pub(crate) fn new_password_for_fingerprint(&self) -> &str {
        &self.0.new_password
    }

    pub fn old_password_for_verification(&self) -> &str {
        &self.0.old_password
    }
    pub fn new_password_for(&self, stored_username: &str) -> Option<&str> {
        password_for_account(&self.0.new_password, stored_username)
    }
}

#[derive(Deserialize)]
#[serde(transparent, deny_unknown_fields)]
pub struct ConfirmPasswordResetRequest(
    #[serde(deserialize_with = "object_fields")] ConfirmPasswordResetFields,
);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmPasswordResetFields {
    #[serde(deserialize_with = "opaque_token")]
    reset_token: String,
    #[serde(deserialize_with = "password")]
    new_password: String,
}
impl ConfirmPasswordResetRequest {
    pub fn token_for_lookup(&self) -> &str {
        &self.0.reset_token
    }
    pub fn new_password_for(&self, stored_username: &str) -> Option<&str> {
        password_for_account(&self.0.new_password, stored_username)
    }
}
