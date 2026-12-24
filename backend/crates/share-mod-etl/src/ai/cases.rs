use super::{indexer, normalized_name};
use crate::scholar_tx::{Result, db};
use serde_json::json;
use share_storage::PgTx;
use sqlx::{FromRow, PgPool};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use uuid::Uuid;

#[derive(FromRow)]
struct Bucket {
    id: i64,
    organization_id: Option<i64>,
    name_key: String,
    claimed_version: i64,
    reason: String,
}
#[derive(FromRow)]
struct Credit {
    id: i64,
    public_id: Uuid,
    raw_name: String,
    version: i64,
    work_type: String,
    team_size: i64,
    orgs: Vec<i64>,
    data_scope: String,
    hard: Vec<Uuid>,
    blocked: bool,
    stable: bool,
    coauthors: Vec<String>,
    excluded: Vec<Uuid>,
}
#[derive(FromRow, Clone)]
#[cfg_attr(test, derive(Default))]
struct Person {
    id: i64,
    public_id: Uuid,
    name: String,
    data_scope: String,
    version: i64,
    works: i64,
    keys: Vec<String>,
    orgs: Vec<i64>,
    signals: Vec<String>,
    excluded: Vec<i64>,
}

// 用姓名倒排表枚举共享合作者，常见名只计数，不能单独连边。
pub(super) fn clusters(
    teams: &[HashSet<String>],
    frequency: &HashMap<String, i64>,
) -> Vec<Vec<usize>> {
    let mut labels: Vec<_> = (0..teams.len()).collect();
    let mut seen: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, team) in teams.iter().enumerate() {
        let mut common = HashSet::new();
        for name in team {
            let rows = seen.entry(name).or_default();
            let rare = frequency.get(name).is_some_and(|n| *n <= 15);
            for &j in rows.iter() {
                if rare || !common.insert(j) {
                    let mut a = i;
                    let mut b = j;
                    while labels[a] != a {
                        a = labels[a]
                    }
                    while labels[b] != b {
                        b = labels[b]
                    }
                    labels[a.max(b)] = a.min(b);
                }
            }
            rows.push(i);
        }
    }
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for (i, &label) in labels.iter().enumerate() {
        let mut root = label;
        while labels[root] != root {
            root = labels[root]
        }
        groups.entry(root).or_default().push(i);
    }
    groups.into_values().collect()
}

