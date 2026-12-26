//! 采集和回填都在学者行锁内刷新派生索引。回填只补缺，不接管采集租约。
use super::name_key::{NameKeyKind, indexable_name_key, parse_name};
use crate::scholar_tx::{Result, db};
use share_storage::PgTx;
use sqlx::PgPool;
use std::collections::{BTreeMap, HashMap, HashSet};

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
pub const CREDIT_ORGS:&str="ARRAY(SELECT org FROM (
 SELECT c.affiliation_org_id org
 UNION SELECT value::bigint FROM jsonb_array_elements_text(c.evidence->0->'org_ids')
 UNION SELECT o.organization_id FROM achievement_organizations o
 WHERE (a.type='patent' OR (a.type IN ('award','project') AND c.affiliation_org_id IS NULL))
 AND o.achievement_id=c.achievement_id
 AND ((a.type='patent' AND o.role_code='applicant') OR (a.type IN ('award','project') AND c.affiliation_org_id IS NULL))
 ) scope WHERE org IS NOT NULL ORDER BY org)";

fn queue_sql(live: bool) -> String {
    let action = if live {
        "DO UPDATE SET evidence_version=governance_dirty_buckets.evidence_version+1,
 priority_tier=excluded.priority_tier,reason=excluded.reason,updated_at=now()"
    } else {
        "DO NOTHING"
    };
    format!(
        "WITH input AS (SELECT DISTINCT * FROM unnest($1::bigint[],$2::text[]) i(org,k))
 INSERT INTO governance_dirty_buckets(organization_id,name_key,reason,priority_tier)
 SELECT i.org,i.k,$3,CASE WHEN i.org IS NULL THEN 4 WHEN i.k LIKE 'initial:%' THEN 3 WHEN count(m.scholar_id)<=1 THEN 0
 WHEN count(m.scholar_id)<=10 THEN 1 ELSE 2 END FROM input i
 LEFT JOIN scholar_name_keys n ON n.name_key=i.k LEFT JOIN scholar_org_memberships m ON m.scholar_id=n.scholar_id AND m.organization_id=i.org
 GROUP BY i.org,i.k ORDER BY coalesce(i.org,0),i.k ON CONFLICT ((coalesce(organization_id,0)),name_key) {action}"
    )
}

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
    Ok(sqlx::query(&queue_sql(live))
        .bind(orgs)
        .bind(names)
        .bind(reason)
        .execute(&mut **tx)
        .await?
        .rows_affected())
}

pub(crate) async fn enqueue_many_pool(
    pool: &PgPool,
    rows: &[(Option<i64>, String)],
    reason: &str,
) -> sqlx::Result<u64> {
    if rows.is_empty() {
        return Ok(0);
    }
    let (orgs, names): (Vec<_>, Vec<_>) = rows.iter().cloned().unzip();
    Ok(sqlx::query(&queue_sql(true))
        .bind(orgs)
        .bind(names)
        .bind(reason)
        .execute(pool)
        .await?
        .rows_affected())
}

