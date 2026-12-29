use super::*;
use chrono::{DateTime, Datelike, Duration, Utc};

// 创建时固定查询范围，使跨年续跑和新一轮调度使用各自的查询。
pub(super) fn default_scope(source: &PgRow) -> Value {
    query_scope(sources::api_adapter(source), Utc::now())
}

fn query_scope(adapter: Option<&str>, now: DateTime<Utc>) -> Value {
    match adapter {
        Some("openalex") => json!({"publication_year": (now + Duration::hours(8)).year()}),
        Some("openalex_awards") => json!({
            "institution_ids":["I82880672","I99065089","I20231570","I125839683","I139759216"],
            "year_from":2022,"year_to":2026
        }),
        Some("lens_patents") => json!({
            "applicants":["北京航空航天大学","北京航空学院","Beihang University","UNIV BEIHANG","UNIV BEIJING AERONAUTICS","BEIJING UNIV AERONAUTICS"],
            "year_from":2022,"year_to":2026,"granted_only":true,"jurisdictions":["CN","US"]
        }),
        Some("nsf") => json!({"keyword": "computer science"}),
        _ => json!({}),
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Create {
    pub source_id: String,
    pub scope: Value,
    batch_size: i32,
    pub data_scope: String,
    preview_id: Option<String>,
    pub mapping_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_total: Option<i64>,
}
// 列表接口不展示 publication_progress，避免对整页任务逐条回表扫描 source_records × achievements。
pub(super) const SELECT_LIST: &str = "SELECT t.*,s.public_id source_uuid,p.public_id parent_uuid,
 '{}'::jsonb publication_progress FROM collection_tasks t JOIN data_sources s ON s.id=t.source_id LEFT JOIN collection_tasks p ON p.id=t.parent_task_id";
pub(super) const SELECT: &str = "SELECT t.*,s.public_id source_uuid,p.public_id parent_uuid,
 (SELECT jsonb_build_object('linked',count(*),'published',count(*) FILTER (WHERE a.publication_status='published'),'pending_review',count(*) FILTER (WHERE a.publication_status='pending_review')) FROM (SELECT DISTINCT achievement_id FROM source_records WHERE task_id=t.id AND achievement_id IS NOT NULL) r JOIN achievements a ON a.id=r.achievement_id) publication_progress FROM collection_tasks t JOIN data_sources s ON s.id=t.source_id LEFT JOIN collection_tasks p ON p.id=t.parent_task_id";
pub(super) const STATES: [(&str, &str); 6] = [
    ("queued", "待执行"),
    ("running", "运行中"),
    ("retrying", "重试"),
    ("succeeded", "成功"),
    ("failed", "失败"),
    ("stopped", "已停止"),
];
pub(super) fn view(t: &PgRow) -> Value {
    let status = t.get::<String, _>("status");
    let count = |k: &str| t.get::<i64, _>(k);
    let mut v = json!({"id":t.get::<Uuid,_>("public_id"),"source_id":t.get::<Uuid,_>("source_uuid"),"parent_id":t.get::<Option<Uuid>,_>("parent_uuid"),
 "status":STATES.iter().find(|(s,_)|*s==status).map(|(_,v)|v),"scope":t.get::<Value,_>("scope_params"),"batch_size":t.get::<i32,_>("batch_size"),"data_scope":t.get::<String,_>("data_scope"),
 "estimated_total":t.get::<Option<i64>,_>("estimated_total"),
 "cursor":if t.get::<Option<Value>,_>("cursor_state").is_some(){"***"}else{""},
 "error":t.get::<Option<String>,_>("failure_code").map(|code|json!({"code":code,"message":t.get::<Option<String>,_>("failure_message"),"next_attempt_at":t.get::<DateTime<Utc>,_>("next_attempt_at")})),
 "created_at":t.get::<DateTime<Utc>,_>("created_at"),"ended_at":t.get::<Option<DateTime<Utc>>,_>("finished_at"),"publication_progress":t.get::<Value,_>("publication_progress")});
    for k in [
        "processed_count",
        "new_count",
        "updated_count",
        "duplicate_count",
        "quarantined_count",
        "version",
        "execution_version",
    ] {
        v[k] = json!(count(k))
    }
    for k in ["quarantine_reason_counts", "auxiliary_entity_counts"] {
        v[k] = t.get(k)
    }
    v
}
pub(super) async fn get_task(a: Admin, Path(id): Path<String>) -> Result<Json<Value>> {
    let row = sqlx::query(&format!("{SELECT} WHERE t.public_id=$1"))
        .bind(uuid(&id)?)
        .fetch_one(&a.state.pool)
        .await
        .map_err(db)?;
    Ok(Json(view(&row)))
}
pub(super) async fn records(a: Admin, Path(id): Path<String>) -> Result<Json<Value>> {
    use object_store::{ObjectStore, path::Path as Key};

    let (achievements, rejected, counts): (Value, sqlx::types::Json<Vec<Value>>, Value) = sqlx::query_as(
        "WITH task AS (SELECT id FROM collection_tasks WHERE public_id=$1),
         latest AS (
            SELECT achievement_id, max(id) AS last_id FROM source_records
            WHERE task_id=(SELECT id FROM task) AND achievement_id IS NOT NULL
            GROUP BY achievement_id ORDER BY last_id DESC LIMIT 20
         ), rejected AS (
            SELECT id,source_record_key,raw_object_key,quality_status,quarantine_reason
            FROM source_records WHERE task_id=(SELECT id FROM task) AND quarantine_reason IS NOT NULL
         )
         SELECT COALESCE((SELECT jsonb_agg(jsonb_build_object(
                    'id',a.public_id,'title',a.title,'type',a.type,'statistical_year',a.statistical_year,
                    'publication_status',a.publication_status) ORDER BY l.last_id DESC)
                  FROM latest l JOIN achievements a ON a.id=l.achievement_id),'[]'),
                COALESCE((SELECT jsonb_agg(to_jsonb(r)-'id' ORDER BY id DESC)
                  FROM (SELECT * FROM rejected ORDER BY id DESC LIMIT 20) r),'[]'),
                COALESCE((SELECT jsonb_object_agg(quarantine_reason,n)
                  FROM (SELECT quarantine_reason,count(*) n FROM rejected GROUP BY quarantine_reason) c),'{}')
         FROM task",
    )
    .bind(uuid(&id)?)
    .fetch_one(&a.state.pool)
    .await
    .map_err(db)?;

    // 隔离行可能只有文件行号。只公开归档中的题名，不返回私有对象键。
    let mut quarantined = Vec::new();
    let store = files::bucket(&a.state.config).ok();
    for row in rejected.0 {
        let bytes = if let (Some(store), Some(key)) = (&store, row["raw_object_key"].as_str())
            && let Ok(object) = store.get(&Key::from(key)).await
        {
            object.bytes().await.ok()
        } else {
            None
        };
        quarantined.push(quarantine_sample(&row, bytes.as_deref()));
    }
    Ok(Json(json!({
        "achievements":achievements,
        "quarantined":quarantined,
        "quarantine_reason_counts":counts
    })))
}

fn quarantine_sample(row: &Value, archive: Option<&[u8]>) -> Value {
    let envelope = archive.and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok());
    let title = envelope
        .as_ref()
        .and_then(|v| v["payload"]["title"].as_str());
    json!({
        "source_record_key":row["source_record_key"],"title":title,
        "quality_status":row["quality_status"],"quarantine_reason":row["quarantine_reason"]
    })
}

async fn one(tx: &mut PgTx<'_>, id: Uuid) -> Result<Value> {
    Ok(view(
        &sqlx::query(&format!("{SELECT} WHERE t.public_id=$1"))
            .bind(id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?,
    ))
}
fn requested_total(v: &Create) -> Result<Option<i64>> {
    ensure(v.estimated_total.is_none_or(|n| n >= 0))?;
    let limit = v.scope["max_records"].as_i64().filter(|n| *n >= 0);
    Ok(match (v.estimated_total, limit) {
        (Some(total), Some(limit)) => Some(total.min(limit)),
        (total, _) => total,
    })
}

pub(super) async fn create(tx: &mut PgTx<'_>, a: &Admin, mut v: Create) -> Result<Value> {
    ensure(
        v.scope.is_object() && (1..=1000).contains(&v.batch_size) && valid(&v.mapping_version, 64),
    )?;
    let estimated_total = requested_total(&v)?;
    data_scope(&v.data_scope)?;
    let s = sources::lock(tx, uuid(&v.source_id)?).await?;
    sources::ready(&s, &a.state.config)?;
    if s.get::<String, _>("mapping_version") != v.mapping_version {
        return Err(conflict());
    }
    let file = s.get::<String, _>("acquisition_method") == "file";
    ensure(file == v.preview_id.is_some())?;
    if file {
        ensure(v.scope.as_object().is_some_and(|o| {
            o.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "file_ref"
                        | "sha256"
                        | "file_sha256"
                        | "kind"
                        | "year"
                        | "years"
                        | "allowed_types"
                )
            })
        }))?
    } else {
        ensure(v.scope.get("file_ref").is_none())?;
        if v.scope == json!({}) {
            v.scope = default_scope(&s);
        }
    }
    network::check_scope(
        &v.scope,
        &s.get::<Vec<String>, _>("allowed_hosts"),
        &s.get::<Vec<String>, _>("entrypoints"),
    )
    .await?;
    let pid = if let Some(id) = &v.preview_id {
        Some(files::consume(tx, a, &s, uuid(id)?, &v).await?)
    } else {
        None
    };
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO collection_tasks(source_id,preview_id,data_scope,scope_params,mapping_version,
            batch_size,created_by,estimated_total,next_attempt_at)
         VALUES($1,$2,$3,$4,$5,$6,$7,
            COALESCE($8::bigint,(SELECT estimated_records FROM import_previews WHERE id=$2)),
            greatest(now(),(SELECT max(next_attempt_at) FROM collection_tasks
                WHERE source_id=$1 AND failure_code='SOURCE_RATE_LIMITED')))
         RETURNING public_id",
    )
    .bind(s.get::<i64, _>("id"))
    .bind(pid)
    .bind(v.data_scope)
    .bind(v.scope)
    .bind(v.mapping_version)
    .bind(v.batch_size)
    .bind(a.user.account_db_id)
    .bind(estimated_total)
    .fetch_one(&mut **tx)
    .await
    .map_err(db)?;
    one(tx, id).await
}
pub(super) async fn stop(tx: &mut PgTx<'_>, id: Uuid, v: Stop) -> Result<Value> {
    ensure(valid(&v.reason, 1000) && v.expected_version >= 1)?;
    let result=sqlx::query("UPDATE collection_tasks SET status='stopped',execution_version=execution_version+1,lease_token=NULL,lease_until=NULL,stop_reason=$3,finished_at=now(),updated_at=now(),version=version+1 WHERE public_id=$1 AND version=$2 AND status IN ('queued','running','retrying')").bind(id).bind(v.expected_version).bind(redact(&v.reason)).execute(&mut **tx).await.map_err(db)?;
    if result.rows_affected() != 1 {
        return Err(conflict());
    }
    one(tx, id).await
}
pub(super) async fn resume(tx: &mut PgTx<'_>, a: &Admin, id: Uuid, version: i64) -> Result<Value> {
    let sid:Uuid=sqlx::query_scalar("SELECT s.public_id FROM data_sources s JOIN collection_tasks t ON t.source_id=s.id WHERE t.public_id=$1").bind(id).fetch_one(&mut **tx).await.map_err(db)?;
    let s = sources::lock(tx, sid).await?;
    sources::ready(&s, &a.state.config)?;
    let old = sqlx::query("SELECT * FROM collection_tasks WHERE public_id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
    check_version(old.get("version"), version)?;
    if !matches!(
        old.get::<String, _>("status").as_str(),
        "failed" | "stopped"
    ) || old.get::<String, _>("mapping_version") != s.get::<String, _>("mapping_version")
    {
        return Err(conflict());
    }
    network::check_scope(
        &old.get::<Value, _>("scope_params"),
        &s.get::<Vec<String>, _>("allowed_hosts"),
        &s.get::<Vec<String>, _>("entrypoints"),
    )
    .await?;
    let new = child(tx, &old, a.user.account_db_id).await?;
    one(tx, new).await
}
fn recover(cursor: Option<Value>, expired: bool) -> Option<Value> {
    let v = cursor?;
    let outdated = v["expires_at"]
        .as_str()
        .and_then(|s| s.parse::<DateTime<Utc>>().ok())
        .is_some_and(|d| d <= Utc::now());
    if !(expired || outdated || v["expired"] == true) {
        return Some(v);
    }
    let at = ["last_committed_at", "record_time", "updated_at"]
        .iter()
        .find_map(|k| v[*k].as_str()?.parse::<DateTime<Utc>>().ok());
    let mut state = json!({});
    if let Some(shard) = v.get("shard") {
        state["shard"] = shard.clone()
    }
    if let Some(start) = at.and_then(|d| d.checked_sub_signed(Duration::days(7))) {
        state["from"] = json!(start)
    } else if v.get("shard").is_some() {
        state["offset"] = json!(0)
    } else {
        return None;
    }
    Some(state)
}
pub(super) async fn child(tx: &mut PgTx<'_>, old: &PgRow, actor: i64) -> Result<Uuid> {
    let cursor = recover(
        old.get("cursor_state"),
        old.get::<Option<String>, _>("failure_code").as_deref() == Some("CURSOR_EXPIRED"),
    );
    sqlx::query_scalar(
        "INSERT INTO collection_tasks(source_id,parent_task_id,data_scope,scope_params,mapping_version,
            batch_size,created_by,cursor_state,next_attempt_at,estimated_total)
         SELECT source_id,id,data_scope,scope_params,mapping_version,batch_size,$2,$3,
            greatest(now(),next_attempt_at),
            CASE WHEN estimated_total IS NOT NULL THEN greatest(0,estimated_total-processed_count) END
         FROM collection_tasks WHERE id=$1 RETURNING public_id",
    )
    .bind(old.get::<i64, _>("id"))
    .bind(actor)
    .bind(cursor)
    .fetch_one(&mut **tx)
    .await
    .map_err(db)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_select_skips_publication_progress_subquery() {
        assert!(!SELECT_LIST.contains("source_records"));
        assert!(!SELECT_LIST.contains("achievements"));
        assert!(SELECT_LIST.contains("publication_progress"));
        assert!(SELECT.contains("SELECT DISTINCT achievement_id FROM source_records"));
    }

    #[test]
    fn estimated_total_is_optional_nonnegative_and_capped() {
        let mut body = json!({
            "source_id": Uuid::nil(), "scope":{"max_records":10}, "batch_size":5,
            "data_scope":"real", "mapping_version":"v1"
        });
        let old: Create = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(requested_total(&old).unwrap(), None);
        assert!(json!(old).get("estimated_total").is_none());
        for (value, expected) in [(None, None), (Some(0), Some(0)), (Some(12), Some(10))] {
            body["estimated_total"] = json!(value);
            let request = serde_json::from_value(body.clone()).unwrap();
            assert_eq!(requested_total(&request).unwrap(), expected);
        }
        body["estimated_total"] = json!(-1);
        assert!(requested_total(&serde_json::from_value(body).unwrap()).is_err());
    }

    #[test]
    fn quarantine_samples_only_expose_the_title_from_the_archive() {
        let row = json!({"source_record_key":"a","raw_object_key":"private",
            "quality_status":"pending_link","quarantine_reason":"missing_application_number"});
        let raw = json!({"payload":{"title":"专利","source_fields":{"private":1}}}).to_string();
        assert_eq!(
            quarantine_sample(&row, Some(raw.as_bytes())),
            json!({
                "source_record_key":"a","title":"专利","quality_status":"pending_link",
                "quarantine_reason":"missing_application_number"
            })
        );
        assert!(quarantine_sample(&row, None)["title"].is_null());
        assert!(quarantine_sample(&row, Some(br#"{"payload":{"line":1}}"#))["title"].is_null());
    }

    #[test]
    fn pipeline_default_queries_use_schedule_timezone() {
        let at = "2025-12-31T16:00:00Z".parse().unwrap();
        assert_eq!(
            query_scope(Some("openalex"), at),
            json!({"publication_year":2026})
        );
        assert_eq!(
            query_scope(Some("nsf"), at),
            json!({"keyword":"computer science"})
        );
        assert_eq!(query_scope(None, at), json!({}));
    }

    #[test]
    fn ac35_watermark() {
        assert_eq!(
            recover(
                Some(json!({"record_time":"2025-01-05T01:00:00Z","expired":true})),
                false
            )
            .unwrap()["from"],
            "2024-12-29T01:00:00Z"
        );
        assert_eq!(
            recover(Some(json!({"shard":3,"offset":22})), true),
            Some(json!({"shard":3,"offset":0}))
        );
    }
    #[test]
    fn pipeline_restarts_expired_opaque_cursor_from_beginning() {
        let cursor = Some(json!("opaque"));
        assert_eq!(recover(cursor.clone(), false), cursor);
        assert_eq!(recover(cursor, true), None);
        assert_eq!(
            recover(Some(json!({"expired":true,"offset":10})), false),
            None
        );
    }
}

#[test]
fn default_scopes_for_projects_and_patents() {
    let now = Utc::now();
    assert_eq!(
        query_scope(Some("openalex_awards"), now),
        json!({
            "institution_ids":["I82880672","I99065089","I20231570","I125839683","I139759216"],
            "year_from":2022,"year_to":2026
        })
    );
    assert_eq!(
        query_scope(Some("lens_patents"), now),
        json!({
            "applicants":["北京航空航天大学","北京航空学院","Beihang University","UNIV BEIHANG","UNIV BEIJING AERONAUTICS","BEIJING UNIV AERONAUTICS"],
            "year_from":2022,"year_to":2026,"granted_only":true,"jurisdictions":["CN","US"]
        })
    );
}
