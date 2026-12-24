use crate::{common::*, specifications};
use serde::Deserialize;
use serde_json::{Value, json};
use share_domain::outbox_events::{PRIORITY_NORMAL, PRIORITY_VISIBILITY_TIGHTEN};
use share_storage::PgTx;
use sqlx::Acquire;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    target_type: Target,
    target_id: Uuid,
    expected_version: i64,
    published: bool,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reject {
    target_type: Target,
    target_id: Uuid,
    expected_version: i64,
    reason: String,
}

fn transition(kind: Target, status: &str, publish: Option<bool>) -> Result<&'static str> {
    let candidate = matches!(
        (kind, status),
        (Target::Scholar, "candidate") | (Target::Achievement, "pending_review")
    );
    match publish {
        Some(true) if candidate || status == "hidden" => Ok("published"),
        Some(false) if status == "published" => Ok("hidden"),
        None if candidate => Ok("rejected"),
        _ => Err(conflict()),
    }
}

pub async fn lock_target(
    tx: &mut PgTx<'_>,
    actor: i64,
    kind: Target,
    id: Uuid,
    version: i64,
) -> Result<Value> {
    check_version(Some(id), version)?;
    let sql = match kind {
        Target::Achievement => {
            "SELECT to_jsonb(a) FROM achievements a WHERE public_id=$1 AND version=$2 FOR UPDATE"
        }
        Target::Scholar => {
            "SELECT to_jsonb(s) FROM scholars s WHERE public_id=$1 AND version=$2 FOR UPDATE"
        }
    };
    let row: Value = sqlx::query_scalar(sql)
        .bind(id)
        .bind(version)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?
        .ok_or_else(conflict)?;
    recuse(tx, actor, id).await?;
    if matches!(
        row["publication_status"].as_str(),
        Some("rejected" | "merged" | "split")
    ) {
        return Err(conflict());
    }
    Ok(row)
}

async fn publishable(tx: &mut PgTx<'_>, kind: Target, id: Uuid, row: &Value) -> Result<()> {
    match kind {
        Target::Achievement => {
            text(row["title"].as_str().unwrap_or_default(), 500)?;
            let source:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM source_records r JOIN achievements a ON a.id=r.achievement_id
                WHERE a.public_id=$1 AND r.data_scope=a.data_scope AND r.quality_status='normalized' AND btrim(r.use_basis)<>'' AND btrim(r.source_record_key)<>'')
                OR EXISTS(SELECT FROM review_cases WHERE decision='create' AND target_public_id=$1 AND decision_payload->'achievement_spec'->>'source_url' LIKE 'https://%')")
                .bind(id).fetch_one(&mut **tx).await.map_err(db)?;
            check(source)?;
            specifications::publishable_details(
                row["type"].as_str().unwrap_or_default(),
                &row["type_details"],
            )?;
        }
        Target::Scholar => {
            text(row["name"].as_str().unwrap_or_default(), 200)?;
            let basis:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM contributions c JOIN achievements a ON a.id=c.achievement_id
                JOIN scholars s ON s.id=c.scholar_id WHERE s.public_id=$1 AND c.status='confirmed' AND a.publication_status='published' AND a.data_scope=s.data_scope)
                OR EXISTS(SELECT FROM scholar_source_mappings m JOIN scholars s ON s.id=m.scholar_id WHERE s.public_id=$1 AND m.status='active'
                AND EXISTS(SELECT FROM jsonb_array_elements(m.evidence) ev WHERE ev->>'kind'='public_url' AND ev->>'url' LIKE 'https://%'))
                OR EXISTS(SELECT FROM review_cases r WHERE target_public_id=$1 AND decision='create' AND EXISTS
                (SELECT FROM jsonb_array_elements(r.decision_payload->'scholar_spec'->'evidence') ev WHERE ev->>'kind'='public_url'))")
                .bind(id).fetch_one(&mut **tx).await.map_err(db)?;
            check(basis)?;
        }
    }
    Ok(())
}

