use crate::{
    common::*,
    publications::lock_target,
    review_cases::corrections::{Correction, validate_patch},
    specifications::{self, AchievementSpec},
};
use axum::{
    Json,
    extract::{Path, State, rejection::PathRejection},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use share_core::{AppError, AppState, tx_handoffs::NotificationEnqueueInput};
use share_domain::AccountId;
use share_storage::{PgTx, sha256_hex};
use uuid::Uuid;

type Owner = AccountWrite<false>;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordType {
    Submission,
    Correction,
}

impl RecordType {
    fn name(self) -> &'static str {
        match self {
            Self::Submission => "submission",
            Self::Correction => "correction",
        }
    }

    fn select(self) -> String {
        let (fields,joins)=match self {
            Self::Submission=>("'scholar_id',s.public_id,'scholar_name',s.name,'target_title',r.achievement_payload#>>'{achievement_spec,title}','achievement_spec',r.achievement_payload->'achievement_spec',
                'materials',r.achievement_payload->'materials','result_achievement_id',a.public_id",
                "JOIN scholars s ON s.id=r.scholar_id LEFT JOIN achievements a ON a.id=r.created_achievement_id"),
            Self::Correction=>("'target_type',r.target_type,'target_id',r.target_public_id,'target_version',r.target_version,
                'target_title',coalesce(a.title,s.name),'scholar_name',s.name,'patch',r.patch,'materials',r.evidence",
                "LEFT JOIN scholars s ON r.target_type='scholar' AND s.public_id=r.target_public_id
                 LEFT JOIN achievements a ON r.target_type='achievement' AND a.public_id=r.target_public_id"),
        };
        format!("SELECT jsonb_build_object('id',r.public_id,'submitter_id',u.public_id,'submitter_username',u.username,'submitter_display_name',u.display_name,'status',r.status,'version',r.version,
            'reason',r.review_comment,'created_at',r.created_at,'updated_at',r.updated_at,{fields}) AS record,
            r.submitter_account_id,r.status,r.id,r.public_id FROM {}s r JOIN accounts u ON u.id=r.submitter_account_id {joins}",self.name())
    }
}

fn decode<T: DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone()).map_err(|_| invalid("单据字段无效"))
}

fn target(record: &Value) -> Result<(Target, Uuid)> {
    if let Some(id) = record.get("scholar_id") {
        return Ok((Target::Scholar, decode(id)?));
    }
    Ok((
        decode(&record["target_type"])?,
        decode(&record["target_id"])?,
    ))
}

async fn read(tx: &mut PgTx<'_>, kind: RecordType, id: Uuid, lock: bool) -> Result<(Value, i64)> {
    let suffix = if lock { "FOR UPDATE OF r" } else { "" };
    sqlx::query_as(&format!("{} WHERE r.public_id=$1 {suffix}", kind.select()))
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)
}

async fn view(tx: &mut PgTx<'_>, kind: RecordType, id: Uuid) -> Result<Value> {
    Ok(read(tx, kind, id, false).await?.0)
}

