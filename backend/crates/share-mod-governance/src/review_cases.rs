pub(crate) mod corrections;

use crate::{
    change_requests::{Material, materials, read_target, require_owner},
    common::*,
    publications::{ContributionChange, Relation, change_contribution, lock_target},
    specifications::{self, AchievementSpec, ScholarSpec},
};
use async_trait::async_trait;
use axum::{Json, extract::State};
use corrections::Proposal;
use serde::Deserialize;
use serde_json::{Value, json};
use share_core::{
    AppError, AppState,
    tx_handoffs::{AutoReviewCaseInput, NotificationEnqueueInput, ReviewCaseTxWriter},
};
use share_domain::{AccountId, ReviewCaseId, outbox_events::PRIORITY_NORMAL};
use share_storage::PgTx;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub struct GovernanceReviewCaseWriter;

fn valid_case(case_type: &str) -> bool {
    matches!(
        case_type,
        "field_missing"
            | "identity_unknown"
            | "identifier_conflict"
            | "possible_duplicate"
            | "classification_unmapped"
            | "source_format_changed"
            | "governance"
    )
}
fn valid_severity(severity: &str) -> bool {
    matches!(severity, "S1" | "S2" | "S3")
}

#[async_trait]
impl ReviewCaseTxWriter for GovernanceReviewCaseWriter {
    async fn open_auto_case(
        &self,
        tx: &mut PgTx<'_>,
        input: AutoReviewCaseInput,
    ) -> Result<ReviewCaseId> {
        check(
            valid_case(&input.case_type)
                && valid_severity(&input.severity)
                && input.candidates.is_array(),
        )?;
        let id=sqlx::query_scalar("INSERT INTO review_cases(case_type,severity,target_type,target_public_id,source_record_ids,quarantine_reason,candidates)
            VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING public_id")
            .bind(input.case_type).bind(input.severity).bind(input.target_type).bind(input.target_public_id).bind(input.source_record_ids)
            .bind(input.quarantine_reason).bind(input.candidates).fetch_one(&mut **tx).await.map_err(db)?;
        Ok(ReviewCaseId(id))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseQuery {
    case_type: Option<String>,
    severity: Option<String>,
    status: Option<String>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

const VIEW:&str="SELECT jsonb_build_object('id',r.public_id,'severity',r.severity,'case_type',r.case_type,
    'type',coalesce(r.target_type,'source_record'),'target_type',coalesce(r.target_type,'source_record'),
    'target_id',coalesce(r.target_public_id,r.source_record_ids[1],(r.candidates->0->>'target_id')::uuid),'source_record_ids',r.source_record_ids,
    'source_record_version',coalesce((SELECT max(content_version) FROM source_records WHERE public_id=ANY(r.source_record_ids)),0),
    'target_version',coalesce((SELECT candidate->'version' FROM jsonb_array_elements(r.candidates) candidate WHERE candidate->>'target_id'=r.target_public_id::text LIMIT 1),
        (SELECT details->'target_version' FROM audit_logs WHERE target_public_id=r.public_id AND operation_id='submit_governance_issue' ORDER BY id DESC LIMIT 1)),
    'target_summary',CASE r.target_type
        WHEN 'contribution' THEN (
            SELECT jsonb_build_object('kind','contribution','raw_name',c.raw_name,'role_code',c.role_code,
                'raw_affiliation',c.raw_affiliation,'status',c.status,'achievement_id',a.public_id,
                'achievement_title',a.title,'achievement_type',a.type,'statistical_year',a.statistical_year,
                'organizations',ARRAY(SELECT DISTINCT o.canonical_name FROM organizations o
                    WHERE o.id IN (SELECT c.affiliation_org_id UNION ALL
                        SELECT organization_id FROM achievement_organizations
                        WHERE achievement_id=a.id AND c.affiliation_org_id IS NULL) ORDER BY 1))
            FROM contributions c JOIN achievements a ON a.id=c.achievement_id WHERE c.public_id=r.target_public_id)
        WHEN 'achievement' THEN (
            SELECT jsonb_build_object('kind','achievement','title',a.title,'achievement_type',a.type,
                'statistical_year',a.statistical_year,'organizations',ARRAY(
                    SELECT DISTINCT o.canonical_name FROM achievement_organizations ao
                    JOIN organizations o ON o.id=ao.organization_id WHERE ao.achievement_id=a.id ORDER BY 1))
            FROM achievements a WHERE a.public_id=r.target_public_id)
        WHEN 'scholar' THEN (
            SELECT jsonb_build_object('kind','scholar','name',s.name,'aliases',s.aliases,'work_count',
                (SELECT count(DISTINCT achievement_id) FROM contributions WHERE scholar_id=s.id AND status='confirmed'))
            FROM scholars s WHERE s.public_id=r.target_public_id)
        ELSE (SELECT jsonb_build_object('kind','source_record','source_name',ds.name,'source_code',ds.source_code,
            'source_record_key',sr.source_record_key,'source_url',sr.source_url,'quarantine_reason',sr.quarantine_reason)
            FROM source_records sr JOIN data_sources ds ON ds.id=sr.source_id WHERE sr.public_id=r.source_record_ids[1])
        END,
    'candidates',coalesce((SELECT jsonb_agg(item || CASE WHEN s.id IS NULL THEN '{}'::jsonb ELSE (
        WITH works AS (
            SELECT c.achievement_id,c.affiliation_org_id FROM contributions c
            WHERE c.scholar_id=s.id AND c.status='confirmed'
        )
        SELECT jsonb_build_object('work_count',(SELECT count(DISTINCT achievement_id) FROM works),
            'organizations',ARRAY(SELECT DISTINCT o.canonical_name FROM works w
                LEFT JOIN achievement_organizations ao ON ao.achievement_id=w.achievement_id AND w.affiliation_org_id IS NULL
                JOIN organizations o ON o.id=coalesce(w.affiliation_org_id,ao.organization_id) ORDER BY 1 LIMIT 3),
            'sample_titles',ARRAY(SELECT a.title FROM achievements a WHERE a.id IN (SELECT achievement_id FROM works)
                ORDER BY a.statistical_year DESC NULLS LAST,a.id LIMIT 2))
        ) END ORDER BY pos)
        FROM jsonb_array_elements(r.candidates) WITH ORDINALITY candidates(item,pos)
        LEFT JOIN scholars s ON item->>'target_type'='scholar' AND s.public_id=(item->>'target_id')::uuid),'[]'::jsonb),
    'proposal',r.proposal,'submitted_by',submitter.public_id,
    'evidence',coalesce(r.proposal->'evidence','[]') || coalesce((SELECT details->'materials' FROM audit_logs
    WHERE target_public_id=r.public_id AND operation_id='submit_governance_issue' ORDER BY id DESC LIMIT 1),'[]') || coalesce((SELECT details->'evidence' FROM audit_logs
    WHERE target_public_id=r.public_id AND operation_id='resolve_review_case' ORDER BY id DESC LIMIT 1),'[]'),
    'quarantine_reason',r.quarantine_reason,'decision',r.decision,'decision_payload',r.decision_payload,
    'status',r.status,'reason',r.reason,'version',r.version,'created_at',r.created_at,'resolved_at',r.resolved_at)";
const FROM_CASES: &str =
    " FROM review_cases r LEFT JOIN accounts submitter ON submitter.id=r.submitter_account_id ";

fn redact(view: &mut Value) {
    let materials: Vec<_> = view["evidence"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| {
            matches!(
                item["kind"].as_str(),
                Some("institution_page" | "other_public" | "achievement")
            )
        })
        .cloned()
        .collect();
    view["decision_payload"] = Value::Null;
    view["candidates"] = json!([]);
    view["target_summary"] = Value::Null;
    view["quarantine_reason"] = Value::Null;
    view["evidence"] = view["proposal"]
        .get("evidence")
        .cloned()
        .unwrap_or_else(|| json!([]));
    if let Some(proof) = view["evidence"].as_array_mut() {
        proof.extend(materials);
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    target_type: Target,
    target_id: Uuid,
    target_version: i64,
    governance_proposal: Proposal,
    materials: Vec<Material>,
    reason: String,
}

pub async fn submit_governance_issue(
    owner: AccountWrite<false>,
    StrictJson(input, body): StrictJson<Issue>,
) -> Reply {
    let operation = "submit_governance_issue";
    let (kind, id, version) = (input.target_type, input.target_id, input.target_version);
    text(&input.reason, 1000)?;
    materials(&input.materials)?;
    check_version(Some(id), version)?;
    owner.run(operation,Some(id),&body,async |tx| {
        let row=read_target(tx,kind,id,version).await.map_err(|error|match error {
            AppError::NotFound(_)=>conflict(),
            other=>other,
        })?;
        require_owner(tx,owner.actor,kind,id).await?;
        input.governance_proposal.validate(tx,kind,&row).await?;
        let proposal=&body["governance_proposal"];
        let display=&row[if kind==Target::Scholar {"name"} else {"title"}];
        let candidates=json!([{"target_type":kind,"target_id":id,"version":version,"display_name":display,
            "matched_fields":[],"conflicting_fields":[proposal["kind"]],"evidence":proposal["evidence"]}]);
        let case_id=sqlx::query_scalar("INSERT INTO review_cases(case_type,severity,target_type,target_public_id,proposal,submitter_account_id,candidates,reason)
            VALUES('governance','S2',$1,$2,$3,$4,$5,$6) RETURNING public_id")
            .bind(kind.kind()).bind(id).bind(proposal).bind(owner.actor).bind(candidates).bind(&input.reason)
            .fetch_one(&mut **tx).await.map_err(db)?;
        owner.audit(tx,operation,("review_case",case_id),0,&input.reason,json!({"target_id":id,"target_version":version,"materials":body["materials"]})).await?;
        let mut case=view(tx,case_id).await?;
        redact(&mut case);
        Ok(case)
    }).await
}

pub async fn list_review_cases(
    State(state): State<AppState>,
    Auth(context): Auth,
    Filters(query): Filters<CaseQuery>,
) -> Result<Json<Value>> {
    let actor = context.require_admin()?.account_db_id;
    check(
        query.case_type.as_deref().is_none_or(valid_case)
            && query.severity.as_deref().is_none_or(valid_severity)
            && matches!(query.status.as_deref(), None | Some("open" | "resolved")),
    )?;
    let page = Page::new(query.page_size, query.cursor)?;
    let sql=format!("{VIEW},count(*) OVER () {FROM_CASES} WHERE ($1::text IS NULL OR r.case_type=$1) AND ($2::text IS NULL OR r.severity=$2)
        AND r.status=$3 AND r.submitter_account_id IS DISTINCT FROM $4 AND NOT EXISTS (
            SELECT FROM ownership_bindings b JOIN scholars s ON s.id=b.scholar_id WHERE b.account_id=$4 AND b.status='active' AND
            (s.public_id=r.target_public_id OR s.public_id::text=r.proposal->>'proposed_scholar_id'
            OR EXISTS (SELECT FROM jsonb_array_elements(r.candidates) candidate WHERE candidate->>'target_id'=s.public_id::text)
            OR EXISTS (SELECT FROM contributions c JOIN achievements a ON a.id=c.achievement_id WHERE c.scholar_id=s.id AND c.status='confirmed'
                AND (a.public_id=r.target_public_id OR c.public_id=r.target_public_id OR c.public_id::text=r.proposal->>'contribution_id'
                OR EXISTS (SELECT FROM jsonb_array_elements(r.candidates) candidate WHERE candidate->>'target_id'=a.public_id::text)))))
        ORDER BY r.severity,r.created_at,r.id LIMIT $5 OFFSET $6");
    let rows = sqlx::query_as(&sql)
        .bind(query.case_type)
        .bind(query.severity)
        .bind(query.status.as_deref().unwrap_or("open"))
        .bind(actor)
        .bind(page.size)
        .bind(page.offset)
        .fetch_all(&state.pool)
        .await
        .map_err(db)?;
    Ok(page.response(rows))
}

async fn view(tx: &mut PgTx<'_>, id: Uuid) -> Result<Value> {
    let sql = format!("{VIEW} {FROM_CASES} WHERE r.public_id=$1");
    sqlx::query_scalar(&sql)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)
}

fn uuid(value: &Value) -> Option<Uuid> {
    value.as_str()?.parse().ok()
}

async fn check_reviewer(tx: &mut PgTx<'_>, actor: i64, case: &Value) -> Result<()> {
    for field in [
        &case["target_id"],
        &case["proposal"]["proposed_scholar_id"],
        &case["proposal"]["contribution_id"],
    ] {
        if let Some(id) = uuid(field) {
            recuse(tx, actor, id).await?;
        }
    }
    if let Some(candidates) = case["candidates"].as_array() {
        for candidate in candidates {
            if let Some(id) = uuid(&candidate["target_id"]) {
                recuse(tx, actor, id).await?;
            }
        }
    }
    Ok(())
}

pub async fn get_review_case(
    State(state): State<AppState>,
    Auth(context): Auth,
    Id(id): Id,
) -> Result<Json<Value>> {
    let session = context.require_session()?;
    let mut tx = state.pool.begin().await.map_err(db)?;
    let mut case = view(&mut tx, id).await?;
    if uuid(&case["submitted_by"]) == Some(session.account_public_id.0) {
        redact(&mut case);
    } else {
        if !session.is_admin {
            return Err(AppError::Forbidden("无权读取该复核单".into()));
        }
        check_reviewer(&mut tx, session.account_db_id, &case).await?;
    }
    tx.commit().await.map_err(db)?;
    Ok(Json(case))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resolve {
    expected_version: i64,
    decision: String,
    decision_payload: Decision,
    evidence: Vec<Evidence>,
    reason: String,
}

#[derive(Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Link {
        target_type: Target,
        target_id: Uuid,
        target_version: i64,
    },
    Create(NewEntity),
    RetainSeparate {
        #[serde(default)]
        candidate_ids: Vec<Uuid>,
        #[serde(default)]
        expected_versions: HashMap<Uuid, i64>,
    },
    Correct {
        target_type: Target,
        target_id: Uuid,
        target_version: i64,
        patch: Option<Vec<FieldPatch>>,
        governance_proposal: Option<Proposal>,
    },
    Quarantine {
        source_record_ids: Vec<Uuid>,
    },
    OutOfScope {
        source_record_ids: Vec<Uuid>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "target_type", rename_all = "snake_case", deny_unknown_fields)]
enum NewEntity {
    Achievement { achievement_spec: AchievementSpec },
    Scholar { scholar_spec: ScholarSpec },
}

impl Resolve {
    fn validate(&self, payload: &Value) -> Result<()> {
        check(
            self.expected_version >= 1
                && payload["decision"] == self.decision
                && (1..=5).contains(&self.evidence.len()),
        )?;
        text(&self.reason, 1000)?;
        match &self.decision_payload {
            Decision::Link { target_version, .. } => check(*target_version >= 1),
            Decision::Create(_) => Ok(()),
            Decision::Correct {
                target_version,
                patch,
                governance_proposal,
                ..
            } => check(
                *target_version >= 1
                    && patch.is_some() != governance_proposal.is_some()
                    && payload.get("patch").is_some()
                        != payload.get("governance_proposal").is_some()
                    && patch
                        .as_ref()
                        .is_none_or(|list| (1..=30).contains(&list.len())),
            ),
            Decision::RetainSeparate {
                candidate_ids,
                expected_versions,
            } => check(
                (candidate_ids.len() <= 1 && expected_versions.is_empty())
                    || (candidate_ids.len() <= 100
                        && candidate_ids.len() == expected_versions.len()
                        && candidate_ids.iter().collect::<HashSet<_>>().len()
                            == candidate_ids.len()
                        && candidate_ids.iter().all(|id| {
                            expected_versions
                                .get(id)
                                .is_some_and(|version| *version > 0)
                        })),
            ),
            Decision::Quarantine { source_record_ids }
            | Decision::OutOfScope { source_record_ids } => {
                check((1..=1000).contains(&source_record_ids.len()))
            }
        }
    }
}

fn candidates(case: &Value) -> HashMap<Uuid, Target> {
    let mut targets = HashMap::new();
    let mut add = |row: &Value| {
        if let (Some(id), Ok(kind)) = (
            uuid(&row["target_id"]),
            serde_json::from_value(row["target_type"].clone()),
        ) {
            targets.insert(id, kind);
        }
    };
    add(case);
    if let Some(rows) = case["candidates"].as_array() {
        for row in rows {
            add(row);
        }
    }
    targets
}

async fn link_person(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    case: &Value,
    input: &Resolve,
    scholar: Uuid,
) -> Result<()> {
    check(case["target_type"] == "contribution")?;
    let id = uuid(&case["target_id"]).ok_or_else(|| invalid("缺少原始署名"))?;
    let version =
        sqlx::query_scalar("SELECT version FROM contributions WHERE public_id=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
    change_contribution(
        tx,
        admin,
        ContributionChange {
            id,
            version,
            relation: Relation::Link(scholar),
            evidence: &input.evidence,
            reason: &input.reason,
            achievement: None,
        },
    )
    .await?;
    Ok(())
}

async fn exclude_candidate(
    tx: &mut PgTx<'_>,
    actor: i64,
    case: &Value,
    scholar: Uuid,
    reason: &str,
) -> Result<()> {
    let contribution = uuid(&case["target_id"]).ok_or_else(|| invalid("缺少原始署名"))?;
    let saved=sqlx::query("INSERT INTO disambiguation_exclusions
        (pair_kind,primary_scholar_id,organization_id,raw_name,reason,decided_by,source_kind)
        SELECT 'contribution_link',s.id,c.affiliation_org_id,c.raw_name,$3,$4,'human'
        FROM contributions c JOIN scholars s ON s.public_id=$2
        WHERE c.public_id=$1 AND c.status='unresolved' AND c.scholar_id IS NULL
        ON CONFLICT (primary_scholar_id,organization_id,lower(btrim(raw_name)))
        WHERE pair_kind='contribution_link' AND organization_id IS NOT NULL AND raw_name IS NOT NULL
        DO UPDATE SET reason=excluded.reason,decided_by=excluded.decided_by,source_kind='human',evidence_hash=NULL")
        .bind(contribution).bind(scholar).bind(reason).bind(actor).execute(&mut **tx).await.map_err(db)?;
    if saved.rows_affected() != 1 {
        return Err(conflict());
    }
    Ok(())
}

async fn execute(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    case: &Value,
    input: &Resolve,
    payload: &Value,
) -> Result<Option<(Target, Uuid)>> {
    let sources: Vec<Uuid> = serde_json::from_value(case["source_record_ids"].clone())
        .map_err(|_| invalid("案件来源无效"))?;
    let targets = candidates(case);
    let governance = case["case_type"] == "governance" || !case["proposal"].is_null();
    if governance {
        check(matches!(
            input.decision_payload,
            Decision::Correct { .. } | Decision::RetainSeparate { .. }
        ))?;
    }
    match &input.decision_payload {
        Decision::Link {
            target_type,
            target_id,
            target_version,
        } => {
            check(targets.is_empty() || targets.get(target_id) == Some(target_type))?;
            let row =
                lock_target(tx, admin.actor, *target_type, *target_id, *target_version).await?;
            match target_type {
                Target::Scholar => link_person(tx, admin, case, input, *target_id).await?,
                Target::Achievement => {
                    check(!sources.is_empty())?;
                    specifications::attach_sources(tx, *target_id, &sources).await?;
                    sqlx::query("UPDATE achievements SET version=version+1,updated_at=now() WHERE public_id=$1").bind(target_id).execute(&mut **tx).await.map_err(db)?;
                    if row["publication_status"] == "published" {
                        emit(tx, *target_type, *target_id, PRIORITY_NORMAL, false).await?;
                    }
                }
            }
        }
        Decision::Create(entity) => {
            let created = match entity {
                NewEntity::Achievement { achievement_spec } => {
                    check(case["target_type"] != "contribution")?;
                    let validated = specifications::validate_achievement(
                        tx,
                        achievement_spec,
                        Some(&sources),
                        true,
                    )
                    .await?;
                    (
                        Target::Achievement,
                        specifications::create_achievement(tx, validated, &sources, None).await?,
                    )
                }
                NewEntity::Scholar { scholar_spec } => {
                    let contribution = if case["target_type"] == "contribution" {
                        uuid(&case["target_id"])
                    } else {
                        None
                    };
                    let id =
                        specifications::create_scholar(tx, scholar_spec, &sources, contribution)
                            .await?;
                    if contribution.is_some() {
                        link_person(tx, admin, case, input, id).await?;
                    }
                    (Target::Scholar, id)
                }
            };
            return Ok(Some(created));
        }
        Decision::RetainSeparate {
            candidate_ids,
            expected_versions,
        } => {
            if governance {
                check(
                    candidate_ids.len() == 1
                        && expected_versions.len() == 1
                        && Some(candidate_ids[0]) == uuid(&case["target_id"]),
                )?;
                // 驳回建议只关闭案件，不改写期间可能已更新的目标。
                return Ok(None);
            }
            if case["case_type"] == "identity_unknown" {
                let rows = case["candidates"]
                    .as_array()
                    .ok_or_else(|| invalid("案件候选无效"))?;
                if rows.is_empty() {
                    check(candidate_ids.is_empty())?;
                    return Ok(None);
                }
                if let [candidate] = rows.as_slice() {
                    let id =
                        uuid(&candidate["target_id"]).ok_or_else(|| invalid("候选标识无效"))?;
                    check(candidate_ids.is_empty() || candidate_ids.as_slice() == [id])?;
                    let kind = targets.get(&id).ok_or_else(|| invalid("候选类型无效"))?;
                    let version = expected_versions
                        .get(&id)
                        .copied()
                        .or_else(|| candidate["version"].as_i64());
                    if let Some(version) = version {
                        lock_target(tx, admin.actor, *kind, id, version).await?;
                    }
                    if case["target_type"] == "contribution" && *kind == Target::Scholar {
                        exclude_candidate(tx, admin.actor, case, id, &input.reason).await?;
                    }
                    return Ok(None);
                }
            }
            check(candidate_ids.len() >= 2 && candidate_ids.len() == targets.len())?;
            let mut ids = candidate_ids.clone();
            ids.sort_unstable();
            for id in ids {
                let kind = targets
                    .get(&id)
                    .ok_or_else(|| invalid("候选不属于该案件"))?;
                lock_target(tx, admin.actor, *kind, id, expected_versions[&id]).await?;
            }
        }
        Decision::Correct {
            target_type,
            target_id,
            target_version,
            patch,
            governance_proposal,
        } => {
            check(
                targets.get(target_id) == Some(target_type)
                    && governance == governance_proposal.is_some(),
            )?;
            if governance {
                check(
                    uuid(&case["target_id"]) == Some(*target_id)
                        && case["target_type"] == target_type.kind()
                        && payload["governance_proposal"] == case["proposal"],
                )?;
                if case["target_version"]
                    .as_i64()
                    .is_some_and(|version| version != *target_version)
                {
                    return Err(conflict());
                }
            }
            let row =
                lock_target(tx, admin.actor, *target_type, *target_id, *target_version).await?;
            let mut target = corrections::Correction {
                kind: *target_type,
                id: *target_id,
                row,
                admin,
                reason: &input.reason,
            };
            if let Some(patches) = patch {
                target.patch(tx, patches).await?;
            }
            if let Some(proposal) = governance_proposal {
                target.govern(tx, proposal).await?;
            }
        }
        Decision::Quarantine { source_record_ids } | Decision::OutOfScope { source_record_ids } => {
            check(source_record_ids.iter().all(|id| sources.contains(id)))?;
            let (status, reason) = if input.decision == "quarantine" {
                (
                    "quarantined",
                    case["quarantine_reason"]
                        .as_str()
                        .unwrap_or("manual_quarantine"),
                )
            } else {
                ("out_of_scope", "out_of_scope")
            };
            let updated = sqlx::query(
                "UPDATE source_records SET quality_status=$2, quarantine_reason=$3 WHERE public_id=ANY($1)",
            )
            .bind(source_record_ids)
            .bind(status)
            .bind(reason)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
            if updated.rows_affected() != source_record_ids.len() as u64 {
                return Err(conflict());
            }
        }
    }
    Ok(None)
}

pub async fn resolve_review_case(
    admin: AdminWrite,
    Id(id): Id,
    StrictJson(input, body): StrictJson<Resolve>,
) -> Reply {
    let operation = "resolve_review_case";
    admin
        .run(operation, Some(id), &body, async |tx| {
            resolve(tx, &admin, id, &input, &body["decision_payload"]).await
        })
        .await
}

async fn resolve(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    id: Uuid,
    input: &Resolve,
    payload: &Value,
) -> Result<Value> {
    input.validate(payload)?;
    let (status,version,submitter):(String,i64,Option<i64>)=sqlx::query_as("SELECT status,version,submitter_account_id FROM review_cases WHERE public_id=$1 FOR UPDATE")
            .bind(id).fetch_one(&mut **tx).await.map_err(db)?;
    if status != "open" || version != input.expected_version {
        return Err(conflict());
    }
    ensure_not_same_account(admin.actor, submitter)?;
    let case = view(tx, id).await?;
    check_reviewer(tx, admin.actor, &case).await?;
    evidence(tx, &input.evidence).await?;
    let created = execute(tx, admin, &case, input, payload).await?;
    sqlx::query("UPDATE review_cases SET status='resolved',decision=$2,decision_payload=$3,reviewer_account_id=$4,reason=$5,
            version=version+1,resolved_at=now(),target_type=coalesce($6,target_type),target_public_id=coalesce($7,target_public_id) WHERE public_id=$1")
            .bind(id).bind(&input.decision).bind(payload).bind(admin.actor).bind(&input.reason).bind(created.map(|entry|entry.0.kind())).bind(created.map(|entry|entry.1))
            .execute(&mut **tx).await.map_err(db)?;
    let details = json!({
        "decision":input.decision,
        "evidence":input.evidence,
        "target_id":case["target_id"],
        "target_version":case["target_version"].as_i64().or(payload["target_version"].as_i64()),
        "proposal":case["proposal"],
        "proposal_version":case["proposal"].is_object().then_some(version),
        "created_id":created.map(|item|item.1)
    });
    let event = admin
        .audit(
            tx,
            "resolve_review_case",
            ("review_case", id),
            version,
            &input.reason,
            details,
        )
        .await?;
    if let Some(account) = uuid(&case["submitted_by"]) {
        admin
            .state
            .tx_services
            .notification
            .enqueue_in_app_and_email(
                tx,
                NotificationEnqueueInput {
                    recipient_account_id: AccountId(account),
                    event_id: event,
                    template_code: "review_case_resolved".into(),
                    target_kind: Some("review_case".into()),
                    target_public_id: Some(id),
                    summary: format!("复核已处理：{}", input.decision),
                    enqueue_email: true,
                },
            )
            .await?;
    }
    view(tx, id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_nullable_fields_and_rejects_extra_create_fields() {
        let mut payload = json!({"decision":"create","target_type":"scholar","scholar_spec":{
            "name":"学者","aliases":[],"biography":"","topic_ids":[],"source_author_key":null,"orcid":null,
            "evidence":[{"kind":"public_url","url":"https://example.org","explanation":"机构页面"}]
        }});
        assert!(serde_json::from_value::<Decision>(payload.clone()).is_ok());
        payload["scholar_spec"]["publication_status"] = json!("published");
        assert!(serde_json::from_value::<Decision>(payload.clone()).is_err());
        let fields = payload["scholar_spec"].as_object_mut().unwrap();
        fields.remove("publication_status");
        fields.remove("orcid");
        assert!(serde_json::from_value::<Decision>(payload).is_err());
    }

    #[test]
    fn correct_requires_exactly_one_structured_change() {
        let mut payload = json!({"decision":"correct","target_type":"scholar","target_id":Uuid::new_v4(),"target_version":1});
        let validate = |value: &Value| {
            let input:Resolve=serde_json::from_value(json!({"expected_version":1,"decision":"correct","decision_payload":value,
                "evidence":[{"kind":"public_url","url":"https://example.org","explanation":"核实"}],"reason":"核对"})).unwrap();
            input.validate(value)
        };
        assert!(validate(&payload).is_err());
        payload["patch"] =
            json!([{"field_name":"name","current_value":"旧","proposed_value":"新","evidence":[]}]);
        assert!(validate(&payload).is_ok());
        payload["governance_proposal"] = Value::Null;
        assert!(validate(&payload).is_err());
    }
    #[test]
    fn strict_decisions() {
        assert!(serde_json::from_value::<Decision>(json!({"decision":"retain_separate"})).is_ok());
        for name in ["link", "correct", "create", "quarantine", "out_of_scope"] {
            assert!(serde_json::from_value::<Decision>(json!({"decision":name})).is_err());
        }
        let mut payload = json!({"decision":"link","target_type":"scholar","target_id":Uuid::new_v4(),"target_version":1});
        let input:Resolve=serde_json::from_value(json!({"decision":"create","expected_version":1,"decision_payload":payload,"evidence":[{"kind":"public_url","url":"https://example.org","explanation":"核实"}],"reason":"说明"})).unwrap();
        assert!(input.validate(&payload).is_err());
        payload["source_record_ids"] = json!([]);
        assert!(serde_json::from_value::<Decision>(payload).is_err());
    }
    #[test]
    fn hides_reviewer_material() {
        let mut case = json!({"target_summary":{"kind":"source_record"},"proposal":{"evidence":[1]},"evidence":[1,2],"decision_payload":{"private":true},"candidates":[1],"reason":"公开理由","quarantine_reason":"内部"});
        redact(&mut case);
        assert_eq!(case["evidence"], json!([1]));
        assert_eq!(case["candidates"], json!([]));
        assert!(case["target_summary"].is_null());
        assert!(case["decision_payload"].is_null() && case["quarantine_reason"].is_null());
        assert_eq!(case["reason"], "公开理由");
    }
}