async fn change_state(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    kind: Target,
    id: Uuid,
    version: i64,
    publish: Option<bool>,
    reason: &str,
) -> Result<Value> {
    text(reason, 1000)?;
    let row = lock_target(tx, admin.actor, kind, id, version).await?;
    let status = transition(
        kind,
        row["publication_status"].as_str().unwrap_or_default(),
        publish,
    )?;
    if publish == Some(true) {
        publishable(tx, kind, id, &row).await?;
    }
    let sql=match kind {
        Target::Achievement=>"UPDATE achievements SET publication_status=$2,version=version+1,updated_at=now(),
            published_at=CASE WHEN $2='published' THEN now() ELSE published_at END WHERE public_id=$1",
        Target::Scholar=>"UPDATE scholars SET publication_status=$2,version=version+1,updated_at=now() WHERE public_id=$1",
    };
    sqlx::query(sql)
        .bind(id)
        .bind(status)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    let operation = if publish.is_some() {
        "set_publication"
    } else {
        "reject_candidate"
    };
    admin
        .audit(
            tx,
            operation,
            (kind.kind(), id),
            version,
            reason,
            json!({"before":row["publication_status"],"after":status}),
        )
        .await?;
    if let Some(published) = publish {
        emit(tx, kind, id, PRIORITY_NORMAL, !published).await?;
        Ok(
            json!({"target_id":id,"status":status,"version":version+1,"public_visibility_version":version+1,"views_rebuilding":true}),
        )
    } else {
        let case:Option<Uuid>=sqlx::query_scalar("SELECT public_id FROM review_cases WHERE target_public_id=$1 AND target_type=$2 ORDER BY id DESC LIMIT 1")
            .bind(id).bind(kind.kind()).fetch_optional(&mut **tx).await.map_err(db)?;
        Ok(
            json!({"target_type":kind,"target_id":id,"status":status,"version":version+1,"review_case_id":case}),
        )
    }
}

pub async fn set_publication(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<Publication>,
) -> Reply {
    admin
        .run(
            "set_publication",
            Some(input.target_id),
            &body,
            async |tx| {
                change_state(
                    tx,
                    &admin,
                    input.target_type,
                    input.target_id,
                    input.expected_version,
                    Some(input.published),
                    &input.reason,
                )
                .await
            },
        )
        .await
}

pub async fn reject_candidate(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<Reject>,
) -> Reply {
    admin
        .run(
            "reject_candidate",
            Some(input.target_id),
            &body,
            async |tx| {
                change_state(
                    tx,
                    &admin,
                    input.target_type,
                    input.target_id,
                    input.expected_version,
                    None,
                    &input.reason,
                )
                .await
            },
        )
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    scholar_id: Uuid,
    expected_version: i64,
    evidence: Vec<Evidence>,
    reason: String,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Removal {
    Unresolved,
    Rejected,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    contribution_status: Removal,
    expected_version: i64,
    evidence: Vec<Evidence>,
    reason: String,
}

pub enum Relation {
    Link(Uuid),
    Remove(Removal),
}

#[derive(sqlx::FromRow)]
struct Contribution {
    achievement: Uuid,
    raw_name: String,
    scope: String,
    publication_status: String,
    scholar: Option<Uuid>,
    version: i64,
}

pub struct ContributionChange<'a> {
    pub id: Uuid,
    pub version: i64,
    pub relation: Relation,
    pub evidence: &'a [Evidence],
    pub reason: &'a str,
    pub achievement: Option<Uuid>,
}

pub async fn change_contribution(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    change: ContributionChange<'_>,
) -> Result<Value> {
    let id = change.id;
    text(change.reason, 1000)?;
    check_version(Some(id), change.version)?;
    evidence(tx, change.evidence).await?;
    let row = lock_contribution(tx, id).await?.ok_or_else(conflict)?;
    apply_contribution(tx, admin, row, change, None).await
}

