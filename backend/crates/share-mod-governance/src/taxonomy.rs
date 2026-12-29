use crate::common::*;
use axum::{Json, extract::State, http::header, response::IntoResponse};
use serde::Deserialize;
use serde_json::{Value, json};
use share_core::AppState;
use share_domain::outbox_events::PRIORITY_NORMAL;
use share_storage::PgTx;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopicQuery {
    system: String,
    system_version: String,
    parent_id: Option<Uuid>,
    active: Option<bool>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

pub async fn list_topics(
    State(state): State<AppState>,
    Filters(query): Filters<TopicQuery>,
) -> Result<impl IntoResponse> {
    check(matches!(query.system.as_str(), "topic" | "moe-2022"))?;
    text(&query.system_version, 32)?;
    let page = Page::new(query.page_size, query.cursor)?;
    let rows=sqlx::query_as("SELECT jsonb_build_object('id',t.public_id,'system',t.system,'system_version',t.system_version,
        'code',t.code,'name',t.name,'parent_id',parent.public_id,'active',t.active,'version',t.version),count(*) OVER ()
        FROM topics t LEFT JOIN topics parent ON parent.id=t.parent_id
        WHERE t.system=$1 AND t.system_version=$2 AND ($3::uuid IS NULL OR parent.public_id=$3) AND t.active=$4
        ORDER BY t.code,t.id LIMIT $5 OFFSET $6")
        .bind(query.system).bind(query.system_version).bind(query.parent_id).bind(query.active.unwrap_or(true))
        .bind(page.size).bind(page.offset).fetch_all(&state.pool).await.map_err(db)?;
    Ok((
        [(
            header::CACHE_CONTROL,
            "public, max-age=300, stale-while-revalidate=60",
        )],
        page.response(rows),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveTopic {
    topic_id: Option<Uuid>,
    topic_spec: TopicSpec,
    expected_version: i64,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TopicSpec {
    system: String,
    system_version: String,
    code: String,
    name: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    parent_id: Option<Uuid>,
    active: bool,
}

impl TopicSpec {
    fn validate(&self, id: Option<Uuid>) -> Result<()> {
        check(matches!(self.system.as_str(), "topic" | "moe-2022"))?;
        check(self.parent_id.is_none() || self.parent_id != id)?;
        text(&self.system_version, 32)?;
        text(&self.code, 64)?;
        text(&self.name, 160)
    }
}

pub async fn save_topic(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<SaveTopic>,
) -> Reply {
    let spec = &input.topic_spec;
    check_version(input.topic_id, input.expected_version)?;
    check(body.get("topic_id") != Some(&Value::Null))?;
    text(&input.reason, 1000)?;
    spec.validate(input.topic_id)?;
    admin.run("save_topic", input.topic_id, &body, async |tx| {
        if let Some(id) = input.topic_id {
            let old: (i64, String, String) = sqlx::query_as("SELECT id,system,system_version FROM topics WHERE public_id=$1 AND version=$2 FOR UPDATE")
                .bind(id).bind(input.expected_version).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(conflict)?;
            if (old.1 != spec.system || old.2 != spec.system_version) && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM topics WHERE parent_id=$1 UNION ALL SELECT FROM classification_mappings WHERE target_topic_id=$1)")
                .bind(old.0).fetch_one(&mut **tx).await.map_err(db)? { return Err(conflict()); }
        }
        let parent: Option<i64> = if let Some(parent) = spec.parent_id {
            let key: i64 = sqlx::query_scalar("SELECT id FROM topics WHERE public_id=$1 AND system=$2 AND system_version=$3 FOR SHARE")
                .bind(parent).bind(&spec.system).bind(&spec.system_version).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||invalid("父分类与体系版本不匹配"))?;
            check(!sqlx::query_scalar::<_,bool>("WITH RECURSIVE ancestors AS (
                SELECT id,parent_id,public_id FROM topics WHERE id=$1 UNION SELECT t.id,t.parent_id,t.public_id FROM topics t JOIN ancestors a ON a.parent_id=t.id)
                SELECT EXISTS(SELECT FROM ancestors WHERE public_id=$2)").bind(key).bind(input.topic_id).fetch_one(&mut **tx).await.map_err(db)?)?;
            Some(key)
        } else { None };
        let id = input.topic_id.unwrap_or_else(Uuid::new_v4);
        let sql = if input.topic_id.is_some() {
            "UPDATE topics SET system=$2,system_version=$3,code=$4,name=$5,parent_id=$6,active=$7,version=version+1,updated_at=now() WHERE public_id=$1 RETURNING version"
        } else {
            "INSERT INTO topics(public_id,system,system_version,code,name,parent_id,active) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING version"
        };
        let version:i64=sqlx::query_scalar(sql).bind(id).bind(&spec.system).bind(&spec.system_version).bind(&spec.code).bind(&spec.name).bind(parent).bind(spec.active).fetch_one(&mut **tx).await.map_err(db)?;
        admin.audit(tx,"save_topic",("topic",id),input.expected_version,&input.reason,json!({})).await?;
        let mut result=body["topic_spec"].clone();
        result["id"]=json!(id);
        result["version"]=json!(version);
        Ok(result)
    }).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappingQuery {
    system: Option<String>,
    mapping_status: Option<String>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

const MAPPING: &str = "SELECT jsonb_build_object('id',m.public_id,'source_system',m.source_system,'source_version',m.source_version,
    'source_code',m.source_code,'target_topic_id',t.public_id,'mapping_version',m.evidence->0->>'mapping_version',
    'evidence_url',m.evidence->0->>'url','status',m.status,'version',m.version) AS item,count(*) OVER ()
    FROM classification_mappings m JOIN topics t ON t.id=m.target_topic_id";

async fn mapping(tx: &mut PgTx<'_>, id: Uuid) -> Result<Value> {
    sqlx::query_scalar(&format!("{MAPPING} WHERE m.public_id=$1"))
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)
}

pub async fn list_mappings(
    State(state): State<AppState>,
    Auth(context): Auth,
    Filters(query): Filters<MappingQuery>,
) -> Result<Json<Value>> {
    context.require_admin()?;
    check(matches!(
        query.system.as_deref(),
        None | Some("topic" | "moe-2022")
    ))?;
    check(matches!(
        query.mapping_status.as_deref(),
        None | Some("draft" | "approved" | "retired")
    ))?;
    check(query.page_size.is_none_or(|size| (1..=50).contains(&size)))?;
    let page = Page::new(query.page_size, query.cursor)?;
    let rows=sqlx::query_as(&format!("{MAPPING} WHERE ($1::text IS NULL OR t.system=$1) AND ($2::text IS NULL OR m.status=$2) ORDER BY m.id DESC LIMIT $3 OFFSET $4"))
        .bind(query.system).bind(query.mapping_status).bind(page.size).bind(page.offset).fetch_all(&state.pool).await.map_err(db)?;
    Ok(page.response(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveMapping {
    mapping_id: Option<Uuid>,
    mapping_spec: MappingSpec,
    expected_version: i64,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MappingSpec {
    source_system: String,
    source_version: String,
    source_code: String,
    target_topic_id: Uuid,
    mapping_version: String,
    evidence_url: String,
}

pub async fn save_classification_mapping(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<SaveMapping>,
) -> Reply {
    check_version(input.mapping_id, input.expected_version)?;
    check(body.get("mapping_id") != Some(&Value::Null))?;
    let spec = &input.mapping_spec;
    text(&input.reason, 1000)?;
    text(&spec.source_system, 64)?;
    text(&spec.source_version, 32)?;
    text(&spec.source_code, 100)?;
    text(&spec.mapping_version, 64)?;
    https(&spec.evidence_url)?;
    let operation = "save_classification_mapping";
    admin.run(operation,input.mapping_id,&body,async |tx| {
        let (topic,system_version):(i64,String)=sqlx::query_as("SELECT id,system_version FROM topics WHERE public_id=$1 AND active FOR SHARE")
            .bind(spec.target_topic_id).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||invalid("目标分类无效"))?;
        let id=input.mapping_id.unwrap_or_else(Uuid::new_v4);
        let sql=if input.mapping_id.is_some() {
            "UPDATE classification_mappings SET source_system=$2,source_version=$3,source_code=$4,target_topic_id=$5,target_system_version=$6,evidence=$7,version=version+1,updated_at=now() WHERE public_id=$1 AND status='draft' AND version=$8"
        } else {
            "INSERT INTO classification_mappings(public_id,source_system,source_version,source_code,target_topic_id,target_system_version,evidence) VALUES($1,$2,$3,$4,$5,$6,$7)"
        };
        let mut query=sqlx::query(sql).bind(id).bind(&spec.source_system).bind(&spec.source_version).bind(&spec.source_code).bind(topic).bind(system_version)
            .bind(json!([{"url":spec.evidence_url,"mapping_version":spec.mapping_version}]));
        if input.mapping_id.is_some() { query=query.bind(input.expected_version); }
        if query.execute(&mut **tx).await.map_err(db)?.rows_affected()!=1 {return Err(conflict());}
        admin.audit(tx,operation,("classification_mapping",id),input.expected_version,&input.reason,json!({})).await?;
        mapping(tx,id).await
    }).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    expected_version: i64,
    reason: String,
}

pub async fn approve_classification_mapping(
    admin: AdminWrite,
    Id(id): Id,
    input: StrictJson<Transition>,
) -> Reply {
    transition(admin, id, input, true).await
}

pub async fn retire_classification_mapping(
    admin: AdminWrite,
    Id(id): Id,
    input: StrictJson<Transition>,
) -> Reply {
    transition(admin, id, input, false).await
}

async fn transition(
    admin: AdminWrite,
    id: Uuid,
    StrictJson(input, body): StrictJson<Transition>,
    approve: bool,
) -> Reply {
    check_version(Some(id), input.expected_version)?;
    text(&input.reason, 1000)?;
    let (operation, required) = if approve {
        ("approve_classification_mapping", "draft")
    } else {
        ("retire_classification_mapping", "approved")
    };
    admin.run(operation,Some(id),&body,async |tx| {
        let topic:Uuid=sqlx::query_scalar("SELECT t.public_id FROM classification_mappings m JOIN topics t ON t.id=m.target_topic_id
            WHERE m.public_id=$1 AND m.status=$2 AND m.version=$3 FOR UPDATE OF m")
            .bind(id).bind(required).bind(input.expected_version).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(conflict)?;
        let mut retired=None;
        if approve {
            crate::specifications::topics(tx,&[topic]).await?;
            retired=sqlx::query_scalar::<_,Uuid>("UPDATE classification_mappings old SET status='retired',retired_at=now(),updated_at=now(),version=old.version+1
                FROM classification_mappings draft WHERE draft.public_id=$1 AND old.status='approved' AND
                (old.source_system,old.source_version,old.source_code,old.target_system_version)=(draft.source_system,draft.source_version,draft.source_code,draft.target_system_version) RETURNING old.public_id")
                .bind(id).fetch_optional(&mut **tx).await.map_err(db)?;
        }
        let sql=if approve {"UPDATE classification_mappings SET status='approved',approved_at=now(),version=version+1,updated_at=now() WHERE public_id=$1"}
            else {"UPDATE classification_mappings SET status='retired',retired_at=now(),version=version+1,updated_at=now() WHERE public_id=$1"};
        sqlx::query(sql).bind(id).execute(&mut **tx).await.map_err(db)?;
        admin.audit(tx,operation,("classification_mapping",id),input.expected_version,&input.reason,json!({"retired_mapping_id":retired})).await?;
        mapping(tx,id).await
    }).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reclassify {
    mapping_id: Uuid,
    achievement_ids: Vec<Uuid>,
    reason: String,
}

const TASK:&str="SELECT jsonb_build_object('id',t.public_id,'mapping_id',log.details->'mapping_id','status',t.status,
    'total',t.processed_count,'processed',t.processed_count,'skipped_manual',t.conflict_count,'failed',0,'created_at',t.created_at,'ended_at',t.finished_at)
    FROM reclassification_tasks t JOIN audit_logs log ON log.target_public_id=t.public_id AND log.target_kind='reclassification_task'
    AND log.operation_id='reclassify_records' AND log.result='succeeded' WHERE t.public_id=$1";

pub async fn reclassify_records(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<Reclassify>,
) -> Reply {
    text(&input.reason, 1000)?;
    check(input.achievement_ids.len() <= 100)?;
    admin.run("reclassify_records",Some(input.mapping_id),&body,async |tx| {
        let (topic,version,system_version):(Uuid,String,String)=sqlx::query_as("SELECT t.public_id,m.evidence->0->>'mapping_version',m.target_system_version
            FROM classification_mappings m JOIN topics t ON m.target_topic_id=t.id WHERE m.public_id=$1 AND m.status='approved' AND t.active FOR SHARE OF m,t")
            .bind(input.mapping_id).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(conflict)?;
        let task:Uuid=sqlx::query_scalar("INSERT INTO reclassification_tasks(target_system_version,status,created_by) VALUES($1,'running',$2) RETURNING public_id")
            .bind(system_version).bind(admin.actor).fetch_one(&mut **tx).await.map_err(db)?;
        let candidates: Vec<(Uuid,bool,i64)>=sqlx::query_as("SELECT public_id,publication_status='published',version FROM achievements WHERE public_id=ANY($1)
            AND publication_status IN ('pending_review','published','hidden') ORDER BY id FOR UPDATE")
            .bind(&input.achievement_ids).fetch_all(&mut **tx).await.map_err(db)?;
        let total = candidates.len() as i64;
        let mut skipped = Vec::new();
        for (id, published, before) in candidates {
            let changed = admin.state.tx_services.classification
                .apply_reclassification_for_mapping(tx, id, input.mapping_id, topic, &version).await?;
            if !changed {
                skipped.push(id);
                continue;
            }
            sqlx::query("UPDATE achievements SET version=version+1,updated_at=now() WHERE public_id=$1 AND version=$2")
                .bind(id).bind(before).execute(&mut **tx).await.map_err(db)?;
            if published {
                emit(tx, Target::Achievement, id, PRIORITY_NORMAL, false).await?;
            }
        }
        sqlx::query("UPDATE reclassification_tasks SET status='succeeded',processed_count=$2,updated_count=$2-$3,conflict_count=$3,finished_at=now() WHERE public_id=$1")
            .bind(task).bind(total).bind(skipped.len() as i64).execute(&mut **tx).await.map_err(db)?;
        admin.audit(tx,"reclassify_records",("reclassification_task",task),0,&input.reason,json!({"mapping_id":input.mapping_id,"mapping_version":version,"skipped_manual":skipped})).await?;
        sqlx::query_scalar(TASK).bind(task).fetch_one(&mut **tx).await.map_err(db)
    }).await
}

pub async fn get_reclassification_task(
    State(state): State<AppState>,
    Auth(context): Auth,
    Id(id): Id,
) -> Result<Json<Value>> {
    context.require_admin()?;
    sqlx::query_scalar(TASK)
        .bind(id)
        .fetch_one(&state.pool)
        .await
        .map(Json)
        .map_err(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_requires_nullable_parent_and_forbids_cycles() {
        let id = Uuid::new_v4();
        let mut spec =
            json!({"system":"topic","system_version":"v1","code":"a","name":"数学","active":true});
        assert!(serde_json::from_value::<TopicSpec>(spec.clone()).is_err());
        spec["parent_id"] = json!(id);
        assert!(
            serde_json::from_value::<TopicSpec>(spec.clone())
                .unwrap()
                .validate(Some(id))
                .is_err()
        );
        spec["level"] = json!(1);
        assert!(serde_json::from_value::<TopicSpec>(spec).is_err());
    }

    #[test]
    fn reclassification_requires_explicit_scope() {
        let mut input = json!({"mapping_id":Uuid::new_v4(),"reason":"重新分类"});
        assert!(serde_json::from_value::<Reclassify>(input.clone()).is_err());
        input["achievement_ids"] = json!([]);
        assert!(serde_json::from_value::<Reclassify>(input).is_ok());
    }
}
