//! Request types for the DI10 scholar creation operation.

use serde::{Deserialize, Deserializer, Serialize, de};
use share_core::AppError;
use url::Url;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreateScholarInput {
    pub scholar_spec: ScholarSpec,
    pub evidence: Vec<Evidence>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScholarSpec {
    pub name: String,
    pub aliases: Vec<String>,
    pub biography: String,
    pub topic_ids: Vec<String>,
    #[serde(deserialize_with = "required_nullable")]
    pub source_author_key: Option<SourceAuthorKey>,
    #[serde(deserialize_with = "required_nullable")]
    pub orcid: Option<String>,
    pub evidence: Vec<Evidence>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Evidence {
    PublicUrl {
        url: String,
        explanation: String,
    },
    SourceRecord {
        source_record_id: String,
        source_version: i64,
        explanation: String,
    },
}

impl CreateScholarInput {
    pub(crate) fn validate(&self) -> Result<(), AppError> {
        let spec = &self.scholar_spec;
        check_text(&spec.name, "scholar_spec.name", 1, 200)?;
        if spec.name.trim().is_empty() {
            return Err(invalid_input(
                "scholar_spec.name must contain a non-whitespace character",
            ));
        }
        check_text(&spec.biography, "scholar_spec.biography", 0, 2000)?;
        check_count(spec.aliases.len(), "scholar_spec.aliases", 0, 50)?;
        for alias in &spec.aliases {
            check_text(alias, "scholar_spec.aliases[]", 1, 200)?;
        }
        check_count(spec.topic_ids.len(), "scholar_spec.topic_ids", 0, 20)?;
        for topic_id in &spec.topic_ids {
            check_public_id(topic_id, "scholar_spec.topic_ids[]")?;
        }
        if let Some(orcid) = &spec.orcid {
            let bytes = orcid.as_bytes();
            let valid = bytes.len() == 19
                && bytes.iter().enumerate().all(|(index, byte)| match index {
                    4 | 9 | 14 => *byte == b'-',
                    18 => byte.is_ascii_digit() || *byte == b'X',
                    _ => byte.is_ascii_digit(),
                });
            if !valid {
                return Err(invalid_input("scholar_spec.orcid has an invalid format"));
            }
        }
        validate_evidence(&spec.evidence, "scholar_spec.evidence")?;
        validate_evidence(&self.evidence, "evidence")
    }
}

fn validate_evidence(evidence: &[Evidence], field: &str) -> Result<(), AppError> {
    check_count(evidence.len(), field, 1, 5)?;
    for entry in evidence {
        let (Evidence::PublicUrl { explanation, .. } | Evidence::SourceRecord { explanation, .. }) =
            entry;
        check_text(explanation, "evidence.explanation", 1, 1000)?;
        if explanation.trim().is_empty() {
            return Err(invalid_input("evidence requires a reason"));
        }
        match entry {
            Evidence::PublicUrl { url, .. } => {
                check_text(url, "evidence.url", 1, 2048)?;
                if !url.starts_with("https://")
                    || url.chars().any(char::is_whitespace)
                    || !Url::parse(url).is_ok_and(|parsed| {
                        parsed.username().is_empty()
                            && parsed.password().is_none()
                            && parsed.domain().is_some_and(|host| {
                                let host = host.trim_end_matches('.');
                                host.contains('.')
                                    && !host.ends_with(".localhost")
                                    && !host.ends_with(".local")
                            })
                    })
                {
                    return Err(invalid_input("evidence.url must be a public HTTPS page"));
                }
            }
            Evidence::SourceRecord {
                source_record_id,
                source_version,
                ..
            } => {
                check_public_id(source_record_id, "evidence.source_record_id")?;
                if *source_version < 1 {
                    return Err(invalid_input("evidence.source_version must be at least 1"));
                }
            }
        }
    }
    Ok(())
}

fn check_public_id(value: &str, field: &str) -> Result<(), AppError> {
    if Uuid::parse_str(value).is_ok_and(|id| id.hyphenated().to_string() == value) {
        return Ok(());
    }
    Err(invalid_input(format!(
        "{field} must be a lowercase hyphenated UUID"
    )))
}

fn check_text(value: &str, field: &str, min: usize, max: usize) -> Result<(), AppError> {
    if (min..=max).contains(&value.chars().count()) && !value.contains('\0') {
        return Ok(());
    }
    Err(invalid_input(format!(
        "{field} must contain {min} to {max} characters without NUL"
    )))
}

fn check_count(count: usize, field: &str, min: usize, max: usize) -> Result<(), AppError> {
    if (min..=max).contains(&count) {
        return Ok(());
    }
    Err(invalid_input(format!(
        "{field} must contain {min} to {max} items"
    )))
}

pub(crate) fn invalid_input(message: impl Into<String>) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: message.into(),
    }
}

fn required_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

const MAX_REQUEST_AUTHOR_KEY_CHARS: usize = 300;
const MAX_STORED_AUTHOR_KEY_CHARS: usize = 240;

#[derive(Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct SourceAuthorKey(String);

impl SourceAuthorKey {
    /// Preserve the original request value for request identity.
    pub fn as_input(&self) -> &str {
        &self.0
    }

    /// PostgreSQL varchar lengths are character counts.
    pub fn as_stored(&self) -> &str {
        let end = self
            .0
            .char_indices()
            .nth(MAX_STORED_AUTHOR_KEY_CHARS)
            .map_or(self.0.len(), |(index, _)| index);
        &self.0[..end]
    }
}