pub async fn get_submission_or_correction(
    State(state): State<AppState>,
    Auth(context): Auth,
    path: std::result::Result<Path<(RecordType, Uuid)>, PathRejection>,
) -> Result<Json<Value>> {
    let session = context.require_session()?;
    let Path((kind, id)) = path.map_err(|_| invalid("单据类型或标识无效"))?;
    let mut tx = state.pool.begin().await.map_err(db)?;
    let (record, owner) = read(&mut tx, kind, id, false).await?;
    if owner != session.account_db_id {
        context.require_admin()?;
        recuse(&mut tx, session.account_db_id, target(&record)?.1).await?;
    }
    tx.commit().await.map_err(db)?;
    Ok(Json(json!({"record_type":kind.name(),"record":record})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    scope: Option<String>,
    record_type: RecordType,
    status: Option<String>,
    cursor: Option<String>,
    page_size: Option<i64>,
}

pub async fn list_submissions_and_corrections(
    State(state): State<AppState>,
    Auth(context): Auth,
    Filters(query): Filters<ListQuery>,
) -> Result<Json<Value>> {
    let session = context.require_session()?;
    check(matches!(
        query.status.as_deref(),
        None | Some(
            "draft" | "submitted" | "needs_changes" | "approved" | "rejected" | "withdrawn"
        )
    ))?;
    check(matches!(
        query.scope.as_deref(),
        None | Some("mine" | "admin")
    ))?;
    if query.scope.as_deref() == Some("admin") {
        context.require_admin()?;
    }
    check(query.page_size.is_none_or(|size| (1..=50).contains(&size)))?;
    let page = Page::new(query.page_size, query.cursor)?;
    let sql=format!("SELECT record,count(*) OVER () FROM ({}) requests WHERE ($1::text IS NULL OR status=$1) AND
        (CASE WHEN $2 THEN submitter_account_id<>$3 AND NOT EXISTS(
            SELECT FROM ownership_bindings b JOIN scholars s ON s.id=b.scholar_id WHERE b.account_id=$3 AND b.status='active'
            AND (s.public_id=coalesce(record->>'scholar_id',record->>'target_id')::uuid OR EXISTS(
                SELECT FROM contributions c JOIN achievements a ON a.id=c.achievement_id WHERE c.scholar_id=s.id AND c.status='confirmed'
                AND a.public_id=(record->>'target_id')::uuid))) ELSE submitter_account_id=$3 END)
        ORDER BY id DESC LIMIT $4 OFFSET $5",query.record_type.select());
    let rows = sqlx::query_as(&sql)
        .bind(query.status)
        .bind(session.is_admin && query.scope.as_deref() != Some("mine"))
        .bind(session.account_db_id)
        .bind(page.size)
        .bind(page.offset)
        .fetch_all(&state.pool)
        .await
        .map_err(db)?;
    Ok(page.response(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Material {
    kind: String,
    url: String,
    explanation: String,
}

pub(crate) fn materials(items: &[Material]) -> Result<()> {
    check((1..=5).contains(&items.len()))?;
    for item in items {
        check(matches!(
            item.kind.as_str(),
            "institution_page" | "achievement" | "other_public"
        ))?;
        https(&item.url)?;
        text(&item.explanation, 1000)?;
    }
    Ok(())
}

async fn has_permission(tx: &mut PgTx<'_>, actor: i64, kind: Target, id: Uuid) -> Result<bool> {
    let sql=match kind {
        Target::Scholar=>"SELECT b.id FROM ownership_bindings b JOIN accounts u ON u.id=b.account_id JOIN scholars s ON s.id=b.scholar_id
            WHERE u.id=$1 AND u.status='active' AND b.status='active' AND s.public_id=$2 FOR SHARE OF b,u",
        Target::Achievement=>"SELECT b.id FROM ownership_bindings b JOIN accounts u ON u.id=b.account_id JOIN contributions c ON c.scholar_id=b.scholar_id
            JOIN achievements a ON a.id=c.achievement_id WHERE u.id=$1 AND u.status='active' AND b.status='active' AND c.status='confirmed' AND a.public_id=$2
            FOR SHARE OF b,u,c",
    };
    Ok(sqlx::query_scalar::<_, i64>(sql)
        .bind(actor)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?
        .is_some())
}

pub(crate) async fn require_owner(
    tx: &mut PgTx<'_>,
    actor: i64,
    kind: Target,
    id: Uuid,
) -> Result<()> {
    if !has_permission(tx, actor, kind, id).await? {
        return Err(AppError::Forbidden("需要有效的门户绑定".into()));
    }
    Ok(())
}

fn editable(status: &str, withdraw: bool) -> Result<()> {
    if matches!(status, "draft" | "needs_changes") || (withdraw && status == "submitted") {
        Ok(())
    } else {
        Err(conflict())
    }
}

async fn lock_owned(
    tx: &mut PgTx<'_>,
    actor: i64,
    kind: RecordType,
    id: Uuid,
    version: i64,
    withdraw: bool,
) -> Result<Value> {
    check_version(Some(id), version)?;
    let (record, owner) = read(tx, kind, id, true).await?;
    if actor != owner {
        return Err(AppError::Forbidden("只能修改本人单据".into()));
    }
    if record["version"] != version {
        return Err(conflict());
    }
    editable(record["status"].as_str().unwrap_or_default(), withdraw)?;
    Ok(record)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveSubmission {
    submission_id: Option<Uuid>,
    expected_version: i64,
    scholar_id: Uuid,
    achievement_spec: AchievementSpec,
    materials: Vec<Material>,
}

pub async fn save_submission(
    owner: Owner,
    StrictJson(input, body): StrictJson<SaveSubmission>,
) -> Reply {
    check_version(input.submission_id, input.expected_version)?;
    check(body.get("submission_id") != Some(&Value::Null))?;
    let kind = RecordType::Submission;
    owner.run("save_submission",input.submission_id,&body,async |tx| {
        if let Some(id)=input.submission_id {lock_owned(tx,owner.actor,kind,id,input.expected_version,false).await?;}
        require_owner(tx,owner.actor,Target::Scholar,input.scholar_id).await?;
        materials(&input.materials)?;
        specifications::validate_achievement(tx,&input.achievement_spec,None,false).await?;
        let payload=json!({"achievement_spec":body["achievement_spec"],"materials":body["materials"]});
        let id=if let Some(id)=input.submission_id {
            sqlx::query("UPDATE submissions SET scholar_id=(SELECT id FROM scholars WHERE public_id=$2),achievement_payload=$3,version=version+1,updated_at=now() WHERE public_id=$1")
                .bind(id).bind(input.scholar_id).bind(payload).execute(&mut **tx).await.map_err(db)?;
            id
        } else {
            sqlx::query_scalar("INSERT INTO submissions(submitter_account_id,scholar_id,achievement_payload) SELECT $1,id,$3 FROM scholars WHERE public_id=$2 RETURNING public_id")
                .bind(owner.actor).bind(input.scholar_id).bind(payload).fetch_one(&mut **tx).await.map_err(db)?
        };
        owner.audit(tx,"save_submission",(kind.name(),id),input.expected_version,"保存补录草稿",json!({"scholar_id":input.scholar_id})).await?;
        view(tx,kind,id).await
    }).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveCorrection {
    correction_id: Option<Uuid>,
    expected_version: i64,
    target_type: Target,
    target_id: Uuid,
    target_version: i64,
    patch: Vec<FieldPatch>,
    materials: Vec<Material>,
}

async fn check_correction(
    tx: &mut PgTx<'_>,
    kind: Target,
    id: Uuid,
    version: i64,
    patch: &[FieldPatch],
) -> Result<()> {
    let mut row = read_target(tx, kind, id, version).await?;
    validate_patch(tx, kind, &mut row, patch).await
}

pub(crate) async fn read_target(
    tx: &mut PgTx<'_>,
    kind: Target,
    id: Uuid,
    version: i64,
) -> Result<Value> {
    let sql = match kind {
        Target::Achievement => {
            "SELECT to_jsonb(a) FROM achievements a WHERE public_id=$1 FOR SHARE"
        }
        Target::Scholar => "SELECT to_jsonb(s) FROM scholars s WHERE public_id=$1 FOR SHARE",
    };
    let row: Value = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
    if row["version"] != version
        || matches!(
            row["publication_status"].as_str(),
            Some("merged" | "split" | "rejected")
        )
    {
        return Err(conflict());
    }
    Ok(row)
}

pub async fn save_correction(
    owner: Owner,
    StrictJson(input, body): StrictJson<SaveCorrection>,
) -> Reply {
    check_version(input.correction_id, input.expected_version)?;
    check(body.get("correction_id") != Some(&Value::Null) && input.target_version >= 1)?;
    let kind = RecordType::Correction;
    owner.run("save_correction",input.correction_id,&body,async |tx| {
        if let Some(id)=input.correction_id {lock_owned(tx,owner.actor,kind,id,input.expected_version,false).await?;}
        require_owner(tx,owner.actor,input.target_type,input.target_id).await?;
        materials(&input.materials)?;
        check_correction(tx,input.target_type,input.target_id,input.target_version,&input.patch).await?;
        let sql=if input.correction_id.is_some() {
            "UPDATE corrections SET target_type=$1,target_public_id=$2,target_version=$3,patch=$4,evidence=$5,version=version+1,updated_at=now() WHERE public_id=$6 RETURNING public_id"
        } else {
            "INSERT INTO corrections(target_type,target_public_id,target_version,patch,evidence,submitter_account_id) VALUES($1,$2,$3,$4,$5,$6) RETURNING public_id"
        };
        let query=sqlx::query_scalar(sql).bind(input.target_type.kind()).bind(input.target_id).bind(input.target_version).bind(&body["patch"]).bind(&body["materials"]);
        let id=match input.correction_id {Some(id)=>query.bind(id),None=>query.bind(owner.actor)}.fetch_one(&mut **tx).await.map_err(db)?;
        owner.audit(tx,"save_correction",(kind.name(),id),input.expected_version,"保存更正草稿",json!({"target_id":input.target_id,"target_version":input.target_version})).await?;
        view(tx,kind,id).await
    }).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    expected_version: i64,
}

pub async fn submit_submission(owner: Owner, Id(id): Id, input: StrictJson<Version>) -> Reply {
    transition(owner, RecordType::Submission, id, input, false).await
}
pub async fn withdraw_submission(owner: Owner, Id(id): Id, input: StrictJson<Version>) -> Reply {
    transition(owner, RecordType::Submission, id, input, true).await
}
pub async fn submit_correction(owner: Owner, Id(id): Id, input: StrictJson<Version>) -> Reply {
    transition(owner, RecordType::Correction, id, input, false).await
}
pub async fn withdraw_correction(owner: Owner, Id(id): Id, input: StrictJson<Version>) -> Reply {
    transition(owner, RecordType::Correction, id, input, true).await
}

async fn transition(
    owner: Owner,
    kind: RecordType,
    id: Uuid,
    StrictJson(input, body): StrictJson<Version>,
    withdraw: bool,
) -> Reply {
    let (action, status) = if withdraw {
        ("withdraw", "withdrawn")
    } else {
        ("submit", "submitted")
    };
    let operation = format!("{action}_{}", kind.name());
    owner.run(&operation,Some(id),&body,async |tx| {
        let record=lock_owned(tx,owner.actor,kind,id,input.expected_version,withdraw).await?;
        if !withdraw {
            let (target_type,target_id)=target(&record)?;
            require_owner(tx,owner.actor,target_type,target_id).await?;
            materials(&decode::<Vec<Material>>(&record["materials"])?)?;
            match kind {
                RecordType::Submission => {
                    let spec = decode(&record["achievement_spec"])?;
                    specifications::validate_achievement(tx, &spec, None, true).await?;
                }
                RecordType::Correction=>check_correction(tx,target_type,target_id,decode(&record["target_version"])?,&decode::<Vec<FieldPatch>>(&record["patch"])?).await?,
            }
        }
        let reset=if !withdraw && kind==RecordType::Submission {",permission_changed=false"} else {""};
        sqlx::query(&format!("UPDATE {}s SET status=$2,version=version+1,updated_at=now(){reset} WHERE public_id=$1",kind.name()))
            .bind(id).bind(status).execute(&mut **tx).await.map_err(db)?;
        owner.audit(tx,&operation,(kind.name(),id),input.expected_version,if withdraw {"撤回单据"} else {"提交审核"},json!({"status":status})).await?;
        view(tx,kind,id).await
    }).await
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Approve,
    Reject,
    RequestChanges,
}

impl Decision {
    fn status(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Reject => "rejected",
            Self::RequestChanges => "needs_changes",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmissionDecision {
    expected_version: i64,
    decision: Decision,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionDecision {
    expected_version: i64,
    target_version: i64,
    decision: Decision,
    reason: String,
}

pub async fn decide_submission(
    admin: AdminWrite,
    Id(id): Id,
    StrictJson(input, body): StrictJson<SubmissionDecision>,
) -> Reply {
    let version = input.expected_version;
    let result = decide(&admin, id, input, None, body).await;
    if matches!(
        result,
        Err(AppError::Conflict {
            code: "PERMISSION_CHANGED",
            ..
        })
    ) {
        sqlx::query("UPDATE submissions SET permission_changed=true,updated_at=now() WHERE public_id=$1 AND status='submitted' AND version=$2 AND NOT permission_changed")
            .bind(id).bind(version).execute(&admin.state.pool).await.map_err(db)?;
    }
    result
}

pub async fn decide_correction(
    admin: AdminWrite,
    Id(id): Id,
    StrictJson(input, body): StrictJson<CorrectionDecision>,
) -> Reply {
    check(input.target_version >= 1)?;
    let decision = SubmissionDecision {
        expected_version: input.expected_version,
        decision: input.decision,
        reason: input.reason,
    };
    decide(&admin, id, decision, Some(input.target_version), body).await
}

async fn publish(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    id: Uuid,
    scholar: Uuid,
    record: &Value,
) -> Result<Uuid> {
    let payload = &record["achievement_spec"];
    let mut spec: AchievementSpec = decode(payload)?;
    let name: String = sqlx::query_scalar(
        "UPDATE scholars SET version=version+1, updated_at=now()
         WHERE public_id=$1 AND data_scope=$2 AND publication_status NOT IN ('merged','rejected')
         RETURNING name",
    )
    .bind(scholar)
    .bind(payload["data_scope"].as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)?
    .ok_or_else(conflict)?;
    spec.bind_applicant(scholar, name)?;
    materials(&decode::<Vec<Material>>(&record["materials"])?)?;
    let validated = specifications::validate_achievement(tx, &spec, None, true).await?;
    let basis = payload["source_explanation"]
        .as_str()
        .ok_or_else(|| invalid("缺少来源说明"))?;
    let source = admin
        .state
        .tx_services
        .manual_source
        .ensure_manual_public_source(tx, basis)
        .await?;
    let achievement = specifications::create_achievement(tx, validated, &[], Some(scholar)).await?;
    let inserted=sqlx::query("INSERT INTO source_records(source_id,source_record_key,payload_hash,raw_object_key,source_url,use_basis,data_scope,rule_version,quality_status,achievement_id,fetched_at)
        SELECT d.id,$2,$3,$4,$5,$6,a.data_scope,'manual_public','normalized',a.id,now() FROM data_sources d CROSS JOIN achievements a
        WHERE d.public_id=$1 AND d.acquisition_method='manual_public' AND a.public_id=$7")
        .bind(source.0).bind(id.to_string()).bind(sha256_hex(payload.to_string().as_bytes())).bind(format!("submissions/{id}/achievement_spec"))
        .bind(payload["source_url"].as_str()).bind(basis).bind(achievement).execute(&mut **tx).await.map_err(db)?;
    if inserted.rows_affected() != 1 {
        return Err(conflict());
    }
    emit(
        tx,
        Target::Scholar,
        scholar,
        share_domain::outbox_events::PRIORITY_NORMAL,
        false,
    )
    .await?;
    Ok(achievement)
}

async fn decide(
    admin: &AdminWrite,
    id: Uuid,
    input: SubmissionDecision,
    target_version: Option<i64>,
    body: Value,
) -> Reply {
    let kind = if target_version.is_some() {
        RecordType::Correction
    } else {
        RecordType::Submission
    };
    let operation = format!("decide_{}", kind.name());
    check_version(Some(id), input.expected_version)?;
    text(&input.reason, 1000)?;
    admin.run(&operation,Some(id),&body,async |tx| {
        let (record,owner)=read(tx,kind,id,true).await?;
        ensure_not_same_account(admin.actor,Some(owner))?;
        let (target_type,target_id)=target(&record)?;
        recuse(tx,admin.actor,target_id).await?;
        if record["status"]!="submitted" || record["version"]!=input.expected_version {return Err(conflict());}
        let mut created=None;
        if input.decision==Decision::Approve {
            let authorized=has_permission(tx,owner,target_type,target_id).await?;
            if let Some(version)=target_version {
                if !authorized || record["target_version"]!=version {return Err(conflict());}
                let row=lock_target(tx,admin.actor,target_type,target_id,version).await?;
                let mut change=Correction{kind:target_type,id:target_id,row,admin,reason:&input.reason};
                change.patch(tx,&decode::<Vec<FieldPatch>>(&record["patch"])?).await?;
            } else {
                if !authorized || sqlx::query_scalar::<_,bool>("SELECT permission_changed FROM submissions WHERE public_id=$1").bind(id).fetch_one(&mut **tx).await.map_err(db)? {
                    return Err(AppError::Conflict{code:"PERMISSION_CHANGED",message:"提交者权限已变化，请要求补充或驳回".into()});
                }
                created=Some(publish(tx,admin,id,target_id,&record).await?);
            }
        }
        let status=input.decision.status();
        let sql=match kind {
            RecordType::Submission=>"UPDATE submissions SET status=$2,reviewer_account_id=$3,review_comment=$4,version=version+1,updated_at=now(),created_achievement_id=(SELECT id FROM achievements WHERE public_id=$5) WHERE public_id=$1",
            RecordType::Correction=>"UPDATE corrections SET status=$2,reviewer_account_id=$3,review_comment=$4,version=version+1,updated_at=now() WHERE public_id=$1",
        };
        let mut query=sqlx::query(sql).bind(id).bind(status).bind(admin.actor).bind(&input.reason);
        if kind==RecordType::Submission {query=query.bind(created);}
        query.execute(&mut **tx).await.map_err(db)?;
        let event_id=admin.audit(tx,&operation,(kind.name(),id),input.expected_version,&input.reason,json!({"status":status,"target_id":target_id,"target_version":target_version,"created_achievement_id":created})).await?;
        admin.state.tx_services.notification.enqueue_in_app_and_email(tx,NotificationEnqueueInput{
            recipient_account_id:AccountId(decode(&record["submitter_id"])?),event_id,template_code:format!("{}_{}",kind.name(),status),
            target_kind:Some(kind.name().into()),target_public_id:Some(id),summary:format!("单据审核结果：{status}"),enqueue_email:true,
        }).await?;
        view(tx,kind,id).await
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_and_terminal_states() {
        for status in ["draft", "needs_changes"] {
            editable(status, false).unwrap();
            editable(status, true).unwrap();
        }
        assert!(editable("submitted", false).is_err());
        editable("submitted", true).unwrap();
        for status in ["approved", "rejected", "withdrawn"] {
            assert!(editable(status, true).is_err());
            assert!(editable(status, false).is_err());
        }
        assert_eq!(Decision::RequestChanges.status(), "needs_changes");
    }

    #[test]
    fn strict_materials_and_decision_versions() {
        assert!(materials(&[]).is_err());
        let mut material = Material {
            kind: "institution_page".into(),
            url: "http://example.org".into(),
            explanation: "公开页面".into(),
        };
        assert!(materials(std::slice::from_ref(&material)).is_err());
        material.url = "https://example.org".into();
        materials(&[material]).unwrap();
        let mut decision = json!({"expected_version":2,"decision":"approve","reason":"已核对"});
        assert!(decode::<CorrectionDecision>(&decision).is_err());
        decision["target_version"] = json!(1);
        assert!(decode::<SubmissionDecision>(&decision).is_err());
        assert!(decode::<CorrectionDecision>(&decision).is_ok());
    }
}