async fn lock_contribution(tx: &mut PgTx<'_>, id: Uuid) -> Result<Option<Contribution>> {
    sqlx::query_as(
        "SELECT a.public_id achievement,a.data_scope scope,a.publication_status,
        s.public_id scholar,c.raw_name,c.version FROM contributions c
        JOIN achievements a ON a.id=c.achievement_id LEFT JOIN scholars s ON s.id=c.scholar_id
        WHERE c.public_id=$1 FOR UPDATE OF a,c",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)
}

async fn apply_contribution(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    row: Contribution,
    change: ContributionChange<'_>,
    note: Option<&str>,
) -> Result<Value> {
    let id = change.id;
    if row.version != change.version
        || matches!(
            row.publication_status.as_str(),
            "merged" | "split" | "rejected"
        )
    {
        return Err(conflict());
    }
    check(
        change
            .achievement
            .is_none_or(|expected| expected == row.achievement),
    )?;
    recuse(tx, admin.actor, id).await?;
    let published = row.publication_status == "published";
    let (operation, status, scholar) = match change.relation {
        Relation::Link(scholar) => {
            recuse(tx, admin.actor, scholar).await?;
            ("link_contributor", "confirmed", Some(scholar))
        }
        Relation::Remove(removal) => {
            if row.scholar.is_none() {
                return Err(conflict());
            }
            let status = match removal {
                Removal::Unresolved => "unresolved",
                Removal::Rejected => "rejected",
            };
            ("set_contribution_status", status, None)
        }
    };
    let priority = if row.scholar.is_some() && row.scholar != scholar {
        PRIORITY_VISIBILITY_TIGHTEN
    } else {
        PRIORITY_NORMAL
    };
    // 按固定顺序锁定新旧学者。同一学者只递增一次，候选学者发布也使用本次版本。
    let affected: Vec<Uuid> = sqlx::query_scalar(
        "SELECT public_id FROM scholars WHERE public_id=$1
            OR (public_id=$2 AND data_scope=$3 AND publication_status NOT IN ('rejected','merged'))
         ORDER BY public_id FOR UPDATE",
    )
    .bind(row.scholar.filter(|old| Some(*old) != scholar))
    .bind(scholar)
    .bind(&row.scope)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    if scholar.is_some_and(|id| !affected.contains(&id)) {
        return Err(conflict());
    }
    update_linked_scholars(tx, &affected, scholar, published, &row.raw_name).await?;
    let response=sqlx::query_scalar("UPDATE contributions SET scholar_id=(SELECT id FROM scholars WHERE public_id=$2),status=$3,
        evidence=evidence || $4::jsonb,version=version+1,updated_at=now() WHERE public_id=$1 RETURNING jsonb_build_object(
        'id',public_id,'achievement_id',$5::uuid,'role',role_code,'source_person_ref',coalesce(source_author_key,raw_name),
        'scholar_id',$2::uuid,'order',author_order,'status',status,'evidence_ref',public_id::text,'version',version)")
        .bind(id).bind(scholar).bind(status).bind(json!(change.evidence)).bind(row.achievement).fetch_one(&mut **tx).await.map_err(db)?;
    sqlx::query("UPDATE achievements SET version=version+1,updated_at=now() WHERE public_id=$1")
        .bind(row.achievement)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    if published {
        emit_change(
            tx,
            Target::Achievement,
            row.achievement,
            priority,
            false,
            Some("contribution_link"),
        )
        .await?;
    }
    for id in affected {
        emit_change(
            tx,
            Target::Scholar,
            id,
            priority,
            false,
            Some("contribution_link"),
        )
        .await?;
    }
    let mut details =
        json!({"previous_scholar_id":row.scholar,"scholar_id":scholar,"status":status});
    if let Some(note) = note {
        details["evidence_note"] = json!(note);
    }
    admin
        .audit(
            tx,
            operation,
            ("contribution", id),
            change.version,
            change.reason,
            details,
        )
        .await?;
    Ok(response)
}

pub async fn link_contributor(
    admin: AdminWrite,
    Id(id): Id,
    StrictJson(input, body): StrictJson<Link>,
) -> Reply {
    admin
        .run("link_contributor", Some(id), &body, async |tx| {
            let response = change_contribution(
                tx,
                &admin,
                ContributionChange {
                    id,
                    version: input.expected_version,
                    relation: Relation::Link(input.scholar_id),
                    evidence: &input.evidence,
                    reason: &input.reason,
                    achievement: None,
                },
            )
            .await?;
            close_link_reviews(tx, &[id], admin.actor, &input.reason).await?;
            Ok(response)
        })
        .await
}

pub async fn set_contribution_status(
    admin: AdminWrite,
    Id(id): Id,
    StrictJson(input, body): StrictJson<Status>,
) -> Reply {
    admin
        .run("set_contribution_status", Some(id), &body, async |tx| {
            change_contribution(
                tx,
                &admin,
                ContributionChange {
                    id,
                    version: input.expected_version,
                    relation: Relation::Remove(input.contribution_status),
                    evidence: &input.evidence,
                    reason: &input.reason,
                    achievement: None,
                },
            )
            .await
        })
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchLink {
    scholar_id: Uuid,
    contribution_ids: Vec<Uuid>,
    reason: String,
    evidence_url: Option<String>,
    evidence_note: Option<String>,
}

impl BatchLink {
    fn proof(&self) -> Result<Vec<Evidence>> {
        check((1..=50).contains(&self.contribution_ids.len()))?;
        text(&self.reason, 1000)?;
        if let Some(note) = &self.evidence_note {
            text(note, 1000)?;
        }
        let Some(url) = &self.evidence_url else {
            return Ok(vec![]);
        };
        https(url)?;
        Ok(vec![Evidence::PublicUrl {
            url: url.clone(),
            explanation: self.evidence_note.as_ref().unwrap_or(&self.reason).clone(),
        }])
    }

    async fn link(
        &self,
        tx: &mut PgTx<'_>,
        admin: &AdminWrite,
        id: Uuid,
        proof: &[Evidence],
    ) -> Result<()> {
        let row = lock_contribution(tx, id)
            .await?
            .ok_or_else(|| db(sqlx::Error::RowNotFound))?;
        let change = ContributionChange {
            id,
            version: row.version,
            relation: Relation::Link(self.scholar_id),
            evidence: proof,
            reason: &self.reason,
            achievement: None,
        };
        apply_contribution(tx, admin, row, change, self.evidence_note.as_deref()).await?;
        close_link_reviews(tx, &[id], admin.actor, &self.reason).await
    }
}

pub async fn batch_link(admin: AdminWrite, StrictJson(input, body): StrictJson<BatchLink>) -> Reply {
    let proof = input.proof()?;
    admin.run("batch_link_contributions", Some(input.scholar_id), &body, async |tx| {
        let mut seen = HashSet::new();
        let mut results = Vec::new();
        let mut succeeded = 0;
        for &id in &input.contribution_ids {
            let error = if seen.insert(id) {
                let mut item = tx.begin().await.map_err(db)?;
                match input.link(&mut item, &admin, id, &proof).await {
                    Ok(()) => {
                        item.commit().await.map_err(db)?;
                        None
                    }
                    Err(err) if err.status_code().is_client_error() => {
                        item.rollback().await.map_err(db)?;
                        Some(err.to_response("").code)
                    }
                    Err(err) => return Err(err),
                }
            } else {
                Some("DUPLICATE_CONTRIBUTION".into())
            };
            let status = if error.is_none() {
                succeeded += 1;
                "succeeded"
            } else {
                "failed"
            };
            results.push(json!({"contribution_id":id,"status":status,"error":error}));
        }
        Ok(json!({"scholar_id":input.scholar_id,"succeeded_count":succeeded,
            "failed_count":results.len()-succeeded,"results":results}))
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_allowed_transitions() {
        for (kind, candidate) in [
            (Target::Achievement, "pending_review"),
            (Target::Scholar, "candidate"),
        ] {
            assert_eq!(transition(kind, candidate, None).unwrap(), "rejected");
            assert_eq!(
                transition(kind, candidate, Some(true)).unwrap(),
                "published"
            );
            assert_eq!(
                transition(kind, "published", Some(false)).unwrap(),
                "hidden"
            );
            assert_eq!(transition(kind, "hidden", Some(true)).unwrap(), "published");
            for state in ["rejected", "merged", "split"] {
                for action in [None, Some(true), Some(false)] {
                    assert!(transition(kind, state, action).is_err());
                }
            }
            assert!(transition(kind, "hidden", None).is_err());
            assert!(transition(kind, candidate, Some(false)).is_err());
        }
    }
    #[test]
    fn strict_mutations() {
        let mut body = json!({"target_type":"scholar","target_id":Uuid::new_v4(),"expected_version":1,"reason":"说明","published":true});
        assert!(serde_json::from_value::<Publication>(body.clone()).is_ok());
        body["extra"] = json!(false);
        assert!(serde_json::from_value::<Publication>(body).is_err());
        assert!(serde_json::from_value::<Status>(json!({"contribution_status":"confirmed","expected_version":1,"reason":"说明","evidence":[]})).is_err());
    }
    #[test]
    fn batch_size_and_optional_evidence() {
        let mut body = json!({"scholar_id":Uuid::new_v4(),"contribution_ids":[],"reason":"确认署名"});
        let parse = |v: &Value| serde_json::from_value::<BatchLink>(v.clone()).unwrap().proof();
        assert!(parse(&body).is_err());
        body["contribution_ids"] = json!(vec![Uuid::new_v4();51]);
        assert!(parse(&body).is_err());
        body["contribution_ids"] = json!([Uuid::new_v4()]);
        assert!(parse(&body).unwrap().is_empty());
        body["evidence_url"] = json!("http://example.org");
        assert!(parse(&body).is_err());
        body["evidence_url"] = json!("https://example.org");
        assert_eq!(parse(&body).unwrap().len(), 1);
        body["extra"] = json!(1);
        assert!(serde_json::from_value::<BatchLink>(body).is_err());
    }
}
