use crate::{
    common::*,
    publications::{ContributionChange, Relation, Removal, change_contribution},
    specifications,
};
use serde::Deserialize;
use serde_json::{Value, json};
use share_domain::outbox_events::{PRIORITY_NORMAL, PRIORITY_VISIBILITY_TIGHTEN};
use share_storage::PgTx;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Proposal {
    Identity {
        identifier_kind: String,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        current_value: Option<String>,
        proposed_value: String,
        evidence: Vec<Evidence>,
    },
    PersonRelation {
        contribution_id: Uuid,
        expected_version: i64,
        action: String,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        proposed_scholar_id: Option<Uuid>,
        evidence: Vec<Evidence>,
    },
    OrganizationRelation {
        #[serde(deserialize_with = "Deserialize::deserialize")]
        relation_id: Option<Uuid>,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        organization_id: Option<Uuid>,
        organization_name: String,
        role: String,
        action: String,
        evidence: Vec<Evidence>,
    },
    Classification {
        topic_id: Uuid,
        action: String,
        evidence: Vec<Evidence>,
    },
}

impl Proposal {
    pub(super) async fn validate(
        &self,
        tx: &mut PgTx<'_>,
        kind: Target,
        row: &Value,
    ) -> Result<()> {
        let key = row["id"].as_i64().ok_or_else(conflict)?;
        match self {
            Self::Identity {
                identifier_kind,
                current_value,
                proposed_value,
                evidence: proof,
            } => {
                evidence(tx, proof).await?;
                if identifier_kind == "doi" {
                    let doi = normalized_doi(proposed_value);
                    check(
                        doi.strip_prefix("10.")
                            .and_then(|rest| rest.split_once('/'))
                            .is_some_and(|(prefix, suffix)| {
                                prefix.len() >= 4
                                    && prefix.bytes().all(|byte| byte.is_ascii_digit())
                                    && !suffix.is_empty()
                                    && !suffix.contains(char::is_whitespace)
                            }),
                    )?;
                }
                Correction::replace_identity(
                    kind,
                    &mut row.clone(),
                    identifier_kind,
                    current_value.as_deref(),
                    proposed_value,
                )
            }
            Self::PersonRelation {
                contribution_id,
                expected_version,
                action,
                proposed_scholar_id,
                evidence: proof,
            } => {
                check(
                    matches!(
                        (action.as_str(), proposed_scholar_id),
                        ("link", Some(_)) | ("unlink", None)
                    ) && *expected_version > 0,
                )?;
                evidence(tx, proof).await?;
                let (achievement,scholar,version,scope):(i64,Option<i64>,i64,String)=sqlx::query_as("SELECT c.achievement_id,c.scholar_id,c.version,a.data_scope FROM contributions c JOIN achievements a ON a.id=c.achievement_id WHERE c.public_id=$1 AND a.publication_status NOT IN ('rejected','split','merged') FOR SHARE OF c")
                    .bind(contribution_id).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||invalid("署名不存在"))?;
                if version != *expected_version {
                    return Err(conflict());
                }
                let proposed = if let Some(id) = proposed_scholar_id {
                    Some(sqlx::query_scalar("SELECT id FROM scholars WHERE public_id=$1 AND data_scope=$2 AND publication_status NOT IN ('merged','rejected') FOR SHARE").bind(id).bind(scope).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||invalid("建议学者无效"))?)
                } else {
                    None
                };
                check(
                    scholar != proposed
                        && match kind {
                            Target::Achievement => achievement == key,
                            Target::Scholar => scholar == Some(key) || proposed == Some(key),
                        },
                )
            }
            Self::OrganizationRelation {
                relation_id,
                organization_id,
                organization_name,
                role,
                action,
                evidence: proof,
            } => {
                check(
                    kind == Target::Achievement
                        && matches!(
                            (action.as_str(), relation_id),
                            ("add", None) | ("replace" | "remove", Some(_))
                        ),
                )?;
                specifications::organization_role(row["type"].as_str().unwrap_or_default(), role)?;
                text(organization_name, 240)?;
                specifications::organization(tx, *organization_id).await?;
                if let Some(id) = relation_id {
                    check(sqlx::query_scalar("SELECT EXISTS(SELECT FROM achievement_organizations WHERE public_id=$1 AND achievement_id=$2 AND ($3<>'remove' OR role_code=$4))").bind(id).bind(key).bind(action).bind(role).fetch_one(&mut **tx).await.map_err(db)?)?;
                }
                evidence(tx, proof).await
            }
            Self::Classification {
                topic_id,
                action,
                evidence: proof,
            } => {
                check(matches!(action.as_str(), "add" | "remove"))?;
                specifications::topics(tx, &[*topic_id]).await?;
                evidence(tx, proof).await
            }
        }
    }
}

