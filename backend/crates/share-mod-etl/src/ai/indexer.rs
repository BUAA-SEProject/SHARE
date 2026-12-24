//! 采集和回填都在学者行锁内刷新派生索引。回填只补缺，不接管采集租约。
use super::{PinyinName, normalized_name};
use crate::scholar_tx::{Result, db};
use share_storage::PgTx;
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet};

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
    sqlx::query("INSERT INTO governance_dirty_buckets(organization_id,name_key,reason) VALUES ($1,$2,$3)
        ON CONFLICT ((COALESCE(organization_id,0)),name_key) DO UPDATE SET
        evidence_version=governance_dirty_buckets.evidence_version+1,reason=EXCLUDED.reason,updated_at=now()")
        .bind(org_id).bind(name_key).bind(reason).execute(&mut **tx).await?;
    Ok(())
}

pub(super) fn keys(name: &str) -> Vec<(String, &'static str)> {
    let mut keys = vec![(normalized_name(name), "exact")];
    if name.is_ascii() {
        let mut parts: Vec<_> = name
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        if parts.len() > 1 {
            parts.sort();
            keys.push((parts.concat(), "sorted_latin"));
        }
    } else if let Some(py) = PinyinName::from_han(name) {
        keys.extend(py.keys().into_iter().map(|k| (k, "pinyin")));
    }
    keys.retain(|(k, _)| !k.is_empty() && k.chars().count() <= 200);
    keys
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
        for (key, kind) in keys(&name) {
            entries.insert((id, key, kind), "source".to_owned());
        }
        for alias in aliases {
            for (key, _) in keys(&alias) {
                entries.insert((id, key, "alias"), "human".to_owned());
            }
        }
    }
    let canonical: BTreeSet<_> = entries
        .keys()
        .map(|(id, key, _)| (*id, key.clone()))
        .collect();
    let bylines:Vec<(i64,String,String)>=sqlx::query_as("SELECT DISTINCT c.scholar_id,c.raw_name,c.decision_source
      FROM contributions c JOIN scholars s ON s.id=c.scholar_id WHERE c.scholar_id=ANY($1) AND c.status='confirmed'
      AND s.publication_status IN ('candidate','published') ORDER BY 3")
        .bind(ids).fetch_all(&mut **tx).await?;
    for (id, name, source) in bylines {
        for (key, _) in keys(&name) {
            if !canonical.contains(&(id, key.clone())) {
                entries.insert((id, key, "alias"), source.clone());
            }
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
        SELECT c.scholar_id,c.achievement_id,coalesce(c.affiliation_org_id,o.organization_id) org,
            CASE WHEN c.affiliation_org_id IS NOT NULL THEN 1 ELSE 2 END rank
        FROM contributions c JOIN scholars s ON s.id=c.scholar_id
        LEFT JOIN achievement_organizations o ON c.affiliation_org_id IS NULL AND o.achievement_id=c.achievement_id
        WHERE c.scholar_id=ANY($1) AND c.status='confirmed' AND s.publication_status IN ('published','candidate')
    ), tree AS (SELECT * FROM base WHERE org IS NOT NULL UNION
        SELECT t.scholar_id,t.achievement_id,r.parent_org_id,3 FROM tree t JOIN organization_relations r ON r.child_org_id=t.org
    ), wanted AS MATERIALIZED (
        SELECT org,scholar_id,(ARRAY['direct','achievement_org','parent_relation'])[min(rank)] kind,
            count(DISTINCT achievement_id)::int n FROM tree GROUP BY org,scholar_id
    ), removed AS (DELETE FROM scholar_org_memberships m WHERE scholar_id=ANY($1)
        AND NOT EXISTS(SELECT FROM wanted w WHERE w.org=m.organization_id AND w.scholar_id=m.scholar_id))
    INSERT INTO scholar_org_memberships(organization_id,scholar_id,source_kind,work_count) SELECT * FROM wanted
    ON CONFLICT(organization_id,scholar_id) DO UPDATE SET source_kind=excluded.source_kind,work_count=excluded.work_count,updated_at=now()
    WHERE (scholar_org_memberships.source_kind,scholar_org_memberships.work_count)<>(excluded.source_kind,excluded.work_count)")
        .bind(ids).execute(&mut **tx).await?;
    Ok(())
}

async fn seed_people(tx: &mut PgTx<'_>, ids: &[i64], live: bool) -> sqlx::Result<u64> {
    let action = if live {
        "DO UPDATE SET evidence_version=governance_dirty_buckets.evidence_version+1,updated_at=now(),reason='scholar'"
    } else {
        "DO NOTHING"
    };
    Ok(sqlx::query(&format!("INSERT INTO governance_dirty_buckets(organization_id,name_key,reason)
        WITH RECURSIVE scopes(scholar_id,organization_id) AS (
            SELECT scholar_id,organization_id FROM scholar_org_memberships WHERE scholar_id=ANY($1)
            UNION SELECT sc.scholar_id,r.child_org_id FROM scopes sc JOIN organization_relations r ON r.parent_org_id=sc.organization_id)
        SELECT DISTINCT m.organization_id,k.name_key,'scholar' FROM scholar_name_keys k
        LEFT JOIN scopes m USING(scholar_id) WHERE k.scholar_id=ANY($1) ORDER BY 1,2
        ON CONFLICT ((coalesce(organization_id,0)),name_key) {action}"))
        .bind(ids).execute(&mut **tx).await?.rows_affected())
}

pub(crate) async fn changed_people(tx: &mut PgTx<'_>, ids: &[i64]) -> sqlx::Result<()> {
    refresh(tx, ids).await?;
    seed_people(tx, ids, true).await?;
    Ok(())
}

// 返回已刷新的学者。大型合作成果由调用方单独刷新本次变更的学者。
pub(crate) async fn wake_works(tx: &mut PgTx<'_>, works: &[i64]) -> sqlx::Result<Vec<i64>> {
    let works: Vec<i64> = sqlx::query_scalar(
        "SELECT achievement_id FROM contributions WHERE achievement_id=ANY($1)
         AND status<>'rejected' GROUP BY achievement_id HAVING count(*)<=50",
    )
    .bind(works)
    .fetch_all(&mut **tx)
    .await?;
    if works.is_empty() {
        return Ok(vec![]);
    }
    let people:Vec<i64>=sqlx::query_scalar("SELECT DISTINCT scholar_id FROM contributions WHERE achievement_id=ANY($1) AND status='confirmed'")
        .bind(&works).fetch_all(&mut **tx).await?;
    changed_people(tx, &people).await?;
    // 同篇全部署名一起唤醒，包含这次没有改动的合作者。
    let rows:Vec<(Option<i64>,String,bool)>=sqlx::query_as("SELECT DISTINCT coalesce(c.affiliation_org_id,o.organization_id),c.raw_name,
        c.source_author_key IS NOT NULL OR jsonb_path_exists(c.evidence,'$[*].orcid')
        FROM contributions c LEFT JOIN achievement_organizations o ON c.affiliation_org_id IS NULL AND o.achievement_id=c.achievement_id
        WHERE c.achievement_id=ANY($1) AND c.status<>'rejected'")
        .bind(&works).fetch_all(&mut **tx).await?;
    let mut buckets = BTreeSet::new();
    for (org, name, stable) in rows {
        let key = normalized_name(&name);
        buckets.insert((org, key.clone()));
        if stable {
            buckets.insert((None, key));
        }
    }
    for (org, key) in buckets {
        enqueue_dirty_bucket(tx, org, &key, "ingest").await?;
    }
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
    // 仅将存在同名冲突（>=2 位学者）的桶入队，避免 30 万单人唯一桶空转。
    let pair_buckets = sqlx::query(
        "INSERT INTO governance_dirty_buckets(organization_id,name_key,reason)
         SELECT m.organization_id,k.name_key,'backfill_pair'
         FROM scholar_name_keys k
         JOIN scholar_org_memberships m ON m.scholar_id=k.scholar_id
         GROUP BY m.organization_id,k.name_key
         HAVING count(DISTINCT k.scholar_id)>=2
         ON CONFLICT ((coalesce(organization_id,0)),name_key) DO NOTHING",
    )
    .execute(pool)
    .await
    .map_err(db)?
    .rows_affected();
    summary.buckets += pair_buckets;
    cursor = 0;
    loop {
        let (last,n,added):(Option<i64>,i64,i64)=sqlx::query_as("WITH batch AS MATERIALIZED (
            SELECT id,achievement_id,affiliation_org_id,regexp_replace(lower(raw_name),'[^[:alnum:]一-鿿]','','g') k,
                source_author_key IS NOT NULL OR jsonb_path_exists(evidence,'$[*].orcid') stable
            FROM contributions WHERE id>$1 AND status='unresolved' ORDER BY id LIMIT 4096
        ), added AS (INSERT INTO governance_dirty_buckets(organization_id,name_key,reason)
            SELECT coalesce(b.affiliation_org_id,o.organization_id),b.k,'backfill_unresolved' FROM batch b
            LEFT JOIN achievement_organizations o ON b.affiliation_org_id IS NULL AND o.achievement_id=b.achievement_id
            UNION SELECT NULL,k,'backfill_unresolved' FROM batch WHERE stable ORDER BY 1,2
            ON CONFLICT ((coalesce(organization_id,0)),name_key) DO UPDATE SET reason='backfill_unresolved',updated_at=now()
            WHERE governance_dirty_buckets.reason='backfill_pair' RETURNING id)
        SELECT max(id),count(*),(SELECT count(*) FROM added) FROM batch")
            .bind(cursor).fetch_one(pool).await.map_err(db)?;
        let Some(last) = last else { break };
        cursor = last;
        summary.contributions += n as usize;
        summary.buckets += added as u64;
    }
    Ok(summary)
}
