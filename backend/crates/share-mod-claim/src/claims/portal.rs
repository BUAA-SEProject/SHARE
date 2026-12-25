use super::*;
use crate::input::{EditPortal, ReleaseBinding};
use share_domain::{
    ScholarId,
    outbox_events::{PRIORITY_NORMAL, event_type, object_kind},
};
use share_storage::{OutboxEventInput, publish_outbox_in_tx};

#[derive(FromRow)]
struct PortalRow {
    id: i64,
    public_id: Uuid,
    version: i64,
    biography: String,
    display_topic_ids: Vec<Uuid>,
    ordered_achievement_ids: Vec<Uuid>,
    name: String,
    aliases: Vec<String>,
    publication_status: String,
    data_scope: String,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct ScholarView {
    id: Uuid,
    name: String,
    aliases: Vec<String>,
    biography: String,
    topic_ids: Vec<Uuid>,
    status: String,
    version: i64,
    source_refs: Vec<Value>,
    claim_state: String,
    public_updated_at: DateTime<Utc>,
    ordered_achievement_ids: Vec<Uuid>,
    portal_version: i64,
}

async fn portal_read(tx: &mut PgTx<'_>, id: ScholarId, account: i64) -> Result<PortalRow, AppError> {
    sqlx::query_as("SELECT s.id,s.public_id,s.version,s.biography,s.display_topic_ids,s.ordered_achievement_ids,s.name,s.aliases,s.publication_status,s.data_scope,s.updated_at FROM scholars s JOIN ownership_bindings b ON b.scholar_id=s.id AND b.account_id=$2 AND b.status='active' WHERE s.public_id=$1")
        .bind(id.0).bind(account).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||AppError::Forbidden("需要当前门户的有效绑定".into()))
}

async fn portal(tx: &mut PgTx<'_>, id: ScholarId, account: i64) -> Result<PortalRow, AppError> {
    sqlx::query_as("SELECT s.id,s.public_id,s.version,s.biography,s.display_topic_ids,s.ordered_achievement_ids,s.name,s.aliases,s.publication_status,s.data_scope,s.updated_at FROM scholars s JOIN ownership_bindings b ON b.scholar_id=s.id AND b.account_id=$2 AND b.status='active' WHERE s.public_id=$1 FOR UPDATE")
        .bind(id.0).bind(account).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||AppError::Forbidden("需要当前门户的有效绑定".into()))
}

fn scholar_view(row: PortalRow, source_refs: Vec<Value>, claim_state: String) -> Value {
    json!(ScholarView {
        id: row.public_id,
        name: row.name,
        aliases: row.aliases,
        biography: row.biography,
        topic_ids: row.display_topic_ids,
        status: row.publication_status,
        version: row.version,
        source_refs,
        claim_state,
        public_updated_at: row.updated_at,
        ordered_achievement_ids: row.ordered_achievement_ids,
        portal_version: row.version
    })
}

async fn source_refs(tx: &mut PgTx<'_>, scholar_id: i64) -> Result<Vec<Value>, AppError> {
    let refs: Option<Value> = sqlx::query_scalar(
        "SELECT jsonb_agg(jsonb_build_object(
                    'public_url', sub.source_url,
                    'source_name', sub.source_name,
                    'captured_at', sub.fetched_at
                ) ORDER BY sub.fetched_at DESC, sub.id)
         FROM (
             SELECT source.id, source.source_url, catalog.name AS source_name, source.fetched_at
             FROM source_records source
             JOIN data_sources catalog ON catalog.id=source.source_id
             JOIN achievements achievement ON achievement.id=source.achievement_id
             JOIN contributions contribution ON contribution.achievement_id=achievement.id
             WHERE contribution.scholar_id=$1 AND contribution.status='confirmed'
               AND source.quality_status='normalized'
               AND source.source_url IS NOT NULL AND left(source.source_url,8)='https://'
             ORDER BY source.fetched_at DESC, source.id
             LIMIT 200
         ) sub",
    )
    .bind(scholar_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db)?;
    Ok(refs
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default())
}

