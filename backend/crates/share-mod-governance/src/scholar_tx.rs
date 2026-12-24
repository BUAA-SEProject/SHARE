//! 复核、人工治理和离线消歧共用的事务操作。
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::{
    OutboxConsumer,
    outbox_events::{PRIORITY_VISIBILITY_TIGHTEN, event_type, object_kind},
};
use share_storage::{OutboxEventInput, PgTx, publish_outbox_in_tx};
use std::collections::HashSet;
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, AppError>;
pub fn invalid(message: &str) -> AppError {
    AppError::Unprocessable {
        code: "INVALID_INPUT",
        message: message.into(),
    }
}

pub fn conflict() -> AppError {
    AppError::Conflict {
        code: "VERSION_OR_STATE_CONFLICT",
        message: "版本、状态或唯一标识冲突".into(),
    }
}

pub fn db(error: sqlx::Error) -> AppError {
    match error {
        sqlx::Error::RowNotFound => AppError::NotFound("对象不存在".into()),
        sqlx::Error::Database(ref cause) if cause.is_unique_violation() => conflict(),
        sqlx::Error::Database(ref cause)
            if cause.is_foreign_key_violation()
                || cause.is_check_violation()
                || cause.code().as_deref() == Some("22001") =>
        {
            invalid("字段或引用无效")
        }
        _ => AppError::Internal("数据库操作失败".into()),
    }
}

pub fn normalize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Achievement,
    Scholar,
}
impl Target {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Achievement => object_kind::ACHIEVEMENT,
            Self::Scholar => object_kind::SCHOLAR,
        }
    }
}

pub async fn emit(
    tx: &mut PgTx<'_>,
    kind: Target,
    id: Uuid,
    priority: i16,
    hidden: bool,
) -> Result<()> {
    emit_change(tx, kind, id, priority, hidden, None).await
}

pub(crate) async fn emit_change(
    tx: &mut PgTx<'_>,
    kind: Target,
    id: Uuid,
    priority: i16,
    hidden: bool,
    change_kind: Option<&str>,
) -> Result<()> {
    let (event,sql)=match (kind,hidden){
        (Target::Achievement,false)=>(event_type::ACHIEVEMENT_UPSERTED,"SELECT version,jsonb_build_object('data_scope',data_scope,'achievement_type',type,'statistical_year',statistical_year) FROM achievements WHERE public_id=$1"),
        (Target::Achievement,true)=>(event_type::ACHIEVEMENT_HIDDEN,"SELECT version,jsonb_build_object('data_scope',data_scope,'achievement_type',type,'affected_years',CASE WHEN statistical_year IS NULL THEN '{}'::smallint[] ELSE ARRAY[statistical_year] END,
            'affected_org_ids',ARRAY(SELECT DISTINCT o.public_id FROM organizations o WHERE o.id IN (SELECT organization_id FROM achievement_organizations WHERE achievement_id=a.id UNION SELECT affiliation_org_id FROM contributions WHERE achievement_id=a.id)),
            'affected_topic_ids',ARRAY(SELECT t.public_id FROM achievement_classifications ac JOIN topics t ON t.id=ac.topic_id WHERE ac.achievement_id=a.id)) FROM achievements a WHERE public_id=$1"),
        (Target::Scholar,false)=>(event_type::SCHOLAR_UPSERTED,"SELECT version,jsonb_build_object('data_scope',data_scope,'claim_state',CASE WHEN EXISTS(SELECT 1 FROM ownership_bindings WHERE scholar_id=s.id AND status='active') THEN 'claimed' ELSE 'unclaimed' END) FROM scholars s WHERE public_id=$1"),
        (Target::Scholar,true)=>(event_type::SCHOLAR_HIDDEN,"SELECT version,jsonb_build_object('data_scope',data_scope) FROM scholars WHERE public_id=$1"),
    };
    let (version, mut payload): (i64, Value) = sqlx::query_as(sql)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
    if let Some(change) = change_kind {
        payload["change_kind"] = json!(change);
    }
    let priority = if hidden {
        PRIORITY_VISIBILITY_TIGHTEN
    } else {
        priority
    };
    publish_change(tx, kind, id, version, event, priority, payload).await
}

pub async fn publish_change(
    tx: &mut PgTx<'_>,
    kind: Target,
    id: Uuid,
    version: i64,
    event: &str,
    priority: i16,
    payload: Value,
) -> Result<()> {
    publish_outbox_in_tx(
        tx,
        OutboxEventInput {
            object_kind: kind.kind(),
            object_public_id: id,
            object_version: version,
            event_type: event,
            priority,
            payload,
            consumers: &[
                OutboxConsumer::SearchProjector,
                OutboxConsumer::StatsProjector,
            ],
        },
    )
    .await?;
    Ok(())
}

pub(crate) async fn check_ownership(tx: &mut PgTx<'_>, keys: &[i64], retained: i64) -> Result<()> {
    let blocked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM ownership_bindings WHERE scholar_id=ANY($1) AND scholar_id<>$2 AND status='active')
        OR EXISTS(SELECT FROM claim_applications WHERE scholar_id=ANY($1) AND claim_status IN ('submitted','verifying','needs_supplement','pending_review'))
        OR EXISTS(SELECT FROM ownership_disputes WHERE scholar_id=ANY($1) AND status='open')")
        .bind(keys).bind(retained).fetch_one(&mut **tx).await.map_err(db)?;
    if blocked {
        return Err(conflict());
    }
    Ok(())
}