pub(super) async fn frequencies(
    conn: &mut sqlx::PgConnection,
    org: Option<i64>,
    names: &[String],
) -> sqlx::Result<HashMap<String, i64>> {
    if names.is_empty() {
        return Ok(HashMap::new());
    }
    let rows:Vec<(String,i64)>=sqlx::query_as("SELECT regexp_replace(lower(c.raw_name),'[^[:alnum:]一-鿿]','','g') k,
        count(DISTINCT c.achievement_id) FROM contributions c
        WHERE c.status<>'rejected' AND ($1::bigint IS NULL OR c.affiliation_org_id=$1 OR
        (c.affiliation_org_id IS NULL AND EXISTS(SELECT FROM achievement_organizations o WHERE o.achievement_id=c.achievement_id AND o.organization_id=$1)))
        AND regexp_replace(lower(c.raw_name),'[^[:alnum:]一-鿿]','','g')=ANY($2) GROUP BY 1")
        .bind(org).bind(names).fetch_all(conn).await?;
    Ok(rows.into_iter().collect())
}

// 来源作者键只在来源内唯一。没有来源记录时只允许唯一映射。
const CREDITS:&str="WITH eligible AS MATERIALIZED (
 SELECT c.*,a.data_scope,a.type work_type,CASE WHEN c.affiliation_org_id IS NOT NULL THEN ARRAY[c.affiliation_org_id] ELSE ARRAY(
    SELECT DISTINCT organization_id FROM achievement_organizations WHERE achievement_id=c.achievement_id AND organization_id IS NOT NULL ORDER BY 1) END orgs
 FROM contributions c JOIN achievements a ON a.id=c.achievement_id
 WHERE c.status='unresolved' AND c.scholar_id IS NULL AND a.publication_status IN ('published','pending_review')
 AND regexp_replace(lower(c.raw_name),'[^[:alnum:]一-鿿]','','g')=ANY($1)
)
SELECT c.id,c.public_id,c.raw_name,c.version,c.work_type,c.orgs,c.data_scope,
    (SELECT count(*) FROM contributions x WHERE x.achievement_id=c.achievement_id AND x.status<>'rejected') team_size,
    c.source_author_key IS NOT NULL OR jsonb_path_exists(c.evidence,'$[*].orcid') stable,
    ARRAY(SELECT s.public_id FROM scholars s WHERE s.id=ANY(m.active) AND s.data_scope=c.data_scope
        AND s.publication_status IN ('published','candidate')
      UNION SELECT s.public_id FROM jsonb_array_elements(c.evidence) ev JOIN scholars s ON s.orcid=ev->>'orcid'
        WHERE ev->>'orcid_verified'='true' AND s.data_scope=c.data_scope AND s.publication_status IN ('published','candidate')) hard,
    coalesce(m.blocked,false) blocked,
    ARRAY(SELECT DISTINCT x.raw_name::text FROM contributions x WHERE x.achievement_id=c.achievement_id
      AND x.id<>c.id AND x.status<>'rejected' AND x.decision_source IN ('source','human','scholar_self')) coauthors,
    ARRAY(SELECT s.public_id FROM disambiguation_exclusions e JOIN scholars s ON s.id=e.primary_scholar_id
       WHERE e.contribution_id=c.id OR (e.pair_kind='contribution_link' AND e.organization_id=ANY(c.orgs)
       AND lower(btrim(e.raw_name))=lower(btrim(c.raw_name))) ORDER BY s.public_id) excluded
 FROM eligible c LEFT JOIN LATERAL (
    SELECT array_agg(m.scholar_id) FILTER(WHERE m.status='active') active,
      bool_or(m.status<>'active' OR s.data_scope<>c.data_scope OR s.publication_status NOT IN ('published','candidate'))
       OR count(DISTINCT m.source_id)>1 blocked
    FROM scholar_source_mappings m JOIN scholars s ON s.id=m.scholar_id
    WHERE m.external_author_key=c.source_author_key AND (NOT jsonb_path_exists(c.evidence,'$[*].source_record_id')
      OR EXISTS(SELECT FROM source_records r WHERE r.source_id=m.source_id AND r.achievement_id=c.achievement_id
        AND c.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))))
 ) m ON true ORDER BY c.id";

