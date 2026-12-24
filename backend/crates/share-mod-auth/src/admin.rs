//! DI03 / DI04 account administration. Never project credential columns.
mod status;

pub use status::{set_account_status, set_account_status_from_headers};

use crate::admin_inputs::{AccountCursor, AccountFilter, AccountListParams};
use crate::{AccountView, rate_limit::storage_error};
use serde::Serialize;
use share_core::AppError;
use share_storage::{PgTx, StorageError, VerifiedSession};
use sqlx::{PgConnection, PgPool};

// Both disabling an account and changing admin roles take this transaction lock first.
const ADMIN_GUARD_LOCK_KEY: i64 = 0x5348_4152_4541_444D;
pub(crate) const VIEW_COLUMNS: &str =
    "public_id AS account_public_id, username, display_name, email,
                            is_admin, status, version, created_at AS account_created_at";

pub(crate) async fn lock_admin_guard(tx: &mut PgTx<'_>) -> Result<(), AppError> {
    // Take fresh snapshots *after* any wait, even if a deployment changes the DB default.
    // Both callers invoke this before reading accounts in their write transaction.
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut **tx)
        .await
        .map_err(storage_error)?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(ADMIN_GUARD_LOCK_KEY)
        .execute(&mut **tx)
        .await
        .map_err(storage_error)?;
    Ok(())
}

pub(crate) fn di17_error(error: StorageError) -> AppError {
    match error {
        StorageError::Db(e) => storage_error(e),
        other => other.into(),
    }
}

pub fn mask_email(email: &str) -> String {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return "[redacted]".into();
    };
    let mut chars = local.chars();
    let masked = match (chars.next(), chars.next()) {
        (Some(first), Some(_)) => format!("{first}***"),
        _ => "*".into(),
    };
    // '*' is itself legal in a local part; do not accidentally return the original.
    let masked = if masked == local { "**" } else { &masked };
    format!("{masked}@{domain}")
}

pub(crate) async fn require_admin(
    conn: &mut PgConnection,
    actor: &VerifiedSession,
    lock_account: bool,
) -> Result<(), AppError> {
    let sql = "SELECT status = 'active', is_admin FROM accounts WHERE id = $1 AND public_id = $2";
    let lock = if lock_account { " FOR SHARE" } else { "" };
    let flags: Option<(bool, bool)> = sqlx::query_as(&format!("{sql}{lock}"))
        .bind(actor.account_db_id)
        .bind(actor.account_public_id.0)
        .fetch_optional(conn)
        .await
        .map_err(storage_error)?;
    match flags {
        Some((true, true)) => Ok(()),
        Some((true, false)) => Err(AppError::Forbidden("需要有效管理员权限".into())),
        _ => Err(AppError::Unauthenticated("账号不存在或未启用".into())),
    }
}

#[derive(Serialize)]
pub struct AccountPage {
    pub items: Vec<AccountView>,
    pub next_cursor: Option<String>,
    pub page_size: u8,
    pub total: i64,
}

// Both queries bind the same escaped pattern. The count deliberately ignores the cursor.
const FILTER: &str = r"($1::text IS NULL OR status = $1) AND ($3::bool IS NULL OR is_admin=$3) AND
    ($2::text IS NULL OR username_lower LIKE lower($2) ESCAPE E'\\'
                      OR lower(display_name) LIKE lower($2) ESCAPE E'\\')";

pub async fn list_accounts(
    db: &PgPool,
    actor: &VerifiedSession,
    params: AccountListParams,
) -> Result<AccountPage, AppError> {
    let mut tx = db.begin().await.map_err(storage_error)?;
    // Authorization, filtered count and keyset page all see the same snapshot.
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(storage_error)?;
    require_admin(&mut tx, actor, false).await?;
    let AccountListParams {
        q,
        role,
        status,
        page_size,
        cursor,
    } = params;
    if !(1..=50).contains(&page_size) {
        return Err(AppError::Unprocessable {
            code: "INVALID_INPUT",
            message: "账号分页大小无效".into(),
        });
    }
    let status = status.map(|s| match s {
        AccountFilter::Pending => "pending",
        AccountFilter::Active => "active",
        AccountFilter::Disabled => "disabled",
    });
    let is_admin = role.map(|role| role == crate::admin_inputs::Role::Admin);
    let pattern = q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| {
            let literal = q
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            format!("%{literal}%")
        });
    let total = sqlx::query_scalar(&format!("SELECT count(*) FROM accounts WHERE {FILTER}"))
        .bind(status)
        .bind(pattern.as_deref())
        .bind(is_admin)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage_error)?;
    let rows = sqlx::query(&format!(
        "WITH page AS MATERIALIZED (SELECT id,{VIEW_COLUMNS} FROM accounts WHERE {FILTER}
         AND ($4::timestamptz IS NULL OR created_at < $4 OR (created_at = $4 AND public_id > $5))
         ORDER BY created_at DESC, public_id ASC LIMIT $6)
         SELECT page.*,coalesce(bindings.items,'[]'::jsonb) AS active_bindings
         FROM page LEFT JOIN LATERAL (
            SELECT jsonb_agg(jsonb_build_object('scholar_id',s.public_id,'scholar_name',s.name,
                'publication_status',s.publication_status,'bound_at',b.created_at) ORDER BY b.created_at,b.id) AS items
            FROM ownership_bindings b JOIN scholars s ON s.id=b.scholar_id
            WHERE b.account_id=page.id AND b.status='active'
         ) bindings ON true ORDER BY account_created_at DESC, account_public_id ASC"
    ))
    .bind(status)
    .bind(pattern.as_deref()).bind(is_admin)
    .bind(cursor.map(|c| c.created_at))
    .bind(cursor.map(|c| c.id.0))
    .bind(i64::from(page_size) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(storage_error)?;
    let more = rows.len() > usize::from(page_size);
    let items = rows
        .iter()
        .take(usize::from(page_size))
        .map(|row| {
            use sqlx::Row;
            let mut view = AccountView::from_row(row, Some(actor.account_public_id))?;
            view.active_bindings =
                Some(row.try_get::<sqlx::types::Json<_>, _>("active_bindings")?.0);
            Ok(view)
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(storage_error)?;
    let next_cursor = items.last().filter(|_| more).map(|last| {
        AccountCursor {
            created_at: last.created_at,
            id: last.id,
        }
        .encode()
    });
    tx.commit().await.map_err(storage_error)?;
    Ok(AccountPage {
        items,
        next_cursor,
        page_size,
        total,
    })
}
