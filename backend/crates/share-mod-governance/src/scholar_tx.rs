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
    change: Option<&Value>,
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
    if let (Value::Object(fields), Some(Value::Object(extra))) = (&mut payload, change) {
        fields.extend(extra.clone());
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

#[path = "scholar_undo.rs"]
pub mod undo;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_decision(
    tx: &mut PgTx<'_>,
    kind: &str,
    source: &str,
    actor: Option<i64>,
    run: Option<i64>,
    reason: &str,
    summary: Value,
    policy_version: &str,
) -> Result<(i64, Uuid)> {
    sqlx::query_as("INSERT INTO governance_decisions
        (decision_kind,decided_by_kind,actor_account_id,ai_run_id,rationale,summary_payload,policy_version)
        VALUES($1::text,$2,$3,$4,$5,CASE WHEN $1='merge_scholar' THEN
            $6::jsonb || jsonb_build_object('last_contribution_id',(SELECT coalesce(max(id),0) FROM contributions))
            ELSE $6 END,$7) RETURNING id,public_id")
        .bind(kind).bind(source).bind(actor).bind(run).bind(reason).bind(summary).bind(policy_version)
        .fetch_one(&mut **tx).await.map_err(db)
}

// 仅快照本次实际修改的对象。映射以来源和外部作者标识组成主键，单独记录。
pub(crate) async fn record_effect(
    tx: &mut PgTx<'_>,
    decision: i64,
    kind: &str,
    action: &str,
    ids: &[Uuid],
) -> Result<()> {
    let table = match kind {
        "scholar" => "scholars",
        "contribution" => "contributions",
        "review_case" => "review_cases",
        _ => return Err(invalid("未知决策对象")),
    };
    sqlx::query(&format!(
        "INSERT INTO governance_decision_effects
        (decision_id,target_kind,target_id,target_public_id,action,before_snapshot)
        SELECT $1,$2,t.id,t.public_id,$3,to_jsonb(t) FROM {table} t WHERE public_id=ANY($4)"
    ))
    .bind(decision)
    .bind(kind)
    .bind(action)
    .bind(ids)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    Ok(())
}

pub(crate) async fn finish_effects(tx: &mut PgTx<'_>, decision: i64) -> Result<()> {
    sqlx::query("WITH snapshots AS MATERIALIZED (
        SELECT e.id, CASE target_kind
          WHEN 'scholar' THEN (SELECT to_jsonb(s) FROM scholars s WHERE s.id=e.target_id)
          WHEN 'contribution' THEN (SELECT to_jsonb(c) FROM contributions c WHERE c.id=e.target_id)
          WHEN 'review_case' THEN (SELECT to_jsonb(r) FROM review_cases r WHERE r.id=e.target_id)
          WHEN 'scholar_source_mapping' THEN (SELECT to_jsonb(m) FROM scholar_source_mappings m
            WHERE m.source_id=e.target_id AND m.external_author_key=e.before_snapshot->>'external_author_key')
        END AS snapshot
        FROM governance_decision_effects e WHERE decision_id=$1 AND target_kind<>'exclusion')
        UPDATE governance_decision_effects e SET after_snapshot=coalesce(s.snapshot,'{}'),
            after_version=(s.snapshot->>'version')::bigint
        FROM snapshots s WHERE e.id=s.id")
        .bind(decision).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

pub(crate) fn identity_change(before: &[Uuid], after: &[Uuid], works: &[Uuid]) -> Value {
    let mut affected = before.to_vec();
    affected.extend_from_slice(after);
    affected.sort_unstable();
    affected.dedup();
    json!({"change_kind":"contribution_link","before_scholar_ids":before,
        "after_scholar_ids":after,"affected_scholar_ids":affected,"affected_achievement_ids":works})
}

pub(crate) async fn combine_contributions(
    tx: &mut PgTx<'_>,
    kind: Target,
    kept: i64,
    keys: &[i64],
    decision_id: Option<i64>,
) -> Result<()> {
    let (column, other) = match kind {
        Target::Achievement => ("achievement_id", "scholar_id"),
        Target::Scholar => ("scholar_id", "achievement_id"),
    };
    // 先锁定参与合并的行，再按成果、学者和角色分组。删除仅消费归档成功的行。
    let sql=format!("WITH locked AS MATERIALIZED (
        SELECT * FROM contributions WHERE {column}=ANY($2) ORDER BY id FOR UPDATE
    ), groups AS (
        SELECT (array_agg(id ORDER BY ({column}=$1) DESC,id))[1] keeper,array_agg(id) members
        FROM locked WHERE status='confirmed' GROUP BY {other},role_code HAVING count(*)>1
    ), members AS (
        SELECT keeper,unnest(members) AS id FROM groups
    ), effects AS (
        INSERT INTO governance_decision_effects
            (decision_id,target_kind,target_id,target_public_id,action,before_snapshot)
        SELECT $3,'contribution',c.id,c.public_id,
            CASE WHEN g.keeper IS NULL THEN 'move' WHEN c.id=g.keeper THEN 'keep' ELSE 'fold' END,to_jsonb(c)
        FROM locked c LEFT JOIN members g ON c.id=g.id
        WHERE $3::bigint IS NOT NULL AND (c.{column}<>$1 OR g.keeper IS NOT NULL)
    ), archived AS (
        INSERT INTO contribution_history(original_contribution_id,original_public_id,achievement_id,
            scholar_id,raw_name,source_author_key,role_code,author_order,affiliation_org_id,raw_affiliation,
            status,decision_source,evidence,version,original_created_at,original_updated_at,kept_contribution_id,decision_id)
        SELECT c.id,c.public_id,c.achievement_id,c.scholar_id,c.raw_name,c.source_author_key,c.role_code,
            c.author_order,c.affiliation_org_id,c.raw_affiliation,c.status,c.decision_source,c.evidence,
            c.version,c.created_at,c.updated_at,g.keeper,$3
        FROM locked c JOIN members g ON c.id=g.id WHERE c.id<>g.keeper
        RETURNING original_contribution_id
    ), combined AS (
        UPDATE contributions c SET evidence=coalesce((SELECT jsonb_agg(item ORDER BY link.id,pos)
            FROM contributions link CROSS JOIN LATERAL jsonb_array_elements(link.evidence) WITH ORDINALITY ev(item,pos)
            WHERE link.id=ANY(g.members)),'[]'),version=version+1,updated_at=now()
        FROM groups g WHERE c.id=g.keeper
    )
    DELETE FROM contributions c USING archived a WHERE c.id=a.original_contribution_id");
    sqlx::query(&sql)
        .bind(kept)
        .bind(keys)
        .bind(decision_id)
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

// 按原 ID 迁移。冲突时保留幸存者已有的记录，撤销只需恢复被删行。
async fn migrate_exclusions(
    tx: &mut PgTx<'_>,
    kept: i64,
    keys: &[i64],
    decision: i64,
) -> Result<()> {
    let absorbed: Vec<_> = keys.iter().copied().filter(|id| *id != kept).collect();
    let rows: Vec<Value> = sqlx::query_scalar(
        "DELETE FROM disambiguation_exclusions e
 WHERE primary_scholar_id=ANY($1) OR secondary_scholar_id=ANY($1) RETURNING to_jsonb(e)",
    )
    .bind(&absorbed)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    for before in rows {
        let mut row = before.clone();
        for field in ["primary_scholar_id", "secondary_scholar_id"] {
            if row[field].as_i64().is_some_and(|id| absorbed.contains(&id)) {
                row[field] = json!(kept)
            }
        }
        let after: Option<Value> = if row["primary_scholar_id"] == row["secondary_scholar_id"] {
            None
        } else {
            sqlx::query_scalar(
                "INSERT INTO disambiguation_exclusions AS e OVERRIDING SYSTEM VALUE
 SELECT * FROM jsonb_populate_record(NULL::disambiguation_exclusions,$1)
 ON CONFLICT DO NOTHING RETURNING to_jsonb(e)",
            )
            .bind(row)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db)?
        };
        sqlx::query("INSERT INTO governance_decision_effects(decision_id,target_kind,target_id,action,before_snapshot,after_snapshot)
 VALUES($1,'exclusion',($2->>'id')::bigint,$3,$2,coalesce($4,'{}'::jsonb))")
 .bind(decision).bind(before).bind(if after.is_some(){"migrate"}else{"dedup_delete"}).bind(after).execute(&mut **tx).await.map_err(db)?;
    }
    Ok(())
}

pub(crate) async fn merge_people(
    tx: &mut PgTx<'_>,
    row: &mut Value,
    kept: i64,
    keys: &[i64],
    rows: &[Value],
    decision: i64,
) -> Result<Value> {
    let people: Vec<Uuid> =
        sqlx::query_scalar("SELECT public_id FROM scholars WHERE id=ANY($1) ORDER BY id")
            .bind(keys)
            .fetch_all(&mut **tx)
            .await
            .map_err(db)?;
    record_effect(tx, decision, "scholar", "merge", &people).await?;
    row["aliases"] = json!(aliases(row["name"].as_str().ok_or_else(conflict)?, rows));
    let topics:Vec<Uuid>=sqlx::query_scalar("SELECT t.public_id FROM scholars s CROSS JOIN LATERAL unnest(s.display_topic_ids) WITH ORDINALITY topic(id,pos)
        JOIN topics t ON t.public_id=topic.id AND t.active WHERE s.id=ANY($1) GROUP BY t.public_id ORDER BY bool_or(s.id=$2) DESC,min(pos),t.public_id LIMIT 20")
        .bind(keys).bind(kept).fetch_all(&mut **tx).await.map_err(db)?;
    row["display_topic_ids"] = json!(topics);
    sqlx::query("UPDATE scholars SET publication_status='merged',merged_into_id=$1,orcid=NULL,version=version+1,updated_at=now() WHERE id=ANY($2) AND id<>$1")
        .bind(kept).bind(keys).execute(&mut **tx).await.map_err(db)?;
    sqlx::query("WITH prior AS (
        SELECT * FROM scholar_source_mappings WHERE scholar_id=ANY($2) AND scholar_id<>$1 FOR UPDATE
    ), logged AS (
        INSERT INTO governance_decision_effects(decision_id,target_kind,target_id,action,before_snapshot)
        SELECT $3,'scholar_source_mapping',source_id,'move',to_jsonb(p) FROM prior p
    )
    UPDATE scholar_source_mappings m SET origin_scholar_id=coalesce(m.origin_scholar_id,m.scholar_id),
        scholar_id=$1,version=m.version+1,updated_at=now()
    FROM prior p WHERE m.source_id=p.source_id AND m.external_author_key=p.external_author_key")
        .bind(kept).bind(keys).bind(decision).execute(&mut **tx).await.map_err(db)?;
    migrate_exclusions(tx, kept, keys, decision).await?;
    combine_contributions(tx, Target::Scholar, kept, keys, Some(decision)).await?;
    let survivor: Uuid =
        serde_json::from_value(row["public_id"].clone()).map_err(|_| conflict())?;
    persist_scholar(tx, survivor, row).await?;
    finish_effects(tx, decision).await?;
    let works: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT a.public_id FROM governance_decision_effects e
        JOIN achievements a ON a.id=(e.before_snapshot->>'achievement_id')::bigint
        WHERE e.decision_id=$1 AND e.target_kind='contribution' ORDER BY a.public_id",
    )
    .bind(decision)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    let mut payload = identity_change(&people, &[survivor], &works);
    payload["change_kind"] = json!("merge_scholar");
    payload["survivor_id"] = json!(survivor);
    payload["absorbed_ids"] = json!(
        people
            .iter()
            .filter(|id| **id != survivor)
            .collect::<Vec<_>>()
    );
    Ok(payload)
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

pub(crate) async fn has_public_basis(
    tx: &mut PgTx<'_>,
    id: Uuid,
    works_only: bool,
) -> Result<bool> {
    sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM contributions c JOIN achievements a ON a.id=c.achievement_id
                JOIN scholars s ON s.id=c.scholar_id WHERE s.public_id=$1 AND c.status='confirmed' AND a.publication_status='published' AND a.data_scope=s.data_scope)
                OR (NOT $2 AND (EXISTS(SELECT FROM scholar_source_mappings m JOIN scholars s ON s.id=m.scholar_id WHERE s.public_id=$1 AND m.status='active'
                AND EXISTS(SELECT FROM jsonb_array_elements(m.evidence) ev WHERE ev->>'kind'='public_url' AND ev->>'url' LIKE 'https://%'))
                OR EXISTS(SELECT FROM review_cases r WHERE target_public_id=$1 AND decision='create' AND EXISTS
                (SELECT FROM jsonb_array_elements(r.decision_payload->'scholar_spec'->'evidence') ev WHERE ev->>'kind'='public_url'))))")
                .bind(id).bind(works_only).fetch_one(&mut **tx).await.map_err(db)
}