async fn people(
    tx: &mut PgTx<'_>,
    keys: &[String],
    hard: &[Uuid],
    orgs: &[i64],
) -> sqlx::Result<Vec<Person>> {
    sqlx::query_as("WITH RECURSIVE scopes(org) AS (SELECT unnest($3::bigint[]) UNION SELECT parent_org_id FROM organization_relations r JOIN scopes ON r.child_org_id=scopes.org),
       ids AS (SELECT k.scholar_id FROM scholar_name_keys k JOIN scholar_org_memberships m USING(scholar_id)
        WHERE k.name_key=ANY($1) AND m.organization_id IN (SELECT org FROM scopes)
        UNION SELECT id FROM scholars WHERE public_id=ANY($2))
       SELECT s.id,s.public_id,s.name,s.version,s.data_scope,
        (SELECT count(DISTINCT achievement_id) FROM contributions WHERE scholar_id=s.id AND status='confirmed') works,
        ARRAY(SELECT name_key::text FROM scholar_name_keys WHERE scholar_id=s.id) keys,
        ARRAY(SELECT organization_id FROM scholar_org_memberships WHERE scholar_id=s.id) orgs,
        ARRAY(SELECT DISTINCT 'co:'||lower(btrim(x.raw_name)) FROM contributions c JOIN contributions x ON x.achievement_id=c.achievement_id
          WHERE c.scholar_id=s.id AND c.status='confirmed' AND c.decision_source IN ('source','human','scholar_self')
          AND x.id<>c.id AND x.status<>'rejected' AND x.decision_source IN ('source','human','scholar_self')
          AND lower(btrim(x.raw_name))<>lower(btrim(c.raw_name))
          UNION SELECT 'id:'||external_author_key FROM scholar_source_mappings WHERE scholar_id=s.id AND status='active'
          UNION SELECT 'alias:'||name_key FROM scholar_name_keys WHERE scholar_id=s.id AND key_kind='alias' AND source_kind<>'ai') signals,
        ARRAY(SELECT CASE WHEN primary_scholar_id=s.id THEN secondary_scholar_id ELSE primary_scholar_id END FROM disambiguation_exclusions
           WHERE pair_kind IN ('scholar_pair','scholar_merge') AND s.id IN (primary_scholar_id,secondary_scholar_id)) excluded
       FROM ids JOIN scholars s ON s.id=ids.scholar_id WHERE publication_status IN ('candidate','published') ORDER BY (s.publication_status='published') DESC,works DESC,s.id")
        .bind(keys).bind(hard).bind(orgs).fetch_all(&mut **tx).await
}

struct Group<'a> {
    key: String,
    label: &'a str,
    credits: Vec<&'a Credit>,
    people: Vec<&'a Person>,
    hard: bool,
    blocked: bool,
}
async fn persist(tx: &mut PgTx<'_>, bucket: &Bucket, group: Group<'_>) -> sqlx::Result<()> {
    let pair = group.credits.is_empty();
    let members: Vec<_> = if pair {
        group
            .people
            .iter()
            .map(|s| (s.id, s.public_id, s.version))
            .collect()
    } else {
        group
            .credits
            .iter()
            .map(|c| (c.id, c.public_id, c.version))
            .collect()
    };
    let candidates: Vec<_> = group.people.iter().map(|s| s.public_id).collect();
    let versions: Vec<_> = group.people.iter().map(|s| (s.version, s.works)).collect();
    let org = bucket
        .organization_id
        .or_else(|| group.credits.first()?.orgs.first().copied());
    let names: Vec<_> = indexer::keys(group.label)
        .into_iter()
        .map(|k| k.0)
        .collect();
    let payload = json!({"ids":candidates,"name_keys":names,"cross_org":bucket.organization_id.is_none(),
        "hard":group.hard,"blocked":group.blocked,"versions":versions,
        "members":members.iter().map(|(_,u,v)|(u,v)).collect::<Vec<_>>()});
    let count = candidates.len() as i32;
    let priority = priority_score(
        group.hard,
        pair,
        &bucket.name_key,
        members.len(),
        group
            .credits
            .iter()
            .map(|c| (c.work_type.as_str(), c.team_size)),
    );
    // 同篇其他署名入队、候选学者版本递增时，保留正在评估的关联租约。
    let id:Option<i64>=sqlx::query_scalar("INSERT INTO governance_cases AS g
        (case_kind,case_key,organization_id,name_key,display_label,priority_score,candidate_count,evidence_version,candidate_payload,state,waiting_reason)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,CASE WHEN $7=0 THEN 'awaiting_evidence' ELSE 'unassessed' END,
            CASE WHEN $7=0 THEN 'no_candidates' END)
        ON CONFLICT(case_key) DO UPDATE SET priority_score=excluded.priority_score,candidate_count=excluded.candidate_count,
          evidence_version=greatest(g.evidence_version+1,excluded.evidence_version),candidate_payload=excluded.candidate_payload,
          state=excluded.state,waiting_reason=excluded.waiting_reason,organization_id=excluded.organization_id,name_key=excluded.name_key,
          attempts=CASE WHEN $10='retry' THEN g.attempts ELSE 0 END,lease_owner=NULL,lease_until=NULL,updated_at=now()
        WHERE (g.state<>'resolved' OR g.waiting_reason='superseded')
          AND (g.case_kind<>'contribution_micro_cluster' OR g.lease_until IS NULL OR g.lease_until<=now()
               OR g.organization_id IS DISTINCT FROM excluded.organization_id
               OR g.candidate_payload-'scores'-'defer_reason'-'versions'-'work_versions'
                  IS DISTINCT FROM excluded.candidate_payload-'versions')
          AND (g.candidate_payload-'scores'-'defer_reason' IS DISTINCT FROM excluded.candidate_payload OR $10 IN ('ingest','undo') OR g.waiting_reason='superseded')
        RETURNING id")
        .bind(if pair{"scholar_pair"}else{"contribution_micro_cluster"}).bind(group.key).bind(org)
        .bind(&bucket.name_key).bind(group.label).bind(priority).bind(count).bind(bucket.claimed_version)
        .bind(payload).bind(&bucket.reason).fetch_optional(&mut **tx).await?;
    let Some(id) = id else { return Ok(()) };
    sqlx::query("DELETE FROM governance_case_members WHERE case_id=$1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    let ids: Vec<_> = members.iter().map(|m| m.0).collect();
    let uuids: Vec<_> = members.iter().map(|m| m.1).collect();
    if !pair {
        sqlx::query("UPDATE governance_cases SET state='resolved',waiting_reason='superseded',lease_until=NULL,lease_owner=NULL
            WHERE state<>'resolved' AND id<>$1 AND id IN (SELECT case_id FROM governance_case_members
            WHERE member_kind='contribution' AND member_id=ANY($2))").bind(id).bind(&ids).execute(&mut **tx).await?;
    }
    sqlx::query(
        "INSERT INTO governance_case_members(case_id,member_kind,member_id,member_public_id)
        SELECT $1,$2,* FROM unnest($3::bigint[],$4::uuid[])",
    )
    .bind(id)
    .bind(if pair { "scholar" } else { "contribution" })
    .bind(ids)
    .bind(uuids)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn discover(tx: &mut PgTx<'_>, b: &Bucket, all: &[Credit]) -> sqlx::Result<()> {
    let org = b.organization_id;
    let rows: Vec<_> = all
        .iter()
        .filter(|c| {
            normalized_name(&c.raw_name) == b.name_key
                && (if c.stable && (!c.hard.is_empty() || c.blocked) {
                    None
                } else {
                    c.orgs.first().copied()
                }) == org
        })
        .collect();
    if org.is_none() {
        // 映射失效后把署名送回机构桶，避免跨机构重试一直读到旧案。
        let local: BTreeSet<_> = all
            .iter()
            .filter(|c| {
                c.stable
                    && c.hard.is_empty()
                    && !c.blocked
                    && normalized_name(&c.raw_name) == b.name_key
            })
            .filter_map(|c| c.orgs.first().copied())
            .collect();
        for org in local {
            sqlx::query("INSERT INTO governance_dirty_buckets(organization_id,name_key,reason) VALUES($1,$2,'mapping') ON CONFLICT DO NOTHING")
                .bind(org).bind(&b.name_key).execute(&mut **tx).await?;
        }
    }
    let mut keys = vec![b.name_key.clone()];
    let mut orgs: Vec<_> = org.into_iter().collect();
    let mut hard = vec![];
    for c in &rows {
        keys.extend(indexer::keys(&c.raw_name).into_iter().map(|k| k.0));
        orgs.extend_from_slice(&c.orgs);
        hard.extend_from_slice(&c.hard);
    }
    let people = people(tx, &keys, &hard, &orgs).await?;
    let mut partitions = BTreeMap::new();
    for c in rows {
        let isolated = (c.orgs.is_empty() || !c.hard.is_empty() || c.blocked).then_some(c.id);
        partitions
            .entry((&c.data_scope, &c.orgs, &c.excluded, isolated))
            .or_insert_with(Vec::new)
            .push(c);
    }
    for ((scope, orgs, _, _), rows) in partitions {
        let teams: Vec<HashSet<_>> = rows
            .iter()
            .map(|c| {
                c.coauthors
                    .iter()
                    .map(|n| normalized_name(n))
                    .filter(|n| !n.is_empty() && *n != b.name_key)
                    .collect()
            })
            .collect();
        let freq = if rows.len() > 1 {
            frequencies(
                tx,
                org,
                &teams.iter().flatten().cloned().collect::<Vec<_>>(),
            )
            .await?
        } else {
            HashMap::new()
        };
        let ancestors:Vec<i64>=sqlx::query_scalar("WITH RECURSIVE tree(id) AS (SELECT unnest($1::bigint[]) UNION
            SELECT parent_org_id FROM organization_relations r JOIN tree ON tree.id=r.child_org_id) SELECT id FROM tree")
            .bind(orgs).fetch_all(&mut **tx).await?;
        for idx in clusters(&teams, &freq) {
            let credits: Vec<_> = idx.iter().map(|&i| rows[i]).collect();
            let first = credits[0];
            let query = indexer::keys(&first.raw_name);
            let candidates = people
                .iter()
                .filter(|s| {
                    s.data_scope == *scope
                        && !credits.iter().any(|c| c.excluded.contains(&s.public_id))
                        && (first.hard.contains(&s.public_id)
                            || (first.hard.is_empty()
                                && s.orgs.iter().any(|o| ancestors.contains(o))
                                && query.iter().any(|(k, _)| s.keys.contains(k))))
                })
                .collect();
            persist(
                tx,
                b,
                Group {
                    key: format!("credit:{}", first.public_id),
                    label: &first.raw_name,
                    people: candidates,
                    blocked: first.blocked
                        || first.hard.len() > 1
                        || first.hard.iter().any(|u| first.excluded.contains(u)),
                    hard: first.hard.len() == 1,
                    credits,
                },
            )
            .await?;
        }
    }
    let Some(org) = org else { return Ok(()) };
    let members: Vec<_> = people
        .iter()
        .filter(|s| s.orgs.contains(&org) && s.keys.contains(&b.name_key))
        .collect();
    let mut freq = HashMap::new();
    if members.len() > 12 {
        let co_names: BTreeSet<_> = members
            .iter()
            .flat_map(|s| &s.signals)
            .filter_map(|signal| signal.strip_prefix("co:"))
            .collect();
        let names: Vec<_> = co_names.into_iter().map(normalized_name).collect();
        freq = frequencies(tx, Some(org), &names).await?;
    }
    for (j, i) in scholar_pairs(&members, &freq) {
        let (other, s) = (members[j], members[i]);
        persist(
            tx,
            b,
            Group {
                key: format!("pair:{}:{}", s.id.min(other.id), s.id.max(other.id)),
                label: &format!("{} / {}", other.name, s.name),
                credits: vec![],
                people: vec![other, s],
                hard: false,
                blocked: false,
            },
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn drain(pool: &PgPool, limit: i64) -> Result<usize> {
    let owner = Uuid::new_v4().to_string();
    let buckets:Vec<Bucket>=sqlx::query_as("UPDATE governance_dirty_buckets SET claimed_version=evidence_version,
      lease_owner=$1,lease_until=now()+interval '5 minutes' WHERE id IN
      (SELECT id FROM governance_dirty_buckets WHERE lease_until IS NULL OR lease_until<now()
       ORDER BY (reason IN ('ingest','undo','retry')) DESC,
          (reason='backfill_unresolved' AND name_key ~ '[一-鿿]') DESC,
          (reason='backfill_unresolved') DESC, (name_key ~ '[一-鿿]') DESC, id
       LIMIT $2 FOR UPDATE SKIP LOCKED)
      RETURNING id,organization_id,name_key,claimed_version,reason")
        .bind(&owner).bind(limit).fetch_all(pool).await.map_err(db)?;
    if buckets.is_empty() {
        return Ok(0);
    }
    let keys: Vec<_> = buckets.iter().map(|b| &b.name_key).collect();
    let rows = sqlx::query_as(CREDITS)
        .bind(keys)
        .fetch_all(pool)
        .await
        .map_err(db)?;
    for b in &buckets {
        let mut tx = pool.begin().await.map_err(db)?;
        discover(&mut tx, b, &rows).await.map_err(db)?;
        let removed = sqlx::query(
            "DELETE FROM governance_dirty_buckets WHERE id=$1 AND lease_owner=$2
            AND evidence_version=claimed_version AND lease_until>clock_timestamp()",
        )
        .bind(b.id)
        .bind(&owner)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        if removed.rows_affected() == 1 {
            tx.commit().await.map_err(db)?
        } else {
            tx.rollback().await.map_err(db)?;
            sqlx::query("UPDATE governance_dirty_buckets SET lease_owner=NULL,lease_until=NULL WHERE id=$1 AND lease_owner=$2")
                .bind(b.id).bind(&owner).execute(pool).await.map_err(db)?;
        }
    }
    Ok(buckets.len())
}

fn use_signal(signal: &str, freq: &HashMap<String, i64>) -> bool {
    match signal.strip_prefix("co:") {
        Some(name) => {
            let key = normalized_name(name);
            !key.is_empty() && freq.get(&key).copied().unwrap_or(0) <= 15
        }
        None => signal.starts_with("id:") || signal.starts_with("alias:"),
    }
}

fn scholar_pairs(members: &[&Person], freq: &HashMap<String, i64>) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut prior: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for (i, s) in members.iter().enumerate() {
        let eligible = |&j: &usize| {
            members[j].data_scope == s.data_scope && !s.excluded.contains(&members[j].id)
        };
        if members.len() <= 12 {
            pairs.extend((0..i).filter(eligible).map(|j| (j, i)));
            continue;
        }
        // 倒排表沿用学者排序，每条信号只找首个可配对的前序学者。
        let mut first = None;
        for signal in &s.signals {
            if !use_signal(signal, freq) {
                continue;
            }
            let peers = prior.entry((&s.data_scope, signal)).or_default();
            if let Some(j) = peers.iter().copied().find(eligible) {
                first = Some(first.map_or(j, |old: usize| old.min(j)));
            }
            peers.push(i);
        }
        if let Some(j) = first {
            pairs.push((j, i));
        }
    }
    pairs
}

fn priority_score<'a>(
    hard: bool,
    pair: bool,
    name: &str,
    members: usize,
    works: impl Iterator<Item = (&'a str, i64)>,
) -> i32 {
    let mut score = members.min(20) as i32 * 10;
    if hard {
        score += 10000;
    }
    if pair {
        score += 1200;
        if name.chars().any(|c| matches!(c, '一'..='鿿')) {
            score += 300;
        }
    }
    let mut non_paper = false;
    let mut max_team = 0;
    for (kind, team) in works {
        non_paper |= matches!(kind, "patent" | "project" | "award");
        max_team = max_team.max(team);
    }
    if non_paper {
        score += 2000;
    }
    score += match max_team {
        1..=20 => 500,
        51.. => -500,
        _ => 0,
    };
    score.max(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_bucket_stars_follow_rank_and_respect_exclusions() {
        let mut people: Vec<_> = (0..75)
            .map(|id| Person {
                id,
                signals: vec!["co:star".into(), "co:common".into()],
                ..Default::default()
            })
            .collect();
        people[12].excluded.push(0);
        people[13].data_scope = "simulated".into();
        people[14].signals = vec!["co:common".into()];
        let freq = [("star".into(), 15), ("common".into(), 16)].into();
        let members: Vec<_> = people.iter().collect();
        assert_eq!(scholar_pairs(&members[..12], &freq).len(), 66);
        let pairs = scholar_pairs(&members, &freq);
        assert_eq!(pairs.len(), 72);
        assert_eq!(pairs[11], (1, 12));
        assert!(pairs.iter().all(|&(j, i)| j == 0 || i == 12));
        assert!(!use_signal("co:C. Ommon", &freq));
        assert!(use_signal("id:common", &freq));
        assert!(use_signal("alias:common", &freq));
        assert!(!use_signal("co:common", &freq));
    }

    #[test]
    fn business_value_precedes_cluster_size() {
        let paper = |n, team| priority_score(false, false, "abc", n, [("paper", team)].into_iter());
        assert_eq!(paper(600, 600), 10);
        assert_eq!(paper(1, 20), 510);
        assert_eq!(paper(100, 50), 200);
        assert_eq!(paper(100, 51), 10);
        for kind in ["patent", "project", "award"] {
            let mixed = [("paper", 600), (kind, 2)];
            assert_eq!(priority_score(false, false, "甲", 2, mixed.into_iter()), 1520);
        }
        assert_eq!(
            priority_score(true, false, "甲", 1, [("paper", 51)].into_iter()),
            9510
        );
        let pair = |name| priority_score(false, true, name, 2, std::iter::empty());
        assert_eq!(pair("甲"), 1520);
        assert_eq!(pair("abc"), 1220);
    }
}
