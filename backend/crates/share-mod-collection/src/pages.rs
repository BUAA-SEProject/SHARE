use super::*;
use axum::extract::{Query, rejection::QueryRejection};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use sha2::Sha256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    page_size: Option<i64>,
    cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TaskPage {
    page_size: Option<i64>,
    cursor: Option<String>,
    source_id: Option<String>,
    task_status: Option<String>,
}
type Params<T> = std::result::Result<Query<T>, QueryRejection>;
pub(super) async fn sources(a: Admin, q: Params<Page>) -> Result<Json<Value>> {
    let q = q.map_err(|_| invalid("来源筛选参数错误"))?.0;
    list(a, false, q, None, None).await
}
pub(super) async fn tasks(a: Admin, q: Params<TaskPage>) -> Result<Json<Value>> {
    let q = q.map_err(|_| invalid("任务筛选参数错误"))?.0;
    let sid = q.source_id.as_deref().map(uuid).transpose()?;
    let status = q
        .task_status
        .map(|x| {
            tasks::STATES
                .iter()
                .find(|(_, v)| *v == x)
                .map(|s| s.0)
                .ok_or_else(|| invalid("未知任务状态"))
        })
        .transpose()?;
    list(
        a,
        true,
        Page {
            page_size: q.page_size,
            cursor: q.cursor,
        },
        sid,
        status,
    )
    .await
}
fn bad() -> AppError {
    AppError::BadRequest {
        code: "INVALID_CURSOR",
        message: "分页游标无效".into(),
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    time: DateTime<Utc>,
    id: Uuid,
    total: i64,
    expires: i64,
}
async fn list(
    a: Admin,
    task: bool,
    q: Page,
    sid: Option<Uuid>,
    status: Option<&str>,
) -> Result<Json<Value>> {
    let size = q.page_size.unwrap_or(20);
    ensure((1..=50).contains(&size))?;
    let mut signer =
        Hmac::<Sha256>::new_from_slice(a.state.config.app_secret.as_bytes()).map_err(|_| bad())?;
    signer.update(
        json!([task, sid, status, size, a.user.account_public_id])
            .to_string()
            .as_bytes(),
    );
    let after = if let Some(token) = q.cursor {
        let (body, tag) = token.split_once('.').ok_or_else(bad)?;
        let mut mac = signer.clone();
        mac.update(body.as_bytes());
        mac.verify_slice(&hex::decode(tag).map_err(|_| bad())?)
            .map_err(|_| bad())?;
        let c: Cursor =
            serde_json::from_slice(&hex::decode(body).map_err(|_| bad())?).map_err(|_| bad())?;
        if c.expires <= Utc::now().timestamp() {
            return Err(AppError::Gone {
                code: "CURSOR_EXPIRED",
                message: "请重新查询".into(),
            });
        }
        Some(c)
    } else {
        None
    };
    let (select, t, filter) = if task {
        (
            tasks::SELECT_LIST,
            "t",
            "($1::uuid IS NULL OR s.public_id=$1) AND ($2::text IS NULL OR t.status=$2)",
        )
    } else {
        (
            sources::SELECT,
            "s",
            "$1::uuid IS NULL AND $2::text IS NULL",
        )
    };
    let sql = format!(
        "SELECT rows.*,count(*) OVER() total FROM ({select} WHERE {filter} AND ($3::timestamptz IS NULL OR {t}.created_at<$3 OR ({t}.created_at=$3 AND {t}.public_id>$4))) rows ORDER BY created_at DESC,public_id LIMIT $5"
    );
    let rows = sqlx::query(&sql)
        .bind(sid)
        .bind(status)
        .bind(after.as_ref().map(|c| c.time))
        .bind(after.as_ref().map(|c| c.id))
        .bind(size + 1)
        .fetch_all(&a.state.pool)
        .await
        .map_err(db)?;
    let total = after
        .as_ref()
        .map(|c| c.total)
        .or_else(|| rows.first().map(|r| r.get("total")))
        .unwrap_or(0);
    let next = if rows.len() > size as usize {
        let last = &rows[size as usize - 1];
        let c = Cursor {
            time: last.get("created_at"),
            id: last.get("public_id"),
            total,
            expires: after.map_or_else(|| Utc::now().timestamp() + 600, |c| c.expires),
        };
        let body = hex::encode(json!(c).to_string());
        signer.update(body.as_bytes());
        Some(format!(
            "{body}.{}",
            hex::encode(signer.finalize().into_bytes())
        ))
    } else {
        None
    };
    let items: Vec<_> = rows
        .iter()
        .take(size as usize)
        .map(|r| {
            if task {
                tasks::view(r)
            } else {
                sources::view(r, &a.state.config)
            }
        })
        .collect();
    Ok(Json(
        json!({"items":items,"next_cursor":next,"page_size":size,"total":total}),
    ))
}