impl ClaimWriter<'_> {
    pub async fn get_portal(
        &self,
        tx: &mut PgTx<'_>,
        id: ScholarId,
    ) -> Result<Value, AppError> {
        let row = portal_read(tx, id, self.actor.account_db_id).await?;
        let refs = source_refs(tx, row.id).await?;
        Ok(scholar_view(row, refs, "claimed".into()))
    }

    pub async fn edit_portal(
        &self,
        tx: &mut PgTx<'_>,
        id: ScholarId,
        input: &EditPortal,
    ) -> Result<WriteResult<Value>, AppError> {
        let row = portal(tx, id, self.actor.account_db_id).await?;
        input.validate()?;
        if row.version != input.expected_version {
            return Ok(WriteResult::Conflict {
                code: "VERSION_CONFLICT",
                details: json!({"current_version":row.version}),
            });
        }
        let topic_ids: Vec<Uuid> = input.display_topic_ids.iter().map(|x| x.0).collect();
        let achievement_ids: Vec<Uuid> =
            input.ordered_achievement_ids.iter().map(|x| x.0).collect();
        let topics: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM topics WHERE public_id=ANY($1) AND active")
                .bind(topic_ids.clone())
                .fetch_all(&mut **tx)
                .await
                .map_err(db)?;
        if topics.len() != input.display_topic_ids.len() {
            return Err(AppError::Unprocessable {
                code: "INVALID_INPUT",
                message: "展示领域必须来自现行主题".into(),
            });
        }
        let achievements:Vec<Uuid>=sqlx::query_scalar("SELECT a.public_id FROM achievements a WHERE a.public_id=ANY($2) AND a.publication_status='published' AND EXISTS (SELECT 1 FROM contributions c WHERE c.achievement_id=a.id AND c.scholar_id=$1 AND c.status='confirmed')").bind(row.id).bind(&achievement_ids).fetch_all(&mut **tx).await.map_err(db)?;
        if achievements.len() != input.ordered_achievement_ids.len() {
            return Err(AppError::Unprocessable {
                code: "INVALID_INPUT",
                message: "展示成果必须是本人已确认关联的已发布成果".into(),
            });
        }
        let same = row.biography == input.biography
            && row.display_topic_ids
                == input
                    .display_topic_ids
                    .iter()
                    .map(|x| x.0)
                    .collect::<Vec<_>>()
            && row.ordered_achievement_ids
                == input
                    .ordered_achievement_ids
                    .iter()
                    .map(|x| x.0)
                    .collect::<Vec<_>>();
        if !same {
            sqlx::query("UPDATE scholars SET biography=$2,display_topic_ids=$3,ordered_achievement_ids=$4,version=version+1,updated_at=statement_timestamp() WHERE id=$1").bind(row.id).bind(&input.biography).bind(topic_ids).bind(achievement_ids).execute(&mut **tx).await.map_err(db)?;
        }
        let row = portal(tx, id, self.actor.account_db_id).await?;
        publish_outbox_in_tx(
            tx,
            OutboxEventInput {
                object_kind: object_kind::SCHOLAR,
                object_public_id: row.public_id,
                object_version: row.version,
                event_type: event_type::SCHOLAR_UPSERTED,
                priority: PRIORITY_NORMAL,
                payload: json!({"data_scope":row.data_scope,"claim_state":"claimed","change_kind":"profile_edit"}),
                consumers: &[
                    share_domain::OutboxConsumer::SearchProjector,
                    share_domain::OutboxConsumer::StatsProjector,
                ],
            },
        )
        .await?;
        self.audit(
            tx,
            Change {
                operation: "edit_portal",
                target_kind: object_kind::SCHOLAR,
                target: id.0,
                before: Some(if same { row.version } else { row.version - 1 }),
                after: Some(row.version),
                failure: None,
                details: json!({}),
            },
        )
        .await?;
        let sources = source_refs(tx, row.id).await?;
        Ok(WriteResult::Applied(scholar_view(
            row,
            sources,
            "claimed".into(),
        )))
    }
    pub async fn release_binding(
        &self,
        tx: &mut PgTx<'_>,
        id: ScholarId,
        input: &ReleaseBinding,
    ) -> Result<WriteResult<Value>, AppError> {
        let row = portal(tx, id, self.actor.account_db_id).await?;
        input.validate()?;
        let binding:(Uuid,i64)=sqlx::query_as("SELECT public_id,version FROM ownership_bindings WHERE scholar_id=$1 AND account_id=$2 AND status='active' FOR UPDATE").bind(row.id).bind(self.actor.account_db_id).fetch_one(&mut **tx).await.map_err(db)?;
        if binding.1 != input.expected_binding_version {
            return Ok(WriteResult::Conflict {
                code: "VERSION_CONFLICT",
                details: json!({"current_version":binding.1}),
            });
        }
        let (created,revoked):(DateTime<Utc>,DateTime<Utc>)=sqlx::query_as("UPDATE ownership_bindings SET status='revoked',revoke_reason='released',revoked_at=statement_timestamp(),version=version+1 WHERE public_id=$1 AND status='active' RETURNING created_at,revoked_at").bind(binding.0).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||AppError::Conflict {
                code: "STATE_CONFLICT",
                message: "绑定已变化".into(),
            })?;
        publish_unclaimed(tx, id).await?;
        self.audit(
            tx,
            Change {
                operation: "release_binding",
                target_kind: object_kind::SCHOLAR,
                target: id.0,
                before: Some(binding.1),
                after: Some(binding.1 + 1),
                failure: None,
                details: json!({"reason":input.reason}),
            },
        )
        .await?;
        self.state
            .tx_services
            .notification
            .enqueue_in_app_and_email(
                tx,
                NotificationEnqueueInput {
                    recipient_account_id: self.actor.account_public_id,
                    event_id: Uuid::new_v4(),
                    template_code: "binding_released".into(),
                    target_kind: Some(object_kind::SCHOLAR.into()),
                    target_public_id: Some(id.0),
                    summary: "门户绑定已解除".into(),
                    enqueue_email: true,
                },
            )
            .await?;
        Ok(WriteResult::Applied(
            json!({"id":binding.0,"scholar_id":id.0,"account_id":self.actor.account_public_id.0,"status":"revoked","revoke_reason":"released","version":binding.1+1,"created_at":created,"revoked_at":revoked}),
        ))
    }
}

pub(crate) async fn publish_unclaimed(tx: &mut PgTx<'_>, id: ScholarId) -> Result<(), AppError> {
    let (version, scope):(i64,String)=sqlx::query_as("UPDATE scholars SET version=version+1,updated_at=statement_timestamp() WHERE public_id=$1 RETURNING version,data_scope").bind(id.0).fetch_one(&mut **tx).await.map_err(db)?;
    publish_outbox_in_tx(
        tx,
        OutboxEventInput {
            object_kind: object_kind::SCHOLAR,
            object_public_id: id.0,
            object_version: version,
            event_type: event_type::SCHOLAR_UPSERTED,
            priority: PRIORITY_NORMAL,
            payload: json!({"data_scope":scope,"claim_state":"unclaimed","change_kind":"binding_released"}),
            consumers: &[
                share_domain::OutboxConsumer::SearchProjector,
                share_domain::OutboxConsumer::StatsProjector,
            ],
        },
    )
    .await?;
    Ok(())
}