impl TryFrom<String> for SourceAuthorKey {
    type Error = de::value::Error;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if !(1..=MAX_REQUEST_AUTHOR_KEY_CHARS).contains(&value.chars().count())
            || value.contains('\0')
        {
            return Err(de::Error::custom(
                "source_author_key must contain 1 to 300 characters without NUL",
            ));
        }
        Ok(Self(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn request() -> Value {
        let evidence = json!({
            "kind": "public_url",
            "url": "https://example.org/scholar",
            "explanation": "Institutional profile"
        });
        json!({
            "scholar_spec": {
                "name": "示例",
                "aliases": [],
                "biography": "",
                "topic_ids": [],
                "source_author_key": null,
                "orcid": null,
                "evidence": [evidence.clone()]
            },
            "evidence": [evidence]
        })
    }

    #[test]
    fn rejects_unknown_fields_at_each_input_level() {
        let mut input = request();
        input["extra"] = json!(true);
        assert!(serde_json::from_value::<CreateScholarInput>(input).is_err());

        let mut input = request();
        input["scholar_spec"]["extra"] = json!(true);
        assert!(serde_json::from_value::<CreateScholarInput>(input).is_err());

        let mut input = request();
        input["evidence"][0]["extra"] = json!(true);
        assert!(serde_json::from_value::<CreateScholarInput>(input).is_err());
    }

    #[test]
    fn nullable_fields_are_required() {
        let input: CreateScholarInput = serde_json::from_value(request()).unwrap();
        assert!(input.scholar_spec.source_author_key.is_none());
        assert!(input.scholar_spec.orcid.is_none());

        for field in ["source_author_key", "orcid"] {
            let mut input = request();
            input["scholar_spec"].as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<CreateScholarInput>(input).is_err());
        }
    }

    #[test]
    fn author_key_is_truncated_on_character_boundaries() {
        for character in ["a", "学", "𠀀"] {
            for length in [1, 239, 240, 241, 300] {
                let original = character.repeat(length);
                let key: SourceAuthorKey = serde_json::from_value(json!(original)).unwrap();
                assert_eq!(key.as_input(), original);
                assert_eq!(key.as_stored(), character.repeat(length.min(240)));
            }
        }
    }

    #[test]
    fn author_key_rejects_lengths_outside_the_request_contract() {
        for length in [0, 301] {
            assert!(serde_json::from_value::<SourceAuthorKey>(json!("学".repeat(length))).is_err());
        }
    }

    #[test]
    fn validates_scholar_fields_at_the_contract_boundaries() {
        let mut input: CreateScholarInput = serde_json::from_value(request()).unwrap();
        let topic_id = "abcdef12-3456-7890-abcd-ef1234567890";
        input.scholar_spec.name = "学".repeat(200);
        input.scholar_spec.aliases = vec!["学".repeat(200); 50];
        input.scholar_spec.biography = "学".repeat(2000);
        input.scholar_spec.topic_ids = vec![topic_id.to_string(); 20];
        input.scholar_spec.orcid = Some("0000-0002-1825-009X".to_string());
        input.validate().unwrap();

        input.scholar_spec.name.push('学');
        assert!(input.validate().is_err());
        input.scholar_spec.name.pop();
        input.scholar_spec.aliases.push("多余".to_string());
        assert!(input.validate().is_err());
        input.scholar_spec.aliases.pop();
        input.scholar_spec.biography.push('学');
        assert!(input.validate().is_err());
        input.scholar_spec.biography.pop();
        input.scholar_spec.topic_ids.push(topic_id.to_string());
        assert!(input.validate().is_err());
        input.scholar_spec.topic_ids.pop();
        input.scholar_spec.topic_ids[0] = topic_id.to_uppercase();
        assert!(input.validate().is_err());
        input.scholar_spec.topic_ids[0] = topic_id.to_string();
        input.scholar_spec.orcid = Some("0000-0002-1825-00X9".to_string());
        assert!(input.validate().is_err());
    }

    #[test]
    fn validates_both_evidence_arrays_and_branch_fields() {
        let mut input = request();
        let record = json!({
            "kind": "source_record",
            "source_record_id": "abcdef12-3456-7890-abcd-ef1234567890",
            "source_version": 1,
            "explanation": "公开来源"
        });
        input["evidence"] = json!(vec![record.clone(); 5]);
        serde_json::from_value::<CreateScholarInput>(input.clone())
            .unwrap()
            .validate()
            .unwrap();

        for (path, invalid_value) in [
            ("/evidence", json!(vec![record; 6])),
            ("/evidence/0/source_version", json!(0)),
            ("/evidence/0/source_record_id", json!("invalid")),
            ("/scholar_spec/evidence", json!([])),
            ("/scholar_spec/evidence/0/url", json!("http://example.org")),
            ("/scholar_spec/evidence/0/url", json!("https://")),
            ("/scholar_spec/evidence/0/explanation", json!("")),
        ] {
            let mut changed = input.clone();
            *changed.pointer_mut(path).unwrap() = invalid_value;
            let error = serde_json::from_value::<CreateScholarInput>(changed)
                .unwrap()
                .validate()
                .unwrap_err();
            assert!(
                matches!(
                    error,
                    AppError::Unprocessable {
                        code: "INVALID_INPUT",
                        ..
                    }
                ),
                "{path}"
            );
        }
    }
}