pub(crate) async fn enqueue_many_conn(
    conn: &mut sqlx::PgConnection,
    rows: &[(Option<i64>, String)],
    reason: &str,
) -> sqlx::Result<u64> {
    if rows.is_empty() {
        return Ok(0);
    }
    let (orgs, names): (Vec<_>, Vec<_>) = rows.iter().cloned().unzip();
    Ok(sqlx::query(&queue_sql(true))
        .bind(orgs)
        .bind(names)
        .bind(reason)
        .execute(&mut *conn)
        .await?
        .rows_affected())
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

pub(crate) async fn refresh(tx: &mut PgTx<'_>, ids: &[i64]) -> sqlx::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows:Vec<(i64,String,Vec<String>,String)>=sqlx::query_as("SELECT id,name,aliases,publication_status FROM scholars WHERE id=ANY($1) ORDER BY id FOR NO KEY UPDATE")
        .bind(ids).fetch_all(&mut **tx).await?;
    let mut entries = BTreeMap::new();
    let mut primary_names = HashMap::with_capacity(rows.len());
    for (id, name, aliases, status) in rows {
        if !matches!(status.as_str(), "candidate" | "published") {
            continue;
        }
        if let Some((k, kind)) = indexable_name_key(&name, &name) {
            entries.entry((id, k, kind)).or_insert_with(|| "source".to_owned());
        }
        for alias in aliases {
            if let Some((k, kind)) = indexable_name_key(&name, &alias) {
                entries.entry((id, k, kind)).or_insert_with(|| "human".to_owned());
            }
        }
        primary_names.insert(id, name);
    }
    let bylines:Vec<(i64,String,String)>=sqlx::query_as("SELECT DISTINCT c.scholar_id,c.raw_name,c.decision_source
      FROM contributions c JOIN scholars s ON s.id=c.scholar_id WHERE c.scholar_id=ANY($1) AND c.status='confirmed'
      AND s.publication_status IN ('candidate','published') ORDER BY 3")
        .bind(ids).fetch_all(&mut **tx).await?;
    for (id, raw_name, source) in bylines {
        let Some(primary) = primary_names.get(&id) else {
            continue;
        };
        if let Some((k, kind)) = indexable_name_key(primary, &raw_name) {
            entries.entry((id, k, kind)).or_insert(source);
        }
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

async fn snapshot_scholar_pairs(
    tx: &mut PgTx<'_>,
    ids: &[i64],
) -> sqlx::Result<Vec<(i64, i64, String)>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    sqlx::query_as(
        "SELECT DISTINCT k.scholar_id, m.organization_id, k.name_key
         FROM scholar_name_keys k
         JOIN scholar_org_memberships m USING(scholar_id)
         WHERE k.scholar_id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
}

async fn collect_buckets_for_candidates(
    tx: &mut PgTx<'_>,
    candidates: &[(i64, i64, String)],
) -> sqlx::Result<Vec<(Option<i64>, String)>> {
    if candidates.is_empty() {
        return Ok(vec![]);
    }
    let mut sids = Vec::with_capacity(candidates.len());
    let mut orgs = Vec::with_capacity(candidates.len());
    let mut keys = Vec::with_capacity(candidates.len());
    for (sid, org, k) in candidates {
        sids.push(*sid);
        orgs.push(*org);
        keys.push(k.as_str());
    }
    // 仅入队真实有活干的桶，并全程走索引（避免相关子查询 LIKE 退化全表扫）：
    // ① 同校存在 >=2 活跃学者（纯缩写键拆分为精确键与 varchar_pattern_ops 范围扫描两段 EXISTS）；
    // ② 全名学者到达时反向检查同校是否已有匹配的纯缩写学者或待归属缩写署名（消除到达顺序盲区且不产生空 P3 噪音）；
    // ③ 存在同键待归属署名且其机构（含子机构/联合申请校）命中该学者机构。
    sqlx::query_as(&format!(
        "WITH RECURSIVE local AS MATERIALIZED (
 SELECT DISTINCT scholar_id, org, k FROM unnest($1::bigint[],$2::bigint[],$3::text[]) t(scholar_id, org, k)),
 org_scope(root_org,org) AS (
 SELECT DISTINCT org,org FROM local
 UNION SELECT s.root_org,r.child_org_id FROM org_scope s JOIN organization_relations r ON r.parent_org_id=s.org),
 multi_scholars AS (
 SELECT DISTINCT l.org,l.k FROM local l WHERE (
  l.k LIKE 'initial:%' AND (
   EXISTS(
    SELECT 1 FROM scholar_name_keys k2
    JOIN scholar_org_memberships m2 ON m2.scholar_id=k2.scholar_id AND m2.organization_id=l.org
    WHERE k2.scholar_id<>l.scholar_id AND k2.name_key=l.k AND k2.key_kind IN ('canonical','initial'))
   OR (
    length(substring(l.k from 9))>=3 AND EXISTS(
     SELECT 1 FROM scholar_name_keys k2
     JOIN scholar_org_memberships m2 ON m2.scholar_id=k2.scholar_id AND m2.organization_id=l.org
     WHERE k2.scholar_id<>l.scholar_id
      AND k2.key_kind='canonical'
      AND k2.name_key ~>=~ ('full:'||substring(l.k from 9))
      AND k2.name_key ~<~ ('full:'||left(substring(l.k from 9),length(substring(l.k from 9))-1)||chr(ascii(right(l.k,1))+1))))))
  OR (
   l.k NOT LIKE 'initial:%' AND (
    SELECT count(DISTINCT k2.scholar_id) FROM scholar_name_keys k2
    JOIN scholar_org_memberships m2 ON m2.scholar_id=k2.scholar_id AND m2.organization_id=l.org
    WHERE k2.name_key=l.k AND k2.key_kind IN ('canonical','initial'))>=2)),
 full_initials AS MATERIALIZED (
 SELECT DISTINCT l.scholar_id, l.org,
  'initial:'||split_part(substring(l.k from 6),'|',1)||'|'||left(split_part(substring(l.k from 6),'|',2),1) AS init_k
 FROM local l
 WHERE l.k LIKE 'full:%|%' AND length(split_part(substring(l.k from 6),'|',2))>=1),
 matched_initial_scholars AS (
 SELECT DISTINCT fi.org, fi.init_k AS k FROM full_initials fi
 WHERE EXISTS(
  SELECT 1 FROM scholar_name_keys k2
  JOIN scholar_org_memberships m2 ON m2.scholar_id=k2.scholar_id AND m2.organization_id=fi.org
  WHERE k2.scholar_id<>fi.scholar_id AND k2.name_key=fi.init_k AND k2.key_kind='initial')),
 matched_credits AS (
 SELECT DISTINCT co.orgs[1] org,c.canonical_name_key k FROM (
  SELECT DISTINCT org,k FROM local
  UNION
  SELECT DISTINCT org,init_k FROM full_initials
 ) l
 JOIN contributions c ON c.canonical_name_key=l.k
 JOIN achievements a ON a.id=c.achievement_id
 CROSS JOIN LATERAL (SELECT ({CREDIT_ORGS})::bigint[] orgs) co
 WHERE c.status='unresolved' AND c.scholar_id IS NULL AND a.publication_status IN ('published','pending_review')
  AND EXISTS(SELECT 1 FROM org_scope os WHERE os.root_org=l.org AND os.org=ANY(co.orgs)))
 SELECT org,k FROM multi_scholars
 UNION SELECT org,k FROM matched_initial_scholars
 UNION SELECT org,k FROM matched_credits"
    ))
    .bind(&sids)
    .bind(&orgs)
    .bind(&keys)
    .fetch_all(&mut **tx)
    .await
}

async fn collect_scholar_buckets(
    tx: &mut PgTx<'_>,
    ids: &[i64],
) -> sqlx::Result<Vec<(Option<i64>, String)>> {
    let pairs = snapshot_scholar_pairs(tx, ids).await?;
    collect_buckets_for_candidates(tx, &pairs).await
}

pub(crate) async fn refresh_people_and_collect(
    tx: &mut PgTx<'_>,
    ids: &[i64],
) -> sqlx::Result<Vec<(Option<i64>, String)>> {
    refresh(tx, ids).await?;
    collect_scholar_buckets(tx, ids).await
}

/// 增量差集刷新与唤醒（供 AI 治理提交路径使用）：
/// 仅针对本次合并/归属后按学者新增的 `(scholar_id, org, name_key)` 差集检查入队，
/// 彻底避免跨校学者每次合并/归属都把无关外校已处理的历史桶全部重新炸回队列。
pub(crate) async fn refresh_people_and_collect_delta(
    tx: &mut PgTx<'_>,
    ids: &[i64],
) -> sqlx::Result<Vec<(Option<i64>, String)>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let before: HashSet<(i64, i64, String)> = snapshot_scholar_pairs(tx, ids)
        .await?
        .into_iter()
        .collect();
    refresh(tx, ids).await?;
    let delta: Vec<(i64, i64, String)> = snapshot_scholar_pairs(tx, ids)
        .await?
        .into_iter()
        .filter(|entry| !before.contains(entry))
        .collect();
    collect_buckets_for_candidates(tx, &delta).await
}

pub(crate) async fn changed_people(tx: &mut PgTx<'_>, ids: &[i64]) -> sqlx::Result<()> {
    let rows = refresh_people_and_collect(tx, ids).await?;
    queue(tx, &rows, "scholar", true).await?;
    Ok(())
}

async fn index_credits_collect(
    tx: &mut PgTx<'_>,
    credits: Vec<(i64, String)>,
) -> sqlx::Result<Vec<(Option<i64>, String)>> {
    let (ids, keys): (Vec<_>, Vec<_>) = credits
        .into_iter()
        .map(|(id, name)| (id, key(&name).0))
        .unzip();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    sqlx::query("UPDATE contributions c SET canonical_name_key=i.k FROM unnest($1::bigint[],$2::text[]) i(id,k)
 WHERE c.id=i.id AND c.canonical_name_key IS DISTINCT FROM i.k AND c.status='unresolved' AND c.scholar_id IS NULL")
 .bind(&ids).bind(keys).execute(&mut **tx).await?;
    // 入队门禁：拆分为精确键 EXISTS 与首字母前缀 EXISTS，彻底消除 scholar_name_keys 全表扫描。
    sqlx::query_as(&format!(
        "WITH RECURSIVE pending AS MATERIALIZED (
 SELECT c.id,c.canonical_name_key k,c.source_author_key,c.evidence,a.data_scope,({CREDIT_ORGS})::bigint[] orgs
 FROM contributions c JOIN achievements a ON a.id=c.achievement_id
 WHERE c.id=ANY($1) AND c.status='unresolved' AND c.scholar_id IS NULL AND a.publication_status IN ('published','pending_review')),
 credit_orgs(cid,org) AS (
 SELECT p.id,unnest(p.orgs) FROM pending p
 UNION SELECT co.cid,r.parent_org_id FROM credit_orgs co JOIN organization_relations r ON r.child_org_id=co.org)
 SELECT DISTINCT p.orgs[1],p.k FROM pending p
 WHERE (p.source_author_key IS NOT NULL AND EXISTS(
   SELECT 1 FROM scholar_source_mappings sm WHERE sm.external_author_key=p.source_author_key))
  OR (p.evidence->0->>'orcid_verified'='true' AND p.evidence->0->>'orcid' IS NOT NULL AND EXISTS(
   SELECT 1 FROM scholars s WHERE s.data_scope=p.data_scope AND s.orcid=p.evidence->0->>'orcid'
    AND s.publication_status IN ('published','candidate')))
  OR (cardinality(p.orgs)>0 AND EXISTS(
   SELECT 1 FROM credit_orgs co
   JOIN scholar_name_keys k ON k.name_key=p.k AND k.key_kind IN ('canonical','initial')
   JOIN scholar_org_memberships m ON m.organization_id=co.org AND m.scholar_id=k.scholar_id
   WHERE co.cid=p.id))
  OR (cardinality(p.orgs)>0 AND p.k LIKE 'initial:%' AND EXISTS(
   SELECT 1 FROM credit_orgs co
   JOIN scholar_name_keys k ON k.name_key LIKE 'full:'||substring(p.k from 9)||'%' AND k.key_kind IN ('canonical','initial')
   JOIN scholar_org_memberships m ON m.organization_id=co.org AND m.scholar_id=k.scholar_id
   WHERE co.cid=p.id))"
    ))
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
}

async fn index_credits(
    tx: &mut PgTx<'_>,
    credits: Vec<(i64, String)>,
    live: bool,
) -> sqlx::Result<u64> {
    let rows = index_credits_collect(tx, credits).await?;
    queue(tx, &rows, "contribution", live).await
}

pub(crate) async fn index_work_credits_and_collect(
    tx: &mut PgTx<'_>,
    works: &[i64],
) -> sqlx::Result<Vec<(Option<i64>, String)>> {
    if works.is_empty() {
        return Ok(vec![]);
    }
    let credits = sqlx::query_as(
        "SELECT id,raw_name FROM contributions WHERE achievement_id=ANY($1) AND status='unresolved' AND scholar_id IS NULL",
    )
    .bind(works)
    .fetch_all(&mut **tx)
    .await?;
    index_credits_collect(tx, credits).await
}

/// 仅刷新本次发生归属变更的学者自身及同成果未归属署名，不锁定无关已确认合著者（消除学者行锁死锁）。
pub(crate) async fn wake_linked_work(
    tx: &mut PgTx<'_>,
    scholar_id: i64,
    works: &[i64],
) -> sqlx::Result<()> {
    changed_people(tx, &[scholar_id]).await?;
    let rows = index_work_credits_and_collect(tx, works).await?;
    queue(tx, &rows, "contribution", true).await?;
    Ok(())
}

pub(crate) async fn wake_works_collect(
    tx: &mut PgTx<'_>,
    works: &[i64],
) -> sqlx::Result<(Vec<i64>, Vec<(Option<i64>, String)>, &'static str)> {
    let people: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT scholar_id FROM contributions WHERE achievement_id=ANY($1) AND status='confirmed'",
    )
    .bind(works)
    .fetch_all(&mut **tx)
    .await?;
    let before: HashSet<(i64, i64, String)> = snapshot_scholar_pairs(tx, &people)
        .await?
        .into_iter()
        .collect();
    refresh(tx, &people).await?;
    let work_orgs: HashSet<(i64, i64)> = if people.is_empty() {
        HashSet::new()
    } else {
        sqlx::query_as(
            "WITH RECURSIVE base AS (
                SELECT c.scholar_id, f.org
                FROM contributions c
                CROSS JOIN LATERAL (
                    SELECT c.affiliation_org_id org
                    UNION ALL
                    SELECT value::bigint FROM jsonb_array_elements_text(c.evidence->0->'org_ids')
                ) f
                WHERE c.achievement_id=ANY($1) AND c.status='confirmed'
                  AND c.scholar_id IS NOT NULL AND f.org IS NOT NULL
            ), tree AS (
                SELECT scholar_id, org FROM base
                UNION
                SELECT t.scholar_id, r.parent_org_id FROM tree t JOIN organization_relations r ON r.child_org_id=t.org
            )
            SELECT DISTINCT scholar_id, org FROM tree",
        )
        .bind(works)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect()
    };
    let scoped: Vec<(i64, i64, String)> = snapshot_scholar_pairs(tx, &people)
        .await?
        .into_iter()
        .filter(|entry| !before.contains(entry) || work_orgs.contains(&(entry.0, entry.1)))
        .collect();
    let mut buckets = collect_buckets_for_candidates(tx, &scoped).await?;
    let credits = sqlx::query_as(
        "SELECT id,raw_name FROM contributions WHERE achievement_id=ANY($1) AND status='unresolved' AND scholar_id IS NULL",
    )
    .bind(works)
    .fetch_all(&mut **tx)
    .await?;
    let credit_buckets = index_credits_collect(tx, credits).await?;
    let reason = if buckets.is_empty() {
        "contribution"
    } else {
        "scholar"
    };
    buckets.extend(credit_buckets);
    buckets.sort_unstable();
    buckets.dedup();
    Ok((people, buckets, reason))
}

