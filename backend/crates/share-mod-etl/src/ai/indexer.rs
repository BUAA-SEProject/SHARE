//! 采集和回填都在学者行锁内刷新派生索引。回填只补缺，不接管采集租约。
use super::name_key::{NameKeyKind, parse_name};
use crate::scholar_tx::{Result, db};
use share_storage::PgTx;
use sqlx::PgPool;
use std::collections::BTreeMap;

#[derive(Debug, Default, serde::Serialize)]
pub struct BackfillSummary {
    pub scholars: usize,
    pub contributions: usize,
    pub buckets: u64,
}

pub async fn enqueue_dirty_bucket(
    tx: &mut PgTx<'_>,
    org_id: Option<i64>,
    name_key: &str,
    reason: &str,
) -> sqlx::Result<()> {
    queue(tx, &[(org_id, name_key.to_owned())], reason, true).await?;
    Ok(())
}

// 成果单位只限定待定署名的检索范围，不参与学者成员资格计算。
pub(super) const CREDIT_ORGS:&str="ARRAY(SELECT org FROM (
 SELECT c.affiliation_org_id org
 UNION SELECT value::bigint FROM jsonb_array_elements_text(c.evidence->0->'org_ids')
 UNION SELECT o.organization_id FROM achievement_organizations o WHERE o.achievement_id=c.achievement_id
 AND ((a.type='patent' AND o.role_code='applicant') OR (a.type IN ('award','project') AND c.affiliation_org_id IS NULL))
 ) scope WHERE org IS NOT NULL ORDER BY org)";