fn normalized_doi(value: &str) -> String {
    let lower = value.trim().to_lowercase();
    lower
        .strip_prefix("https://doi.org/")
        .or_else(|| lower.strip_prefix("doi:"))
        .unwrap_or(&lower)
        .trim()
        .to_owned()
}

pub(crate) struct Correction<'a> {
    pub kind: Target,
    pub id: Uuid,
    pub row: Value,
    pub admin: &'a AdminWrite,
    pub reason: &'a str,
}

pub(crate) async fn validate_patch(
    tx: &mut PgTx<'_>,
    kind: Target,
    row: &mut Value,
    patches: &[FieldPatch],
) -> Result<()> {
    check((1..=30).contains(&patches.len()))?;
    let mut seen = HashSet::new();
    for patch in patches {
        check(seen.insert(&patch.field_name))?;
        apply_patch(kind, row, patch)?;
        if patch.field_name == "type_details.venue" {
            row["venue"] = patch.proposed_value.clone();
        }
        evidence(tx, &patch.evidence).await?;
    }
    specifications::cross_fields(&row["type_details"])
}

impl Correction<'_> {
    async fn save(&self, tx: &mut PgTx<'_>, priority: i16) -> Result<()> {
        self.persist(tx).await?;
        if self.row["publication_status"] == "published" {
            emit(tx, self.kind, self.id, priority, false).await?;
        }
        Ok(())
    }

    pub(crate) async fn persist(&self, tx: &mut PgTx<'_>) -> Result<()> {
        match self.kind {
            Target::Achievement => {
                let details = &self.row["type_details"];
                specifications::cross_fields(details)?;
                if self.row["publication_status"] == "published" {
                    specifications::publishable_details(
                        self.row["type"].as_str().unwrap_or_default(),
                        details,
                    )?;
                }
                let title = self.row["title"].as_str().unwrap_or_default();
                sqlx::query("UPDATE achievements SET title=$2,normalized_title=$3,statistical_year=$4,
                    keywords=ARRAY(SELECT jsonb_array_elements_text($5)),type_details=$6,venue=$7,doi=$8,primary_identifier=$9,
                    date_precision=$10,version=version+1,updated_at=now() WHERE public_id=$1")
                    .bind(self.id).bind(title).bind(normalize_name(title)).bind(self.row["statistical_year"].as_i64().map(|year|year as i16))
                    .bind(&self.row["keywords"]).bind(details).bind(self.row["venue"].as_str()).bind(self.row["doi"].as_str()).bind(self.row["primary_identifier"].as_str())
                    .bind(self.row["date_precision"].as_str())
                    .execute(&mut **tx).await.map_err(db)?;
            }
            Target::Scholar => {
                let name = self.row["name"].as_str().unwrap_or_default();
                sqlx::query("UPDATE scholars SET name=$2,normalized_name=$3,aliases=ARRAY(SELECT jsonb_array_elements_text($4)),biography=$5,
                    orcid=$6,display_topic_ids=ARRAY(SELECT jsonb_array_elements_text($7)::uuid),version=version+1,updated_at=now() WHERE public_id=$1")
                    .bind(self.id).bind(name).bind(normalize_name(name)).bind(&self.row["aliases"]).bind(self.row["biography"].as_str())
                    .bind(self.row["orcid"].as_str()).bind(&self.row["display_topic_ids"]).execute(&mut **tx).await.map_err(db)?;
            }
        }
        Ok(())
    }

    pub async fn patch(&mut self, tx: &mut PgTx<'_>, patches: &[FieldPatch]) -> Result<()> {
        self.apply_decisions(tx, patches, None).await
    }

    pub(crate) async fn apply_decisions(
        &mut self,
        tx: &mut PgTx<'_>,
        patches: &[FieldPatch],
        source: Option<i64>,
    ) -> Result<()> {
        validate_patch(tx, self.kind, &mut self.row, patches).await?;
        for patch in patches {
            self.record_choice(tx, patch, source).await?;
        }
        self.save(tx, PRIORITY_NORMAL).await
    }

    pub(crate) async fn record_choice(
        &self,
        tx: &mut PgTx<'_>,
        patch: &FieldPatch,
        source: Option<i64>,
    ) -> Result<()> {
        sqlx::query("UPDATE field_decisions SET active=false,version=version+1 WHERE target_type=$1 AND target_public_id=$2 AND field_name=$3 AND active")
                .bind(self.kind.kind()).bind(self.id).bind(&patch.field_name).execute(&mut **tx).await.map_err(db)?;
        sqlx::query("INSERT INTO field_decisions(target_type,target_public_id,field_name,value_kind,field_value,decided_by_account_id,evidence,reason,source_record_id)
                VALUES($1,$2,$3,CASE WHEN $8::bigint IS NULL THEN 'manual' ELSE 'source' END,$4,$5,$6,$7,$8)")
                .bind(self.kind.kind()).bind(self.id).bind(&patch.field_name).bind(&patch.proposed_value).bind(self.admin.actor).bind(json!(patch.evidence)).bind(self.reason).bind(source).execute(&mut **tx).await.map_err(db)?;
        Ok(())
    }

    fn replace_identity(
        kind: Target,
        row: &mut Value,
        field: &str,
        current: Option<&str>,
        proposed: &str,
    ) -> Result<()> {
        let expected = match (kind, row["type"].as_str()) {
            (Target::Scholar, _) => "orcid",
            (Target::Achievement, Some("paper")) => "doi",
            (Target::Achievement, Some("patent")) => "application_number",
            (Target::Achievement, Some("project")) => "approval_number",
            (Target::Achievement, Some("award")) => "official_entry_id",
            _ => return Err(invalid("身份类型错误")),
        };
        check(field == expected)?;
        let old = if matches!(field, "orcid" | "doi") {
            row[field].as_str()
        } else {
            row["type_details"][field].as_str()
        };
        if old != current {
            return Err(conflict());
        }
        text(
            proposed,
            match field {
                "orcid" => 19,
                "doi" => 255,
                "application_number" => 64,
                "approval_number" => 128,
                _ => 200,
            },
        )?;
        if field == "orcid" {
            check(specifications::orcid_valid(proposed) && current != Some(proposed))?;
            row["orcid"] = json!(proposed);
        } else {
            row["type_details"]["type"] = row["type"].clone();
            row["type_details"][field] = if field == "doi" {
                json!(normalized_doi(proposed))
            } else {
                json!(proposed.trim())
            };
            let primary = specifications::identity(&mut row["type_details"])?;
            check(row["type_details"][field].as_str() != current)?;
            row["primary_identifier"] = json!(primary);
            if field == "doi" {
                row["doi"] = row["type_details"][field].clone();
            }
        }
        Ok(())
    }

    pub(super) async fn govern(&mut self, tx: &mut PgTx<'_>, proposal: &Proposal) -> Result<()> {
        let key = self.row["id"].as_i64().ok_or_else(conflict)?;
        match proposal {
            Proposal::Identity {
                identifier_kind,
                current_value,
                proposed_value,
                evidence: proof,
            } => {
                evidence(tx, proof).await?;
                Self::replace_identity(
                    self.kind,
                    &mut self.row,
                    identifier_kind,
                    current_value.as_deref(),
                    proposed_value,
                )?;
            }
            Proposal::PersonRelation {
                contribution_id,
                expected_version,
                action,
                proposed_scholar_id,
                evidence: proof,
            } => {
                let relation = match (action.as_str(), proposed_scholar_id) {
                    ("link", Some(id)) => Relation::Link(*id),
                    ("unlink", None) => Relation::Remove(Removal::Rejected),
                    _ => return Err(invalid("署名操作与建议学者不匹配")),
                };
                let achievement = match self.kind {
                    Target::Achievement => Some(self.id),
                    Target::Scholar => {
                        let involved:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM contributions WHERE public_id=$1 AND scholar_id=$2)")
                            .bind(contribution_id).bind(key).fetch_one(&mut **tx).await.map_err(db)?;
                        check(involved || *proposed_scholar_id == Some(self.id))?;
                        None
                    }
                };
                change_contribution(
                    tx,
                    self.admin,
                    ContributionChange {
                        id: *contribution_id,
                        version: *expected_version,
                        relation,
                        evidence: proof,
                        reason: self.reason,
                        achievement,
                    },
                )
                .await?;
                if self.kind == Target::Scholar {
                    let changed=sqlx::query("UPDATE scholars SET version=version+1,updated_at=now() WHERE id=$1 AND version=$2")
                        .bind(key).bind(self.row["version"].as_i64()).execute(&mut **tx).await.map_err(db)?;
                    if changed.rows_affected() == 1 && self.row["publication_status"] == "published"
                    {
                        emit(
                            tx,
                            Target::Scholar,
                            self.id,
                            PRIORITY_VISIBILITY_TIGHTEN,
                            false,
                        )
                        .await?;
                    }
                }
                return Ok(());
            }
            Proposal::OrganizationRelation {
                relation_id,
                organization_id,
                organization_name,
                role,
                action,
                evidence: proof,
            } => {
                check(self.kind == Target::Achievement)?;
                specifications::organization_role(
                    self.row["type"].as_str().unwrap_or_default(),
                    role,
                )?;
                text(organization_name, 240)?;
                evidence(tx, proof).await?;
                let org = specifications::organization(tx, *organization_id).await?;
                let result=match (action.as_str(),relation_id){
                    ("add",None)=>sqlx::query("INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code,confirmed,evidence) VALUES($1,$2,$3,$4,$5,$6)")
                        .bind(key).bind(org).bind(organization_name).bind(role).bind(org.is_some()).bind(json!(proof)).execute(&mut **tx).await,
                    ("replace",Some(id))=>sqlx::query("UPDATE achievement_organizations SET organization_id=$3,raw_organization_name=$4,role_code=$5,confirmed=$6,evidence=evidence || $7::jsonb WHERE achievement_id=$1 AND public_id=$2")
                        .bind(key).bind(id).bind(org).bind(organization_name).bind(role).bind(org.is_some()).bind(json!(proof)).execute(&mut **tx).await,
                    ("remove",Some(id))=>sqlx::query("DELETE FROM achievement_organizations WHERE achievement_id=$1 AND public_id=$2 AND role_code=$3")
                        .bind(key).bind(id).bind(role).execute(&mut **tx).await,
                    _=>return Err(invalid("机构操作与关系标识不匹配")),
                }.map_err(db)?;
                if result.rows_affected() != 1 {
                    return Err(conflict());
                }
            }
            Proposal::Classification {
                topic_id,
                action,
                evidence: proof,
            } => {
                evidence(tx, proof).await?;
                let topic = specifications::topics(tx, &[*topic_id]).await?[0];
                match (self.kind, action.as_str()) {
                    (Target::Achievement, "add") => {
                        sqlx::query("INSERT INTO achievement_classifications(achievement_id,topic_id,confirmed_by_human) VALUES($1,$2,true)
                            ON CONFLICT(achievement_id,topic_id) DO UPDATE SET confirmed_by_human=true").bind(key).bind(topic).execute(&mut **tx).await.map_err(db)?;
                    }
                    (Target::Achievement, "remove") => {
                        let result=sqlx::query("DELETE FROM achievement_classifications WHERE achievement_id=$1 AND topic_id=$2").bind(key).bind(topic).execute(&mut **tx).await.map_err(db)?;
                        if result.rows_affected() != 1 {
                            return Err(conflict());
                        }
                    }
                    (Target::Scholar, "add" | "remove") => {
                        let ids = self.row["display_topic_ids"]
                            .as_array_mut()
                            .ok_or_else(conflict)?;
                        let value = json!(topic_id);
                        if action == "add" {
                            check(ids.len() < 20 && !ids.contains(&value))?;
                            ids.push(value);
                        } else {
                            check(ids.contains(&value))?;
                            ids.retain(|id| id != &value);
                        }
                    }
                    _ => return Err(invalid("分类操作无效")),
                }
            }
        }
        self.save(tx, PRIORITY_VISIBILITY_TIGHTEN).await
    }
}
