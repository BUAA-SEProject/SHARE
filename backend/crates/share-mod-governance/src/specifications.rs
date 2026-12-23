use crate::common::*;
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use share_domain::outbox_events::PRIORITY_NORMAL;
use share_storage::PgTx;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScholarSpec {
    name: String,
    aliases: Vec<String>,
    biography: String,
    topic_ids: Vec<Uuid>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    source_author_key: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    orcid: Option<String>,
    evidence: Vec<Evidence>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AchievementSpec {
    #[serde(rename = "type")]
    kind: String,
    title: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    statistical_year: Option<i16>,
    date_precision: String,
    data_scope: String,
    type_details: Value,
    source_url: String,
    source_explanation: String,
    people: Vec<Person>,
    organizations: Vec<OrganizationRelation>,
    topic_ids: Vec<Uuid>,
    keywords: Vec<String>,
}

impl AchievementSpec {
    pub fn bind_applicant(&mut self, id: Uuid, name: String) -> Result<()> {
        if self.people.iter().any(|person| person.scholar_id == Some(id)) {
            return Ok(());
        }
        let normalized = normalize_name(&name);
        let mut matches = self.people.iter_mut().filter(|person| {
            person.scholar_id.is_none() && normalize_name(&person.name) == normalized
        });
        if let Some(person) = matches.next() && matches.next().is_none() {
            person.scholar_id = Some(id);
            return Ok(());
        }
        let role = match self.kind.as_str() {
            "paper" => "author",
            "patent" => "inventor",
            "project" => "participant",
            "award" => "recipient",
            _ => return Err(invalid("成果类型错误")),
        };
        self.people.push(Person {
            name,
            scholar_id: Some(id),
            role: role.into(),
            source_person_key: None,
            order: None,
            evidence: vec![Evidence::PublicUrl {
                url: self.source_url.clone(),
                explanation: self.source_explanation.clone(),
            }],
        });
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Person {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    source_person_key: Option<String>,
    name: String,
    role: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    order: Option<i32>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    scholar_id: Option<Uuid>,
    evidence: Vec<Evidence>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OrganizationRelation {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    organization_id: Option<Uuid>,
    display_name: String,
    role: String,
    evidence: Vec<Evidence>,
}

pub fn orcid_valid(id: &str) -> bool {
    id.len() == 19
        && id.bytes().enumerate().all(|(index, byte)| match index {
            4 | 9 | 14 => byte == b'-',
            18 => byte == b'X' || byte.is_ascii_digit(),
            _ => byte.is_ascii_digit(),
        })
}

pub(crate) fn precision(value: &str) -> bool {
    matches!(value, "day" | "month" | "year" | "unknown")
}
fn code(value: &str, width: usize) -> bool {
    value.len() == width && value.bytes().all(|byte| byte.is_ascii_uppercase())
}
fn date(value: &Value) -> Result<()> {
    check(
        value.is_null()
            || value
                .as_str()
                .is_some_and(|raw| raw.len() == 10 && raw.parse::<NaiveDate>().is_ok()),
    )
}
fn money(row: &Value) -> Result<()> {
    check(
        (row["amount"].is_null() && row["currency"].is_null())
            || (row["amount"].as_f64().is_some_and(|amount| amount >= 0.)
                && code(row["currency"].as_str().unwrap_or_default(), 3)),
    )
}
fn optional_text(value: &Value, width: usize) -> Result<()> {
    if value.is_null() {
        Ok(())
    } else {
        text(value.as_str().unwrap_or_default(), width)
    }
}

pub fn description_field(kind: &Value, field: &str, value: &Value) -> Result<()> {
    let raw = value.as_str().unwrap_or_default();
    match (kind.as_str().unwrap_or_default(), field) {
        ("paper", "paper_kind") => {
            check(matches!(raw, "article" | "conference-paper" | "preprint"))
        }
        ("paper", "venue") => optional_text(value, 300),
        ("paper", "abstract") => optional_text(value, 20000),
        ("paper", "open_access_url") => {
            if value.is_null() {
                Ok(())
            } else {
                https(raw)
            }
        }
        ("paper", "published_on")
        | ("project", "start_on" | "end_on")
        | ("patent", "applied_on" | "granted_on")
        | ("award", "announcement_date") => date(value),
        ("patent", "patent_kind") => check(matches!(
            raw,
            "invention" | "utility_model" | "design" | "unknown"
        )),
        ("patent", "legal_status") => optional_text(value, 200),
        ("patent", "grant_evidence_url") | ("award", "announcement_url") => https(raw),
        ("project", "program") | ("award", "issuer") => optional_text(value, 300),
        ("project", "status") => check(matches!(
            raw,
            "planned" | "ongoing" | "completed" | "terminated" | "unknown"
        )),
        ("project", "amount") => {
            check(value.is_null() || value.as_f64().is_some_and(|amount| amount >= 0.))
        }
        ("project", "currency") => check(value.is_null() || code(raw, 3)),
        ("patent", "applied_on_precision" | "granted_on_precision")
        | ("project", "start_on_precision" | "end_on_precision")
        | ("award", "announcement_date_precision") => check(precision(raw)),
        ("award", "release_status") => check(matches!(
            raw,
            "nominated" | "accepted" | "publicized" | "official" | "unknown"
        )),
        _ => Err(invalid("不允许修改身份字段或未声明字段")),
    }
}

pub fn cross_fields(details: &Value) -> Result<()> {
    if details["type"] == "project" {
        money(details)?;
        if let (Some(start), Some(end)) = (details["start_on"].as_str(), details["end_on"].as_str())
        {
            check(start <= end)?;
        }
    }
    Ok(())
}

pub fn publishable_details(kind: &str, details: &Value) -> Result<()> {
    cross_fields(details)?;
    let field = |name: &str| details[name].as_str().unwrap_or_default();
    match kind {
        "paper" => Ok(()),
        "patent" => {
            check(code(field("office"), 2) && !details["granted_on"].is_null())?;
            date(&details["granted_on"])?;
            text(field("application_number"), 64)?;
            https(field("grant_evidence_url"))
        }
        "project" => {
            text(field("funder"), 300)?;
            text(field("approval_number"), 128)
        }
        "award" => {
            text(field("award_system"), 300)?;
            text(field("category"), 200)?;
            check(
                details["award_year"]
                    .as_i64()
                    .is_some_and(|year| (1000..=9999).contains(&year))
                    && (!details["release_status"].is_string()
                        || details["release_status"] == "official"),
            )?;
            if details["official_entry_id"].is_null() {
                text(field("local_sequence"), 100)?;
            } else {
                text(field("official_entry_id"), 200)?;
            }
            https(field("announcement_url"))
        }
        _ => Err(invalid("成果类型无效")),
    }
}

fn keys(row: &Value, required: &str, optional: &str) -> Result<()> {
    let fields = row.as_object().ok_or_else(|| invalid("需要对象"))?;
    check(
        required
            .split_whitespace()
            .all(|name| fields.contains_key(name))
            && fields.keys().all(|name| {
                required
                    .split_whitespace()
                    .chain(optional.split_whitespace())
                    .any(|key| key == name)
            }),
    )
}

pub(crate) async fn validate_details(
    tx: &mut PgTx<'_>,
    kind: &str,
    details: &Value,
    sources: Option<&[Uuid]>,
    publish: bool,
) -> Result<()> {
    check(details["type"] == kind)?;
    let (required, optional) = match kind {
        "paper" => (
            "type paper_kind doi venue published_on abstract open_access_url",
            "",
        ),
        "patent" => (
            "type office application_number publication_numbers patent_kind applied_on granted_on grant_evidence_url legal_status",
            "applied_on_precision granted_on_precision publication_versions",
        ),
        "project" => (
            "type funder approval_number program start_on end_on status amount currency",
            "start_on_precision end_on_precision funding_events",
        ),
        "award" => (
            "type award_system award_year category grade official_entry_id announcement_url",
            "issuer announcement_date announcement_date_precision release_status identifier_type local_sequence",
        ),
        _ => return Err(invalid("非支持类型")),
    };
    keys(details, required, optional)?;
    if publish {
        publishable_details(kind, details)?;
    } else {
        cross_fields(details)?;
    }
    for (name, value) in details.as_object().unwrap() {
        match name.as_str() {
            "type" => {}
            "office" => check(code(value.as_str().unwrap_or_default(), 2))?,
            "application_number" => text(value.as_str().unwrap_or_default(), 64)?,
            "funder" | "award_system" => text(value.as_str().unwrap_or_default(), 300)?,
            "approval_number" => text(value.as_str().unwrap_or_default(), 128)?,
            "award_year" => check(
                value
                    .as_i64()
                    .is_some_and(|year| (1000..=9999).contains(&year)),
            )?,
            "category" => text(value.as_str().unwrap_or_default(), 200)?,
            "doi" => optional_text(value, 255)?,
            "publication_numbers" => {
                strings(value, 30, 64)?;
                check(value[0].is_string())?;
            }
            "grade" | "local_sequence" => optional_text(value, 100)?,
            "official_entry_id" => optional_text(value, 200)?,
            "identifier_type" => check(matches!(
                value.as_str(),
                Some("official" | "local" | "unknown")
            ))?,
            "publication_versions" | "funding_events" => {
                let records = value.as_array().ok_or_else(|| invalid("需要明细数组"))?;
                check(records.len() <= if kind == "patent" { 30 } else { 100 })?;
                for record in records {
                    let source: Uuid = serde_json::from_value(record["source_record_id"].clone())
                        .map_err(|_| invalid("来源标识无效"))?;
                    if let Some(sources) = sources {
                        check(sources.contains(&source))?;
                    } else {
                        check(
                            sqlx::query_scalar(
                                "SELECT EXISTS(SELECT FROM source_records WHERE public_id=$1)",
                            )
                            .bind(source)
                            .fetch_one(&mut **tx)
                            .await
                            .map_err(db)?,
                        )?;
                    }
                    if kind == "patent" {
                        keys(
                            record,
                            "publication_number office kind_code published_on published_on_precision source_record_id is_grant",
                            "",
                        )?;
                        text(
                            record["publication_number"].as_str().unwrap_or_default(),
                            64,
                        )?;
                        check(
                            code(record["office"].as_str().unwrap_or_default(), 2)
                                && precision(
                                    record["published_on_precision"]
                                        .as_str()
                                        .unwrap_or_default(),
                                )
                                && record["is_grant"].is_boolean(),
                        )?;
                        optional_text(&record["kind_code"], 16)?;
                        date(&record["published_on"])?;
                    } else {
                        keys(
                            record,
                            "year amount currency funder source_record_id evidence",
                            "",
                        )?;
                        check(
                            record["year"]
                                .as_i64()
                                .is_some_and(|year| (1000..=9999).contains(&year)),
                        )?;
                        money(record)?;
                        text(record["funder"].as_str().unwrap_or_default(), 300)?;
                        let proof: Vec<Evidence> =
                            serde_json::from_value(record["evidence"].clone())
                                .map_err(|_| invalid("资助证据错误"))?;
                        evidence(tx, &proof).await?;
                    }
                }
            }
            _ => description_field(&details["type"], name, value)?,
        }
    }
    Ok(())
}

pub fn identity(details: &mut Value) -> Result<Option<String>> {
    let identifier = match details["type"].as_str() {
        Some("paper") => {
            let Some(doi) = details["doi"].as_str() else {
                return Ok(None);
            };
            text(doi, 255)?;
            let normalized = doi.trim().to_lowercase();
            details["doi"] = json!(normalized);
            normalized
        }
        Some("patent") => {
            let raw = details["application_number"].as_str().unwrap_or_default();
            let office = details["office"].as_str().unwrap_or_default();
            let mut number = raw.split_whitespace().collect::<String>().to_uppercase();
            match office {
                "CN" => {
                    number = number.replace('.', "");
                    check(
                        number.len() == 13
                            && number.bytes().take(12).all(|byte| byte.is_ascii_digit())
                            && (number.ends_with('X') || number.as_bytes()[12].is_ascii_digit()),
                    )?;
                    number.insert(12, '.');
                }
                "US" => {
                    number.retain(|ch| !matches!(ch, '/' | ',' | '-' | '.'));
                    check(number.bytes().all(|byte| byte.is_ascii_digit()))?;
                }
                _ => {}
            }
            text(&number, 64)?;
            let key = format!("{office}:{number}");
            details["application_number"] = json!(number);
            key
        }
        Some("project") => format!(
            "{}:{}",
            normalize_name(details["funder"].as_str().unwrap_or_default()),
            details["approval_number"]
                .as_str()
                .unwrap_or_default()
                .trim()
        ),
        Some("award") => json!([
            details["award_system"],
            details["award_year"],
            details["category"],
            details["grade"],
            details["official_entry_id"]
                .as_str()
                .or(details["local_sequence"].as_str())
        ])
        .to_string(),
        _ => return Err(invalid("成果类型错误")),
    };
    text(&identifier, 320)?;
    Ok(Some(identifier))
}

pub fn organization_role(kind: &str, role: &str) -> Result<()> {
    check(matches!(
        (kind, role),
        ("paper", "affiliation")
            | ("patent", "applicant" | "rightsholder")
            | ("project", "host" | "implementer")
            | ("award", "completing_organization")
    ))
}

pub async fn organization(tx: &mut PgTx<'_>, id: Option<Uuid>) -> Result<Option<i64>> {
    let Some(id) = id else { return Ok(None) };
    let org = sqlx::query_scalar(
        "SELECT id FROM organizations WHERE public_id=$1 AND status='active' FOR SHARE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)?;
    check(org.is_some())?;
    Ok(org)
}

pub async fn topics(tx: &mut PgTx<'_>, ids: &[Uuid]) -> Result<Vec<i64>> {
    check(ids.len() <= 20)?;
    let topics =
        sqlx::query_scalar("SELECT id FROM topics WHERE public_id=ANY($1) AND active FOR SHARE")
            .bind(ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(db)?;
    check(topics.len() == ids.len())?;
    Ok(topics)
}

pub async fn attach_sources(tx: &mut PgTx<'_>, id: Uuid, sources: &[Uuid]) -> Result<()> {
    let count=sqlx::query("UPDATE source_records r SET achievement_id=a.id,quality_status='normalized',quarantine_reason=NULL
        FROM achievements a WHERE a.public_id=$1 AND r.public_id=ANY($2) AND r.data_scope=a.data_scope AND (r.achievement_id IS NULL OR r.achievement_id=a.id)")
        .bind(id).bind(sources).execute(&mut **tx).await.map_err(db)?.rows_affected();
    if count != sources.len() as u64 {
        return Err(conflict());
    }
    Ok(())
}

pub struct ValidatedAchievement<'a> {
    spec: &'a AchievementSpec,
    details: Value,
    primary: Option<String>,
    organizations: Vec<Option<i64>>,
    topics: Vec<i64>,
}

pub async fn validate_achievement<'a>(
    tx: &mut PgTx<'_>,
    spec: &'a AchievementSpec,
    sources: Option<&[Uuid]>,
    publish: bool,
) -> Result<ValidatedAchievement<'a>> {
    text(&spec.title, 500)?;
    https(&spec.source_url)?;
    text(&spec.source_explanation, 1000)?;
    check(
        spec.statistical_year
            .is_none_or(|year| (1000..=9999).contains(&year))
            && precision(&spec.date_precision)
            && matches!(spec.data_scope.as_str(), "real" | "simulated"),
    )?;
    check(spec.people.len() <= 5000 && spec.organizations.len() <= 500)?;
    strings(&json!(spec.keywords), 50, 100)?;
    validate_details(tx, &spec.kind, &spec.type_details, sources, publish).await?;
    let mut details = spec.type_details.clone();
    let primary = if publish {
        identity(&mut details)?
    } else {
        None
    };
    for person in &spec.people {
        text(&person.name, 200)?;
        if let Some(source) = &person.source_person_key {
            text(source, 200)?;
        }
        check(
            person.order.is_none_or(|order| order > 0)
                && matches!(
                    (spec.kind.as_str(), person.role.as_str()),
                    ("paper", "author")
                        | (
                            "patent",
                            "inventor" | "individual_applicant" | "individual_rightsholder"
                        )
                        | ("project", "principal_investigator" | "participant")
                        | ("award", "recipient")
                ),
        )?;
        if let Some(scholar) = person.scholar_id {
            check(sqlx::query_scalar("SELECT EXISTS(SELECT FROM scholars WHERE public_id=$1 AND data_scope=$2 AND publication_status NOT IN ('merged','rejected'))").bind(scholar).bind(&spec.data_scope).fetch_one(&mut **tx).await.map_err(db)?)?;
        }
        evidence(tx, &person.evidence).await?;
    }
    let mut organizations = Vec::with_capacity(spec.organizations.len());
    for item in &spec.organizations {
        organization_role(&spec.kind, &item.role)?;
        text(&item.display_name, 240)?;
        evidence(tx, &item.evidence).await?;
        organizations.push(organization(tx, item.organization_id).await?);
    }
    Ok(ValidatedAchievement {
        spec,
        details,
        primary,
        organizations,
        topics: topics(tx, &spec.topic_ids).await?,
    })
}

pub async fn create_achievement(
    tx: &mut PgTx<'_>,
    validated: ValidatedAchievement<'_>,
    sources: &[Uuid],
    owner: Option<Uuid>,
) -> Result<Uuid> {
    let id = Uuid::new_v4();
    let key = insert_achievement(tx, &validated, id, "published").await?;
    let ValidatedAchievement {
        spec,
        organizations,
        ..
    } = validated;
    if !sources.is_empty() {
        attach_sources(tx, id, sources).await?;
    }
    for person in &spec.people {
        let confirmed = person.scholar_id.filter(|id| Some(*id) == owner);
        sqlx::query("INSERT INTO contributions(achievement_id,raw_name,source_author_key,role_code,author_order,evidence,scholar_id,status)
            VALUES($1,$2,$3,$4,$5,$6,(SELECT id FROM scholars WHERE public_id=$7),CASE WHEN $7::uuid IS NULL THEN 'unresolved' ELSE 'confirmed' END)")
            .bind(key).bind(&person.name).bind(&person.source_person_key).bind(&person.role).bind(person.order).bind(json!(person.evidence)).bind(confirmed).execute(&mut **tx).await.map_err(db)?;
    }
    for (item, org) in spec.organizations.iter().zip(organizations) {
        sqlx::query("INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code,confirmed,evidence) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(key).bind(org).bind(&item.display_name).bind(&item.role).bind(org.is_some()).bind(json!(item.evidence)).execute(&mut **tx).await.map_err(db)?;
    }
    emit(tx, Target::Achievement, id, PRIORITY_NORMAL, false).await?;
    Ok(id)
}

async fn insert_achievement(
    tx: &mut PgTx<'_>,
    validated: &ValidatedAchievement<'_>,
    id: Uuid,
    status: &str,
) -> Result<i64> {
    let ValidatedAchievement {
        spec,
        details,
        primary,
        topics,
        ..
    } = validated;
    let key=sqlx::query_scalar("INSERT INTO achievements(type,title,normalized_title,statistical_year,date_precision,primary_identifier,doi,venue,keywords,type_details,data_scope,publication_status,published_at,public_id)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,CASE WHEN $12='published' THEN now() END,$13) RETURNING id")
        .bind(&spec.kind).bind(spec.title.trim()).bind(normalize_name(&spec.title)).bind(spec.statistical_year).bind(&spec.date_precision)
        .bind(primary).bind(details["doi"].as_str()).bind(details["venue"].as_str()).bind(&spec.keywords).bind(details).bind(&spec.data_scope).bind(status).bind(id)
        .fetch_one(&mut **tx).await.map_err(db)?;
    for topic in topics {
        sqlx::query("INSERT INTO achievement_classifications(achievement_id,topic_id,confirmed_by_human) VALUES($1,$2,true)")
            .bind(key).bind(topic).execute(&mut **tx).await.map_err(db)?;
    }
    Ok(key)
}

pub(crate) async fn replacement(
    tx: &mut PgTx<'_>,
    original: &Value,
    id: Uuid,
    sources: &[Uuid],
    spec: &AchievementSpec,
) -> Result<(i64, bool)> {
    check(original["type"] == spec.kind && original["data_scope"] == spec.data_scope)?;
    let mut validated = validate_achievement(tx, spec, Some(sources), false).await?;
    let status = if publishable_details(&spec.kind, &validated.details).is_ok() {
        original["publication_status"]
            .as_str()
            .ok_or_else(conflict)?
    } else {
        "pending_review"
    };
    validated.primary = identity(&mut validated.details)?;
    let key = insert_achievement(tx, &validated, id, status).await?;
    for person in &spec.people {
        sqlx::query("INSERT INTO contributions(achievement_id,raw_name,source_author_key,role_code,author_order,evidence)
            SELECT $1,$2,$3,$4,$5,$6 WHERE NOT EXISTS(SELECT FROM contributions WHERE achievement_id=$7 AND raw_name=$2 AND role_code=$4
            AND EXISTS(SELECT FROM jsonb_array_elements(evidence) item WHERE item->>'source_record_id'=ANY($8::uuid[]::text[])))")
            .bind(key).bind(&person.name).bind(&person.source_person_key).bind(&person.role).bind(person.order).bind(json!(person.evidence))
            .bind(original["id"].as_i64()).bind(sources).execute(&mut **tx).await.map_err(db)?;
    }
    Ok((key, status == "published"))
}

pub(crate) async fn validate_scholar(tx: &mut PgTx<'_>, spec: &ScholarSpec) -> Result<()> {
    text(&spec.name, 200)?;
    strings(&json!(spec.aliases), 50, 200)?;
    check(spec.biography.chars().count() <= 2000 && spec.orcid.as_deref().is_none_or(orcid_valid))?;
    evidence(tx, &spec.evidence).await?;
    topics(tx, &spec.topic_ids).await?;
    if let Some(author) = &spec.source_author_key {
        text(author, 240)?;
    }
    Ok(())
}

pub(crate) async fn insert_scholar(
    tx: &mut PgTx<'_>,
    spec: &ScholarSpec,
    scope: &str,
    public: bool,
) -> Result<(i64, Uuid)> {
    sqlx::query_as("INSERT INTO scholars(name,normalized_name,aliases,orcid,biography,display_topic_ids,data_scope,publication_status)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id,public_id")
        .bind(spec.name.trim()).bind(normalize_name(&spec.name)).bind(&spec.aliases).bind(&spec.orcid).bind(&spec.biography).bind(&spec.topic_ids)
        .bind(scope).bind(if public{"published"}else{"candidate"}).fetch_one(&mut **tx).await.map_err(db)
}

pub async fn create_scholar(
    tx: &mut PgTx<'_>,
    spec: &ScholarSpec,
    sources: &[Uuid],
    contribution: Option<Uuid>,
) -> Result<Uuid> {
    validate_scholar(tx, spec).await?;
    let public = spec
        .evidence
        .iter()
        .any(|item| matches!(item, Evidence::PublicUrl { .. }));
    check(public || contribution.is_some())?;
    let scopes:Vec<String>=sqlx::query_scalar("SELECT data_scope FROM source_records WHERE public_id=ANY($1) UNION SELECT a.data_scope FROM achievements a JOIN contributions c ON c.achievement_id=a.id WHERE c.public_id=$2")
        .bind(sources).bind(contribution).fetch_all(&mut **tx).await.map_err(db)?;
    check(scopes.len() <= 1)?;
    let (key, id) = insert_scholar(
        tx,
        spec,
        scopes.first().map_or("real", String::as_str),
        public,
    )
    .await?;
    if let Some(author) = &spec.source_author_key {
        let source_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT source_id FROM source_records WHERE public_id=ANY($1)",
        )
        .bind(sources)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        check(source_ids.len() == 1)?;
        sqlx::query("INSERT INTO scholar_source_mappings(source_id,external_author_key,scholar_id,evidence) VALUES($1,$2,$3,$4)")
            .bind(source_ids[0]).bind(author).bind(key).bind(json!(spec.evidence)).execute(&mut **tx).await.map_err(db)?;
    }
    if public {
        emit(tx, Target::Scholar, id, PRIORITY_NORMAL, false).await?;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn submission_preserves_matching_signature_and_adds_only_missing_applicants() {
        let owner = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut spec: AchievementSpec = serde_json::from_value(json!({
            "type":"project","title":"课题","statistical_year":null,"date_precision":"unknown",
            "data_scope":"real","type_details":{},"source_url":"https://example.org",
            "source_explanation":"公开名单","organizations":[],"topic_ids":[],"keywords":[],
            "people":[{"name":" 张三 ","role":"principal_investigator","source_person_key":null,
                "order":1,"scholar_id":null,"evidence":[]}]
        })).unwrap();
        spec.bind_applicant(owner, "张三".into()).unwrap();
        spec.bind_applicant(owner, "张三".into()).unwrap();
        assert_eq!(spec.people.len(), 1);
        assert_eq!(spec.people[0].scholar_id, Some(owner));
        assert_eq!(spec.people[0].role, "principal_investigator");
        assert_eq!(spec.people[0].order, Some(1));

        spec.bind_applicant(other, "张三".into()).unwrap();
        assert_eq!(spec.people.len(), 2);
        assert_eq!(spec.people[0].scholar_id, Some(owner));
        assert_eq!(spec.people[1].scholar_id, Some(other));
        assert_eq!(spec.people[1].role, "participant");
        assert_eq!(spec.people[1].evidence.len(), 1);
    }

    #[test]
    fn patent_requires_grant_and_preserves_leading_zeros() {
        let mut details = json!({"type":"patent","office":"US","application_number":"00/123,456","grant_evidence_url":"https://example.org/p","granted_on":null});
        assert!(publishable_details("patent", &details).is_err());
        details["granted_on"] = json!("2024-02-29");
        publishable_details("patent", &details).unwrap();
        assert_eq!(identity(&mut details).unwrap().unwrap(), "US:00123456");
    }
    #[test]
    fn paired_project_values() {
        assert!(cross_fields(&json!({"type":"project","amount":15,"currency":null})).is_err());
        assert!(
            cross_fields(&json!({"type":"project","start_on":"2025-01-01","end_on":"2024-01-01"}))
                .is_err()
        );
    }
}
