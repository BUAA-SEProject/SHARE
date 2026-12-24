use axum::{
    Json,
    extract::Query,
    extract::rejection::{JsonRejection, QueryRejection},
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use share_core::AppError;
use share_domain::{AchievementId, ClaimStatus, ControlChannel, ScholarId, TopicId};
use url::Url;
use uuid::Uuid;

fn invalid(field: &'static str) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: field.to_owned(),
    }
}

pub trait Validate {
    fn validate(&self) -> Result<(), AppError>;
}

pub fn body<T: Validate>(result: Result<Json<T>, JsonRejection>) -> Result<T, AppError> {
    let value = parse_json(result)?;
    value.validate()?;
    Ok(value)
}

pub(crate) fn parse_json<T>(result: Result<Json<T>, JsonRejection>) -> Result<T, AppError> {
    let Json(value) = result.map_err(|error| match error {
        JsonRejection::JsonSyntaxError(_) => AppError::BadRequest {
            code: "INVALID_JSON",
            message: "JSON 语法错误".into(),
        },
        JsonRejection::BytesRejection(_) if error.status().as_u16() == 413 => {
            AppError::PayloadTooLarge("请求体过大".into())
        }
        _ => invalid("请求体格式错误"),
    })?;
    Ok(value)
}

pub fn query<T: Validate>(result: Result<Query<T>, QueryRejection>) -> Result<T, AppError> {
    let Query(value) = result.map_err(|_| invalid("查询参数格式错误"))?;
    value.validate()?;
    Ok(value)
}

fn check(condition: bool, field: &'static str) -> Result<(), AppError> {
    condition.then_some(()).ok_or_else(|| invalid(field))
}

fn positive(value: i64) -> Result<(), AppError> {
    check(value >= 1, "版本必须至少为 1")
}

fn text(value: &str, limit: usize, field: &'static str) -> Result<(), AppError> {
    check(
        !value.trim().is_empty() && value.chars().count() <= limit,
        field,
    )
}

fn public_url(value: &str) -> Result<(), AppError> {
    let https = value.starts_with("https://")
        && value.chars().count() <= 2048
        && !value.chars().any(|character| {
            character.is_whitespace() || character.is_control() || character == '\\'
        })
        && Url::parse(value).is_ok_and(|url| {
            url.has_host() && url.username().is_empty() && url.password().is_none()
        });
    check(https, "材料链接须为公开 HTTPS 地址")
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    InstitutionPage,
    Achievement,
    OtherPublic,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub kind: MaterialKind,
    pub url: String,
    pub explanation: String,
}