async fn queue(
    tx: &mut PgTx<'_>,
    rows: &[(Option<i64>, String)],
    reason: &str,
    live: bool,
) -> sqlx::Result<u64> {
    if rows.is_empty() {
        return Ok(0);
    }
    let (orgs, names): (Vec<_>, Vec<_>) = rows.iter().cloned().unzip();
    let action = if live {
        "DO UPDATE SET evidence_version=governance_dirty_buckets.evidence_version+1,
 priority_tier=excluded.priority_tier,reason=excluded.reason,updated_at=now()"
    } else {
        "DO NOTHING"
    };
    Ok(sqlx::query(&format!("WITH input AS (SELECT DISTINCT * FROM unnest($1::bigint[],$2::text[]) i(org,k))
 INSERT INTO governance_dirty_buckets(organization_id,name_key,reason,priority_tier)
 SELECT i.org,i.k,$3,CASE WHEN i.k LIKE 'initial:%' THEN 3 WHEN count(m.scholar_id)<=1 THEN 0
 WHEN count(m.scholar_id)<=10 THEN 1 ELSE 2 END FROM input i
 LEFT JOIN scholar_name_keys n ON n.name_key=i.k LEFT JOIN scholar_org_memberships m ON m.scholar_id=n.scholar_id AND m.organization_id=i.org
 GROUP BY i.org,i.k ORDER BY 1,2 ON CONFLICT ((coalesce(organization_id,0)),name_key) {action}"))
 .bind(orgs).bind(names).bind(reason).execute(&mut **tx).await?.rows_affected())
}

fn key(name: &str) -> (String, &'static str) {
    let parsed = parse_name(name);
    (
        parsed.canonical_key,
        match parsed.kind {
            NameKeyKind::Canonical => "canonical",
            NameKeyKind::Initial => "initial",
        },
    )
}

pub(super) async fn refresh(tx: &mut PgTx<'_>, ids: &[i64]) -> sqlx::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows:Vec<(i64,String,Vec<String>,String)>=sqlx::query_as("SELECT id,name,aliases,publication_status FROM scholars WHERE id=ANY($1) ORDER BY id FOR NO KEY UPDATE")
        .bind(ids).fetch_all(&mut **tx).await?;
    let mut entries = BTreeMap::new();
    for (id, name, aliases, status) in rows {
        if !matches!(status.as_str(), "candidate" | "published") {
            continue;
        }
        for (n, source) in
            std::iter::once((name, "source")).chain(aliases.into_iter().map(|a| (a, "human")))
        {
            let (k, kind) = key(&n);
            entries.entry((id, k, kind)).or_insert(source.to_owned());
        }
    }
    let bylines:Vec<(i64,String,String)>=sqlx::query_as("SELECT DISTINCT c.scholar_id,c.raw_name,c.decision_source
      FROM contributions c JOIN scholars s ON s.id=c.scholar_id WHERE c.scholar_id=ANY($1) AND c.status='confirmed'
      AND s.publication_status IN ('candidate','published') ORDER BY 3")
        .bind(ids).fetch_all(&mut **tx).await?;
    for (id, name, source) in bylines {
        let (k, kind) = key(&name);
        entries.entry((id, k, kind)).or_insert(source);
    }
    let mut people = vec![];
    let mut names = vec![];
    let mut kinds = vec![];
    let mut sources = vec![];
    for ((id, name, kind), source) in entries {
        people.push(id);
        names.push(name);
        kinds.push(kind);
        sources.push(source);
    }
    sqlx::query("WITH wanted AS MATERIALIZED (SELECT * FROM unnest($2::bigint[],$3::text[],$4::text[],$5::text[]) w(scholar_id,name_key,key_kind,source_kind)),
        removed AS (DELETE FROM scholar_name_keys k WHERE scholar_id=ANY($1) AND NOT EXISTS
        (SELECT FROM wanted w WHERE (w.scholar_id,w.name_key,w.key_kind)=(k.scholar_id,k.name_key,k.key_kind)))
        INSERT INTO scholar_name_keys(scholar_id,name_key,key_kind,source_kind) SELECT * FROM wanted
        ON CONFLICT(scholar_id,name_key,key_kind) DO UPDATE SET source_kind=excluded.source_kind,updated_at=now()
        WHERE scholar_name_keys.source_kind<>excluded.source_kind")
        .bind(ids).bind(people).bind(names).bind(kinds).bind(sources).execute(&mut **tx).await?;
    sqlx::query("WITH RECURSIVE base AS (
        SELECT c.scholar_id,c.achievement_id,f.org,true AS direct
        FROM contributions c JOIN scholars s ON s.id=c.scholar_id
        CROSS JOIN LATERAL (SELECT c.affiliation_org_id org UNION ALL
          SELECT value::bigint FROM jsonb_array_elements_text(c.evidence->0->'org_ids')) f
        WHERE c.scholar_id=ANY($1) AND c.status='confirmed' AND s.publication_status IN ('published','candidate')
    ), tree AS (SELECT * FROM base WHERE org IS NOT NULL UNION
        SELECT t.scholar_id,t.achievement_id,r.parent_org_id,false FROM tree t JOIN organization_relations r ON r.child_org_id=t.org
    ), wanted AS MATERIALIZED (
        SELECT org,scholar_id,CASE WHEN bool_or(direct) THEN 'direct' ELSE 'parent_relation' END kind,
            count(DISTINCT achievement_id)::int n FROM tree GROUP BY org,scholar_id
    ), removed AS (DELETE FROM scholar_org_memberships m WHERE scholar_id=ANY($1)
        AND NOT EXISTS(SELECT FROM wanted w WHERE w.org=m.organization_id AND w.scholar_id=m.scholar_id))
    INSERT INTO scholar_org_memberships(organization_id,scholar_id,source_kind,work_count) SELECT * FROM wanted
    ON CONFLICT(organization_id,scholar_id) DO UPDATE SET source_kind=excluded.source_kind,work_count=excluded.work_count,updated_at=now()
    WHERE (scholar_org_memberships.source_kind,scholar_org_memberships.work_count)<>(excluded.source_kind,excluded.work_count)")
        .bind(ids).execute(&mut **tx).await?;
    Ok(())
}

pub(crate) async fn changed_people(tx: &mut PgTx<'_>, ids: &[i64]) -> sqlx::Result<()> {
    refresh(tx, ids).await?;
    if ids.is_empty() {
        return Ok(());
    }
    // 联合申请由最小机构处理。任一申请校的候选变化都要唤醒该机构。
    let rows=sqlx::query_as(&format!("WITH local AS MATERIALIZED (
 SELECT DISTINCT m.organization_id org,k.name_key k FROM scholar_name_keys k JOIN scholar_org_memberships m USING(scholar_id)
 WHERE k.scholar_id=ANY($1))
 SELECT org,k FROM local UNION
 SELECT ({CREDIT_ORGS})[1],l.k FROM local l JOIN contributions c ON c.canonical_name_key=l.k
 JOIN achievements a ON a.id=c.achievement_id
 WHERE c.status='unresolved' AND c.scholar_id IS NULL AND l.org=ANY(({CREDIT_ORGS})::bigint[])"))
 .bind(ids).fetch_all(&mut **tx).await?;
    queue(tx, &rows, "scholar", true).await?;
    Ok(())
}

async fn index_credits(
    tx: &mut PgTx<'_>,
    credits: Vec<(i64, String)>,
    live: bool,
) -> sqlx::Result<u64> {
    let (ids, keys): (Vec<_>, Vec<_>) = credits
        .into_iter()
        .map(|(id, name)| (id, key(&name).0))
        .unzip();
    if ids.is_empty() {
        return Ok(0);
    }
    sqlx::query("UPDATE contributions c SET canonical_name_key=i.k FROM unnest($1::bigint[],$2::text[]) i(id,k)
 WHERE c.id=i.id AND c.canonical_name_key IS DISTINCT FROM i.k AND c.status='unresolved' AND c.scholar_id IS NULL")
 .bind(&ids).bind(keys).execute(&mut **tx).await?;
    let rows=sqlx::query_as(&format!("SELECT DISTINCT ({CREDIT_ORGS})[1],c.canonical_name_key
 FROM contributions c JOIN achievements a ON a.id=c.achievement_id
 WHERE c.id=ANY($1) AND c.status='unresolved' AND c.scholar_id IS NULL AND a.publication_status IN ('published','pending_review')"))
 .bind(ids).fetch_all(&mut **tx).await?;
    queue(tx, &rows, "contribution", live).await
}

pub(crate) async fn wake_works(tx: &mut PgTx<'_>, works: &[i64]) -> sqlx::Result<Vec<i64>> {
    let people:Vec<i64>=sqlx::query_scalar("SELECT DISTINCT scholar_id FROM contributions WHERE achievement_id=ANY($1) AND status='confirmed'")
 .bind(works).fetch_all(&mut **tx).await?;
    changed_people(tx, &people).await?;
    let credits=sqlx::query_as("SELECT id,raw_name FROM contributions WHERE achievement_id=ANY($1) AND status='unresolved' AND scholar_id IS NULL")
 .bind(works).fetch_all(&mut **tx).await?;
    index_credits(tx, credits, true).await?;
    Ok(people)
}

pub async fn backfill_governance_index(pool: &PgPool) -> Result<BackfillSummary> {
    let mut summary = BackfillSummary::default();
    let mut cursor = 0i64;
    loop {
        let mut tx = pool.begin().await.map_err(db)?;
        let ids: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM scholars WHERE id>$1 ORDER BY id LIMIT 512")
                .bind(cursor)
                .fetch_all(&mut *tx)
                .await
                .map_err(db)?;
        let Some(&last) = ids.last() else { break };
        cursor = last;
        refresh(&mut tx, &ids).await.map_err(db)?;
        tx.commit().await.map_err(db)?;
        summary.scholars += ids.len();
    }
    let mut tx = pool.begin().await.map_err(db)?;
    let rows = sqlx::query_as(
        "SELECT m.organization_id,k.name_key FROM scholar_name_keys k
 JOIN scholar_org_memberships m USING(scholar_id) GROUP BY m.organization_id,k.name_key
 HAVING count(*)>=2 OR k.name_key LIKE 'initial:%'",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    summary.buckets = queue(&mut tx, &rows, "scholar", false).await.map_err(db)?;
    tx.commit().await.map_err(db)?;
    cursor = 0;
    loop {
        let mut tx = pool.begin().await.map_err(db)?;
        let credits:Vec<(i64,String)>=sqlx::query_as("SELECT id,raw_name FROM contributions WHERE id>$1 AND status='unresolved' AND scholar_id IS NULL ORDER BY id LIMIT 4096")
 .bind(cursor).fetch_all(&mut *tx).await.map_err(db)?;
        let Some(last) = credits.last() else { break };
        cursor = last.0;
        summary.contributions += credits.len();
        summary.buckets += index_credits(&mut tx, credits, false).await.map_err(db)?;
        tx.commit().await.map_err(db)?;
    }
    Ok(summary)
}