pub(crate) async fn combine_contributions(
    tx: &mut PgTx<'_>,
    kind: Target,
    kept: i64,
    keys: &[i64],
) -> Result<()> {
    let (column, other) = match kind {
        Target::Achievement => ("achievement_id", "scholar_id"),
        Target::Scholar => ("scholar_id", "achievement_id"),
    };
    let sql=format!("WITH groups AS (SELECT (array_agg(id ORDER BY ({column}=$1) DESC,id))[1] keeper,array_agg(id) members
        FROM contributions WHERE {column}=ANY($2) AND status='confirmed' GROUP BY {other},role_code HAVING count(*)>1),
        combined AS (UPDATE contributions c SET evidence=coalesce((SELECT jsonb_agg(item ORDER BY link.id)
            FROM contributions link CROSS JOIN LATERAL jsonb_array_elements(link.evidence) item WHERE link.id=ANY(g.members)),'[]'),
            version=version+1,updated_at=now() FROM groups g WHERE c.id=g.keeper RETURNING c.id)
        DELETE FROM contributions c USING groups g WHERE c.id=ANY(g.members) AND c.id<>g.keeper");
    sqlx::query(&sql)
        .bind(kept)
        .bind(keys)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    let sql = format!(
        "UPDATE contributions SET {column}=$1,version=version+1,updated_at=now() WHERE {column}=ANY($2) AND {column}<>$1"
    );
    sqlx::query(&sql)
        .bind(kept)
        .bind(keys)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    Ok(())
}

pub(crate) fn aliases(name: &str, rows: &[Value]) -> Vec<String> {
    let mut seen = HashSet::from([normalize_name(name)]);
    let mut result = Vec::new();
    for row in rows {
        for alias in row["aliases"]
            .as_array()
            .into_iter()
            .flatten()
            .chain([&row["name"]])
            .filter_map(Value::as_str)
        {
            if seen.insert(normalize_name(alias)) {
                result.push(alias.to_owned());
            }
        }
    }
    result
}

pub(crate) async fn merge_people(
    tx: &mut PgTx<'_>,
    row: &mut Value,
    kept: i64,
    keys: &[i64],
    rows: &[Value],
) -> Result<()> {
    row["aliases"] = json!(aliases(row["name"].as_str().ok_or_else(conflict)?, rows));
    let topics:Vec<Uuid>=sqlx::query_scalar("SELECT t.public_id FROM scholars s CROSS JOIN LATERAL unnest(s.display_topic_ids) WITH ORDINALITY topic(id,pos)
        JOIN topics t ON t.public_id=topic.id AND t.active WHERE s.id=ANY($1) GROUP BY t.public_id ORDER BY bool_or(s.id=$2) DESC,min(pos),t.public_id LIMIT 20")
        .bind(keys).bind(kept).fetch_all(&mut **tx).await.map_err(db)?;
    row["display_topic_ids"] = json!(topics);
    sqlx::query("UPDATE scholars SET publication_status='merged',merged_into_id=$1,orcid=NULL,version=version+1,updated_at=now() WHERE id=ANY($2) AND id<>$1")
        .bind(kept).bind(keys).execute(&mut **tx).await.map_err(db)?;
    sqlx::query("UPDATE scholar_source_mappings SET scholar_id=$1,updated_at=now() WHERE scholar_id=ANY($2) AND scholar_id<>$1")
        .bind(kept).bind(keys).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

pub(crate) async fn update_linked_scholars(
    tx: &mut PgTx<'_>,
    affected: &[Uuid],
    scholar: Option<Uuid>,
    published: bool,
    raw_name: &str,
) -> Result<()> {
    sqlx::query(
        "UPDATE scholars SET version=version+1,updated_at=now(),
            aliases=CASE WHEN public_id=$2 AND $4::text<>'' AND normalized_name<>$5
                AND cardinality(aliases)<20 AND NOT EXISTS (
                    SELECT FROM unnest(aliases) alias WHERE lower(btrim(alias))=lower($4))
                THEN array_append(aliases,$4) ELSE aliases END,
            publication_status=CASE WHEN public_id=$2 AND $3 AND publication_status='candidate'
                                    THEN 'published' ELSE publication_status END
         WHERE public_id=ANY($1)",
    )
    .bind(affected)
    .bind(scholar)
    .bind(published)
    .bind(raw_name.trim())
    .bind(normalize_name(raw_name))
    .execute(&mut **tx)
    .await
    .map_err(db)?;

    Ok(())
}

pub(crate) async fn close_link_reviews(
    tx: &mut PgTx<'_>,
    ids: &[Uuid],
    actor: i64,
    reason: &str,
) -> Result<()> {
    sqlx::query("UPDATE review_cases SET status='resolved',decision='link',resolved_at=now(),
        reviewer_account_id=$2,reason=$3,version=version+1 WHERE status='open' AND target_type='contribution'
        AND target_public_id=ANY($1) AND submitter_account_id IS DISTINCT FROM $2")
        .bind(ids).bind(actor).bind(reason).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

pub(crate) async fn persist_scholar(tx: &mut PgTx<'_>, id: Uuid, row: &Value) -> Result<()> {
    let name = row["name"].as_str().unwrap_or_default();
    sqlx::query("UPDATE scholars SET name=$2,normalized_name=$3,aliases=ARRAY(SELECT jsonb_array_elements_text($4)),biography=$5,
                    orcid=$6,display_topic_ids=ARRAY(SELECT jsonb_array_elements_text($7)::uuid),version=version+1,updated_at=now() WHERE public_id=$1")
                    .bind(id).bind(name).bind(normalize_name(name)).bind(&row["aliases"]).bind(row["biography"].as_str())
                    .bind(row["orcid"].as_str()).bind(&row["display_topic_ids"]).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}