pub(crate) fn materials(items: &[Material]) -> Result<(), AppError> {
    check(
        (1..=5).contains(&items.len()),
        "请提交 1 至 5 条公开关联材料",
    )?;
    for item in items {
        public_url(&item.url)?;
        text(&item.explanation, 1000, "材料关系说明须为 1 至 1000 字")?;
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(transparent)]
pub struct Email(String);

impl Email {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Email {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let input = String::deserialize(deserializer)?;
        let (local, domain) = input
            .trim()
            .rsplit_once('@')
            .ok_or_else(|| D::Error::custom("invalid email"))?;
        let ascii_domain = idna::domain_to_ascii_strict(domain)
            .map_err(|_| D::Error::custom("invalid email domain"))?;
        let normalized = format!("{}@{}", local.to_lowercase(), ascii_domain);
        if normalized.len() > 254 || !email_address::EmailAddress::is_valid(&normalized) {
            return Err(D::Error::custom("invalid email"));
        }
        Ok(Self(normalized))
    }
}

fn evidence(
    channel: ControlChannel,
    email: &Option<Email>,
    items: &[Material],
) -> Result<(), AppError> {
    materials(items)?;
    check(
        channel != ControlChannel::Email || email.is_some(),
        "邮箱验证渠道需要机构邮箱",
    )
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreateClaim {
    pub scholar_id: ScholarId,
    pub control_channel: ControlChannel,
    pub materials: Vec<Material>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub email: Option<Email>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub multi_portal_reason: Option<String>,
}

impl Validate for CreateClaim {
    fn validate(&self) -> Result<(), AppError> {
        evidence(self.control_channel, &self.email, &self.materials)?;
        if let Some(reason) = &self.multi_portal_reason {
            text(reason, 1000, "多门户理由须为 1 至 1000 字")?;
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SupplementClaim {
    pub expected_version: i64,
    pub control_channel: ControlChannel,
    pub materials: Vec<Material>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub email: Option<Email>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub multi_portal_reason: Option<String>,
}

impl Validate for SupplementClaim {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.expected_version)?;
        if let Some(reason) = &self.multi_portal_reason {
            text(reason, 1000, "多门户理由须为 1 至 1000 字")?;
        }
        evidence(self.control_channel, &self.email, &self.materials)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Withdraw {
    pub expected_version: i64,
}

impl Validate for Withdraw {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.expected_version)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EmailChallenge {
    pub email: Email,
    pub evidence_version: i64,
}

impl Validate for EmailChallenge {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.evidence_version)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyEmail {
    pub challenge_id: Uuid,
    pub code: String,
    pub evidence_version: i64,
}

impl Validate for VerifyEmail {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.evidence_version)?;
        check(
            self.code.len() == 6 && self.code.bytes().all(|digit| digit.is_ascii_digit()),
            "请输入六位数字验证码",
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartOrcid {
    pub evidence_version: i64,
}

impl Validate for StartOrcid {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.evidence_version)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrcidCallback {
    pub state: String,
    pub code: String,
}

impl Validate for OrcidCallback {
    fn validate(&self) -> Result<(), AppError> {
        check(
            !self.state.trim().is_empty() && !self.code.trim().is_empty(),
            "授权回调参数不完整",
        )
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactMethod {
    InstitutionPublicEmail,
    InstitutionPublicPhone,
    PublicInstitutionConfirmation,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManualProof {
    pub expected_version: i64,
    pub evidence_version: i64,
    pub contact_method: ContactMethod,
    pub public_source_url: String,
    pub checked_at: DateTime<Utc>,
    pub note: String,
}

impl ManualProof {
    pub(crate) fn validate_fields(&self) -> Result<(), AppError> {
        positive(self.expected_version)?;
        positive(self.evidence_version)?;
        public_url(&self.public_source_url)?;
        text(&self.note, 1000, "核实说明须为 1 至 1000 字")
    }

    pub fn validate_at(&self, now: DateTime<Utc>) -> Result<(), AppError> {
        self.validate_fields()?;
        check(
            (now - Duration::hours(24)..=now).contains(&self.checked_at),
            "核实时刻须在最近 24 小时内",
        )
    }
}

impl Validate for ManualProof {
    fn validate(&self) -> Result<(), AppError> {
        self.validate_at(Utc::now())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimDecision {
    Approve,
    Reject,
    RequestSupplement,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DecideClaim {
    pub expected_version: i64,
    pub decision: ClaimDecision,
    pub reason: String,
}

impl Validate for DecideClaim {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.expected_version)?;
        text(&self.reason, 1000, "审核理由须为 1 至 1000 字")
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EditPortal {
    pub expected_version: i64,
    pub biography: String,
    pub display_topic_ids: Vec<TopicId>,
    pub ordered_achievement_ids: Vec<AchievementId>,
}

impl Validate for EditPortal {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.expected_version)?;
        check(self.biography.chars().count() <= 2000, "简介最多 2000 字")?;
        check(self.display_topic_ids.len() <= 100, "展示领域最多 100 个")?;
        check(
            self.ordered_achievement_ids.len() <= 200,
            "展示成果最多 200 个",
        )
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseBinding {
    pub expected_binding_version: i64,
    pub reason: String,
}

impl Validate for ReleaseBinding {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.expected_binding_version)?;
        text(&self.reason, 1000, "解除理由须为 1 至 1000 字")
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDispute {
    pub scholar_id: ScholarId,
    pub expected_binding_version: i64,
    pub materials: Vec<Material>,
    pub reason: String,
}

impl Validate for CreateDispute {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.expected_binding_version)?;
        materials(&self.materials)?;
        text(&self.reason, 1000, "争议理由须为 1 至 1000 字")
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DisputeDecision {
    Dismiss,
    Revoke,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DecideDispute {
    pub expected_binding_version: i64,
    pub decision: DisputeDecision,
    pub reason: String,
}

impl Validate for DecideDispute {
    fn validate(&self) -> Result<(), AppError> {
        positive(self.expected_binding_version)?;
        text(&self.reason, 1000, "争议决定理由须为 1 至 1000 字")
    }
}

fn default_page_size() -> u8 {
    20
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListClaims {
    pub scope: Option<ClaimScope>,
    pub claim_status: Option<ClaimStatus>,
    #[serde(default = "default_page_size")]
    pub page_size: u8,
    pub cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimScope {
    Mine,
    Review,
}

impl ListClaims {
    pub fn review(&self, admin: bool) -> Result<bool, AppError> {
        match self.scope {
            Some(ClaimScope::Mine) => Ok(false),
            Some(ClaimScope::Review) if !admin => Err(AppError::Forbidden("需要管理员权限".into())),
            _ => Ok(admin),
        }
    }
}

impl Validate for ListClaims {
    fn validate(&self) -> Result<(), AppError> {
        check((1..=50).contains(&self.page_size), "分页大小须为 1 至 50")
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DisputeStatus {
    Open,
    Dismissed,
    Revoked,
    Withdrawn,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListDisputes {
    pub scope: Option<DisputeScope>,
    pub status: Option<DisputeStatus>,
    #[serde(default = "default_page_size")]
    pub page_size: u8,
    pub cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisputeScope {
    Mine,
    Admin,
}

impl ListDisputes {
    pub fn review(&self, admin: bool) -> Result<bool, AppError> {
        match self.scope {
            Some(DisputeScope::Mine) => Ok(false),
            Some(DisputeScope::Admin) if !admin => {
                Err(AppError::Forbidden("需要管理员权限".into()))
            }
            _ => Ok(admin),
        }
    }
}

impl Validate for ListDisputes {
    fn validate(&self) -> Result<(), AppError> {
        check((1..=50).contains(&self.page_size), "分页大小须为 1 至 50")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dispute_scope_does_not_elevate_user() {
        let query = |body| serde_json::from_value::<ListDisputes>(body).unwrap();
        assert!(!query(json!({"scope":"mine"})).review(true).unwrap());
        assert!(query(json!({"scope":"admin"})).review(false).is_err());
        assert!(query(json!({})).review(true).unwrap());
        assert!(!query(json!({})).review(false).unwrap());
    }

    #[test]
    fn claim_list_scope_is_explicit_and_strict() {
        let query = |body| serde_json::from_value::<ListClaims>(body).unwrap();
        assert!(query(json!({})).review(true).unwrap());
        assert!(!query(json!({})).review(false).unwrap());
        assert!(!query(json!({"scope":"mine"})).review(true).unwrap());
        assert!(query(json!({"scope":"review"})).review(true).unwrap());
        assert!(query(json!({"scope":"review"})).review(false).is_err());
        assert!(serde_json::from_value::<ListClaims>(json!({"scope":"all"})).is_err());
    }

    #[test]
    fn supplement_accepts_nonempty_multi_portal_reason() {
        let mut payload = json!({
            "expected_version":1, "control_channel":"manual",
            "materials":[{"kind":"institution_page","url":"https://example.org","explanation":"公开主页"}],
            "multi_portal_reason":"两个研究方向"
        });
        let parse = |body| {
            serde_json::from_value::<SupplementClaim>(body)
                .unwrap()
                .validate()
        };
        assert!(parse(payload.clone()).is_ok());
        payload["multi_portal_reason"] = json!("   ");
        assert!(parse(payload).is_err());
    }
}
