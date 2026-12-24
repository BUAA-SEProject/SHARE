use super::{candidates::Cluster, dismiss::Decision};
use crate::scholar_tx::*;
use serde_json::{Value, json};
use share_core::AppError;
use share_domain::outbox_events::{PRIORITY_NORMAL, PRIORITY_VISIBILITY_TIGHTEN, event_type};
use share_storage::PgTx;
use uuid::Uuid;

pub(super) async fn link(
    tx: &mut PgTx<'_>,
    g: &Cluster,
    winner: Option<Uuid>,
    decision: Option<&Decision<'_>>,
) -> Result<usize> {
    let org: i64 =
        sqlx::query_scalar("SELECT id FROM organizations WHERE public_id=$1 AND status='active'")
            .bind(g.organization_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
    // 重新读取整组，避免将模型使用的至多 50 个样本误作写入范围。
    let rows:Vec<(Uuid,i64)>=sqlx::query_as(
        "SELECT c.public_id,a.id FROM contributions c JOIN achievements a ON a.id=c.achievement_id
        WHERE c.raw_name=$1 AND c.status='unresolved' AND c.scholar_id IS NULL
          AND a.data_scope='real' AND a.publication_status='published' AND a.type IN ('patent','project','award')
          AND (c.affiliation_org_id=$2 OR EXISTS (SELECT FROM achievement_organizations ao
              WHERE ao.achievement_id=c.achievement_id AND ao.organization_id=$2))
        ORDER BY a.id,c.id FOR UPDATE OF a,c")
        .bind(&g.raw_name).bind(org).fetch_all(&mut **tx).await.map_err(db)?;
    if rows.is_empty() {
        return Ok(0);
    }
    let normalized = normalize_name(&g.raw_name);
    let existing = if let Some(id) = winner {
        let row:Option<(i64,i64)>=sqlx::query_as(
            "SELECT s.id,s.version FROM scholars s WHERE s.public_id=$1 AND s.data_scope='real'
             AND s.publication_status='published' AND NOT EXISTS(
                SELECT FROM disambiguation_exclusions e WHERE e.pair_kind='contribution_link'
                AND e.primary_scholar_id=s.id AND e.organization_id=$2 AND lower(btrim(e.raw_name))=lower(btrim($3)))
             FOR UPDATE")
            .bind(id).bind(org).bind(&g.raw_name).fetch_optional(&mut **tx).await.map_err(db)?;
        let Some((key, version)) = row else {
            return Ok(0);
        };
        Some((key, id, version))
    } else {
        let exists:bool=sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM scholars s JOIN contributions c ON c.scholar_id=s.id
             LEFT JOIN achievement_organizations ao ON ao.achievement_id=c.achievement_id AND c.affiliation_org_id IS NULL
             WHERE s.normalized_name=$1 AND s.data_scope='real' AND s.publication_status='published'
             AND c.status='confirmed' AND COALESCE(c.affiliation_org_id,ao.organization_id)=$2)")
            .bind(&normalized).bind(org).fetch_one(&mut **tx).await.map_err(db)?;
        if exists {
            return Ok(0);
        }
        None
    };
    let Some(decision) = decision else {
        return Ok(rows.len());
    };
    let (key, id, before, op) = if let Some((key, id, version)) = existing {
        update_linked_scholars(tx, &[id], Some(id), true, &g.raw_name).await?;
        (key, id, version, "ai_auto_link_contributions")
    } else {
        let (key,id):(i64,Uuid)=sqlx::query_as(
            "INSERT INTO scholars(name,normalized_name,data_scope,publication_status) VALUES($1,$2,'real','published') RETURNING id,public_id")
            .bind(&g.raw_name).bind(&normalized).fetch_one(&mut **tx).await.map_err(db)?;
        (key, id, 0, "ai_create_patent_scholar")
    };
    let (ids, works): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    sqlx::query("UPDATE contributions SET scholar_id=$1,status='confirmed',affiliation_org_id=COALESCE(affiliation_org_id,$2),
        version=version+1,updated_at=now() WHERE public_id=ANY($3) AND status='unresolved' AND scholar_id IS NULL")
        .bind(key).bind(org).bind(&ids).execute(&mut **tx).await.map_err(db)?;
    close_link_reviews(tx, &ids, decision.actor, decision.reason).await?;
    let changed: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE achievements SET version=version+1,updated_at=now()
        WHERE id=ANY($1) RETURNING public_id",
    )
    .bind(works)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    emit(tx, Target::Scholar, id, PRIORITY_NORMAL, false).await?;
    for work in changed {
        emit(tx, Target::Achievement, work, PRIORITY_NORMAL, false).await?;
    }
    decision
        .audit(
            tx,
            op,
            id,
            Some((before, before + 1)),
            json!({"organization_id":g.organization_id,
        "raw_name":g.raw_name,"contribution_ids":ids}),
        )
        .await?;
    Ok(ids.len())
}

pub(super) async fn merge(
    tx: &mut PgTx<'_>,
    a: (Uuid, i64),
    b: (Uuid, i64),
    decision: Option<&Decision<'_>>,
) -> Result<bool> {
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(s) || jsonb_build_object('owner',b.account_id) FROM scholars s
         LEFT JOIN ownership_bindings b ON b.scholar_id=s.id AND b.status='active'
         WHERE s.data_scope='real' AND s.publication_status='published'
         AND ((s.public_id=$1 AND s.version=$2) OR (s.public_id=$3 AND s.version=$4))
         ORDER BY s.id FOR UPDATE OF s",
    )
    .bind(a.0)
    .bind(a.1)
    .bind(b.0)
    .bind(b.1)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    if rows.len() != 2
        || rows[0]["name"] != rows[1]["name"]
        || rows[0]["biography"] != rows[1]["biography"]
        || (!rows[0]["orcid"].is_null()
            && !rows[1]["orcid"].is_null()
            && rows[0]["orcid"] != rows[1]["orcid"])
    {
        return Ok(false);
    }
    let keys = [
        rows[0]["id"].as_i64().ok_or_else(conflict)?,
        rows[1]["id"].as_i64().ok_or_else(conflict)?,
    ];
    let excluded: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM disambiguation_exclusions WHERE pair_kind='scholar_merge'
        AND secondary_scholar_id IS NOT NULL AND least(primary_scholar_id,secondary_scholar_id)=$1
        AND greatest(primary_scholar_id,secondary_scholar_id)=$2)",
    )
    .bind(keys[0])
    .bind(keys[1])
    .fetch_one(&mut **tx)
    .await
    .map_err(db)?;
    if excluded {
        return Ok(false);
    }
    // 有认领绑定时保留已认领门户，双绑定和未决争议由治理模块拒绝。
    if decision.is_some_and(|d| rows.iter().any(|r| r["owner"].as_i64() == Some(d.actor))) {
        return Ok(false);
    }
    let (a, b) = if rows
        .iter()
        .any(|r| r["public_id"] == json!(b.0) && !r["owner"].is_null())
    {
        (b, a)
    } else {
        (a, b)
    };
    let i = usize::from(rows[0]["public_id"] != json!(a.0));
    let mut row = rows[i].clone();
    let kept = keys[i];
    if let Err(e) = check_ownership(tx, &keys, kept).await {
        return match e {
            AppError::Conflict { .. } => Ok(false),
            _ => Err(e),
        };
    }
    if aliases(row["name"].as_str().ok_or_else(conflict)?, &rows).len() > 20 {
        return Ok(false);
    }
    let Some(decision) = decision else {
        return Ok(true);
    };
    if row["orcid"].is_null() {
        row["orcid"] = rows[1 - i]["orcid"].clone();
    }
    merge_people(tx, &mut row, kept, &keys, &rows).await?;
    combine_contributions(tx, Target::Scholar, kept, &keys).await?;
    persist_scholar(tx, a.0, &row).await?;
    let payload = json!({"survivor_id":a.0,"absorbed_ids":[b.0]});
    publish_change(
        tx,
        Target::Scholar,
        a.0,
        a.1 + 1,
        event_type::SCHOLAR_MERGED,
        PRIORITY_VISIBILITY_TIGHTEN,
        payload.clone(),
    )
    .await?;
    decision
        .audit(tx, "merge_scholars", a.0, Some((a.1, a.1 + 1)), payload)
        .await?;
    Ok(true)
}
