//! SP01 / DI06–09. The private envelope retains the external identity and
//! edition. Neither of these is a database content-version counter.
use crate::{
    award::{Award, AwardError, clean_award},
    envelope::{RowError, SourceRecord, internal_payload, unique_fields},
    paper::{Paper, clean_paper, source_identity},
    patent::{Patent, PatentError, clean_patent, office_and_application},
    project::{Project, ProjectError, clean_project},
};
use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use share_domain::{AchievementType, DataScope};
use share_storage::sha256_hex;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SourceEnvelope {
    source_record_key: String,
    source_version: String,
    #[serde(deserialize_with = "decode_payload")]
    payload: Value,
    use_basis: String,
    data_scope: DataScope,
    captured_at: DateTime<Utc>,
    content_hash: String,
}

/// 采集器在外层保存数据范围，普通 JSONL 则在记录内声明。
pub fn parse_archive_record(bytes: &[u8]) -> Result<SourceRecord, RowError> {
    let Ok(envelope) = serde_json::from_slice::<SourceEnvelope>(bytes) else {
        return crate::envelope::parse_line(bytes);
    };
    let Value::Object(payload) = envelope.payload else {
        return Err(RowError::InvalidEnvelope);
    };
    internal_payload(payload, envelope.data_scope)
}

fn decode_payload<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Value, D::Error> {
    unique_fields(decoder).map(Value::Object)
}

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    Envelope,
    HashMismatch,
    IdentityMismatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineReason {
    Malformed,
    InvalidEnvelope,
    Oversize,
    ScopeMismatch,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LineLocator {
    file_sha256: String,
    line: usize,
    reason: LineReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    RejectedLine(LineReason),
    Normalized,
    MissingIdentity,
    MissingApplication,
    OutOfScope,
    InvalidPaper,
    InvalidPatent,
    InvalidProject,
    MissingProjectTitle,
    InvalidAward,
}

pub enum Cleaned {
    Paper(Paper),
    Patent(Patent),
    Project(Project),
    Award(Award),
}

fn clean(row: &SourceRecord, year: i32) -> Result<Cleaned, Quality> {
    match row.kind {
        AchievementType::Paper => clean_paper(row, year)
            .map(Cleaned::Paper)
            .map_err(|_| Quality::InvalidPaper),
        AchievementType::Patent => {
            clean_patent(row, year)
                .map(Cleaned::Patent)
                .map_err(|e| match e {
                    PatentError::PendingLink => Quality::MissingApplication,
                    _ => Quality::InvalidPatent,
                })
        }
        AchievementType::Project => {
            clean_project(row, year)
                .map(Cleaned::Project)
                .map_err(|e| match e {
                    ProjectError::MissingTitle => Quality::MissingProjectTitle,
                    _ => Quality::InvalidProject,
                })
        }
        AchievementType::Award => clean_award(row, year)
            .map(Cleaned::Award)
            .map_err(|e| match e {
                AwardError::OutOfScope => Quality::OutOfScope,
                _ => Quality::InvalidAward,
            }),
    }
}

pub struct PreparedSource {
    envelope: SourceEnvelope,
    origin: String,
    kind: Option<AchievementType>,
    source_url: Option<String>,
    quality: Quality,
    cleaned: Option<Cleaned>,
}

fn payload_hash(payload: &Value) -> String {
    let mut sorted = payload.clone();
    sorted.sort_all_objects();
    sha256_hex(&serde_json::to_vec(&sorted).expect("JSON value"))
}

// Preserve ordinary keys. Reserve the entire prefix, including keys that
// look like previously generated digests. File bundles may contain several
// providers under a single registry ID. Scope is absent from the DB index.
fn storage_key(registered: &str, origin: &str, scope: DataScope, key: &str) -> String {
    if registered == origin
        && scope == DataScope::Real
        && !key.starts_with("~etl:")
        && key.chars().count() <= 320
    {
        return key.to_owned();
    }
    let identity = serde_json::to_vec(&(origin, scope, key)).expect("source identity");
    format!("~etl:key:{}", sha256_hex(&identity))
}

fn valid(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && !value.contains('\0') && value.chars().count() <= max
}

fn identity(row: &SourceRecord, hash: &str) -> (String, Option<String>) {
    if row.source_record_id.trim().is_empty() {
        return (format!("~etl:missing:{hash}"), None);
    }
    if row.kind == AchievementType::Patent
        && row.source == "dicp_patents"
        && let Ok((_, number)) = office_and_application(row)
    {
        return (number, None);
    }
    if row.kind == AchievementType::Paper {
        return source_identity(row);
    }
    (row.source_record_id.clone(), None)
}

impl PreparedSource {
    /// Refer to a row in the immutable original upload, including lines too
    /// large to keep in memory. A file failure must abort its task instead.
    pub fn rejected_line(
        file_hash: &str,
        line: usize,
        error: RowError,
        scope: DataScope,
        basis: &str,
        at: DateTime<Utc>,
    ) -> Result<Self, InputError> {
        let reason = match error {
            RowError::Malformed => LineReason::Malformed,
            RowError::InvalidEnvelope => LineReason::InvalidEnvelope,
            RowError::Oversize => LineReason::Oversize,
            RowError::Scope => LineReason::ScopeMismatch,
            RowError::ReadFailed | RowError::FileLimit | RowError::UnrecognizableFile => {
                return Err(InputError::Envelope);
            }
        };
        Self::from_locator(
            LineLocator {
                file_sha256: file_hash.into(),
                line,
                reason,
            },
            scope,
            basis,
            at,
        )
    }

    fn from_locator(
        locator: LineLocator,
        scope: DataScope,
        basis: &str,
        at: DateTime<Utc>,
    ) -> Result<Self, InputError> {
        let hash = &locator.file_sha256;
        if locator.line == 0
            || hash.len() != 64
            || !hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || scope == DataScope::Mixed
            || !valid(basis, 2000)
        {
            return Err(InputError::Envelope);
        }
        let payload = json!(locator);
        let key = format!(
            "~etl:line:{}:{hash}:{}",
            crate::evidence::scope_name(scope),
            locator.line
        );
        Ok(Self {
            envelope: SourceEnvelope {
                source_record_key: key,
                source_version: locator.file_sha256,
                content_hash: payload_hash(&payload),
                payload,
                use_basis: basis.into(),
                data_scope: scope,
                captured_at: at,
            },
            origin: String::new(),
            kind: None,
            source_url: None,
            quality: Quality::RejectedLine(locator.reason),
            cleaned: None,
        })
    }

    /// Convert an adapter result to the same envelope used for internal replay.
    /// For a versioned arXiv entry the supplied batch edition is only a fallback.
    pub fn from_record(
        row: &SourceRecord,
        edition: &str,
        basis: &str,
        at: DateTime<Utc>,
    ) -> Result<Self, InputError> {
        let mut payload = json!({
            "kind":row.kind, "source":row.source, "source_record_id":row.source_record_id,
            "source_url":row.source_url, "title":row.title, "source_fields":row.source_fields
        });
        let object = payload.as_object_mut().expect("object");
        for (key, value) in &row.fields {
            if key == "data_scope" || object.insert(key.clone(), value.clone()).is_some() {
                return Err(InputError::Envelope);
            }
        }
        internal_payload(object.clone(), row.data_scope).map_err(|_| InputError::Envelope)?;
        let content_hash = payload_hash(&payload);
        let (source_record_key, version) = identity(row, &content_hash);
        let envelope = SourceEnvelope {
            source_record_key,
            source_version: version.unwrap_or_else(|| edition.into()),
            payload,
            use_basis: basis.into(),
            data_scope: row.data_scope,
            captured_at: at,
            content_hash,
        };
        Self::prepare(envelope, row)
    }

    /// Decode a private, already adapted envelope. Never trust a supplied
    /// digest, scope or adapter key when resolving a source version.
    pub fn parse(bytes: &[u8]) -> Result<Self, InputError> {
        let envelope: SourceEnvelope =
            serde_json::from_slice(bytes).map_err(|_| InputError::Envelope)?;
        if payload_hash(&envelope.payload) != envelope.content_hash {
            return Err(InputError::HashMismatch);
        }
        let payload = envelope.payload.as_object().ok_or(InputError::Envelope)?;
        if payload.contains_key("file_sha256") {
            let locator: LineLocator =
                serde_json::from_value(envelope.payload).map_err(|_| InputError::Envelope)?;
            let line = Self::from_locator(
                locator,
                envelope.data_scope,
                &envelope.use_basis,
                envelope.captured_at,
            )?;
            if line.envelope.source_record_key != envelope.source_record_key
                || line.envelope.source_version != envelope.source_version
            {
                return Err(InputError::IdentityMismatch);
            }
            return Ok(line);
        }
        let row = internal_payload(payload.clone(), envelope.data_scope)
            .map_err(|_| InputError::Envelope)?;
        let (key, version) = identity(&row, &envelope.content_hash);
        if key != envelope.source_record_key
            || version.is_some_and(|v| v != envelope.source_version)
        {
            return Err(InputError::IdentityMismatch);
        }
        Self::prepare(envelope, &row)
    }

    fn prepare(envelope: SourceEnvelope, row: &SourceRecord) -> Result<Self, InputError> {
        if !valid(&envelope.source_record_key, 500)
            || !valid(&envelope.source_version, 128)
            || !valid(&envelope.use_basis, 2000)
            || envelope.data_scope == DataScope::Mixed
            || !valid(&row.source, 64)
            || row.source_record_id.contains('\0')
            || row.source_record_id.chars().count() > 500
            || row
                .source_url
                .as_deref()
                .is_some_and(|u| crate::scholar_input::public_host(u).is_none() || u.contains('\0'))
        {
            return Err(InputError::Envelope);
        }
        let result = if row.source_record_id.trim().is_empty() {
            Err(Quality::MissingIdentity)
        } else {
            clean(row, envelope.captured_at.year())
        };
        Ok(Self {
            envelope,
            origin: row.source.clone(),
            kind: Some(row.kind),
            source_url: row.source_url.clone(),
            quality: result
                .as_ref()
                .err()
                .copied()
                .unwrap_or(Quality::Normalized),
            cleaned: result.ok(),
        })
    }

    /// Bytes for the collector's private object store. The object must be
    /// written before its opaque key is handed to the batch transaction.
    pub fn private_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&self.envelope).expect("private source envelope")
    }

    // Keep the raw adapter fields and the verified envelope inseparable.
    pub(crate) fn raw_record(&self) -> Result<Option<SourceRecord>, InputError> {
        if self.cleaned.is_none() {
            return Ok(None);
        }
        let payload = self
            .envelope
            .payload
            .as_object()
            .ok_or(InputError::Envelope)?;
        internal_payload(payload.clone(), self.envelope.data_scope)
            .map(Some)
            .map_err(|_| InputError::Envelope)
    }

    pub(crate) fn cleaned(&self) -> Option<&Cleaned> {
        self.cleaned.as_ref()
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }
}

#[path = "source_store.rs"]
pub(crate) mod store;
pub use store::{SaveError, Saved, save};

#[cfg(test)]
#[path = "source_tests.rs"]
pub(crate) mod tests;