pub(crate) async fn wake_works(tx: &mut PgTx<'_>, works: &[i64]) -> sqlx::Result<Vec<i64>> {
    let (people, buckets, reason) = wake_works_collect(tx, works).await?;
    if !buckets.is_empty() {
        queue(tx, &buckets, reason, true).await?;
    }
    Ok(people)
}

/// 真增量回填：仅补齐缺失 `scholar_name_keys` 的活跃学者与缺失 `canonical_name_key` 的未归属署名，
/// 并仅为本次补齐索引的记录入队对应脏桶，避免「立即增量巡检」把全库已处理并清空的历史桶重新灌回队列。
pub async fn backfill_governance_index(pool: &PgPool) -> Result<BackfillSummary> {
    let mut summary = BackfillSummary::default();
    let mut cursor = 0i64;
    let mut touched_scholars = Vec::new();
    loop {
        let mut tx = pool.begin().await.map_err(db)?;
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT s.id FROM scholars s
             WHERE s.id>$1
               AND s.publication_status IN ('candidate','published')
               AND NOT EXISTS(SELECT 1 FROM scholar_name_keys k WHERE k.scholar_id=s.id)
             ORDER BY s.id LIMIT 512",
        )
        .bind(cursor)
        .fetch_all(&mut *tx)
        .await
        .map_err(db)?;
        let Some(&last) = ids.last() else { break };
        cursor = last;
        refresh(&mut tx, &ids).await.map_err(db)?;
        tx.commit().await.map_err(db)?;
        summary.scholars += ids.len();
        touched_scholars.extend(ids);
    }
    for chunk in touched_scholars.chunks(1024) {
        let mut tx = pool.begin().await.map_err(db)?;
        let rows = collect_scholar_buckets(&mut tx, chunk).await.map_err(db)?;
        summary.buckets += queue(&mut tx, &rows, "scholar", false).await.map_err(db)?;
        tx.commit().await.map_err(db)?;
    }
    cursor = 0;
    loop {
        let mut tx = pool.begin().await.map_err(db)?;
        let credits: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id,raw_name FROM contributions
             WHERE id>$1 AND status='unresolved' AND scholar_id IS NULL
               AND canonical_name_key IS NULL
             ORDER BY id LIMIT 4096",
        )
        .bind(cursor)
        .fetch_all(&mut *tx)
        .await
        .map_err(db)?;
        let Some(last) = credits.last() else { break };
        cursor = last.0;
        summary.contributions += credits.len();
        summary.buckets += index_credits(&mut tx, credits, false).await.map_err(db)?;
        tx.commit().await.map_err(db)?;
    }
    Ok(summary)
}
