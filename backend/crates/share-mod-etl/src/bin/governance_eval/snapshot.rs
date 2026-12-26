use super::*;
use share_mod_etl::evaluation::CREDIT_ORGS;
use sqlx::{PgConnection, types::Json};

pub type Key = (i64, String);
#[derive(Default)]
pub struct Bucket {
    pub people: Vec<usize>,
    pub credits: Vec<i64>,
    pub patents: BTreeSet<i64>,
    pub patent_count: usize,
    pub solo: bool,
    pub joint: bool,
    pub projects: usize,
    pub awards: usize,
}
pub struct Index {
    pub people: Vec<Scholar>,
    pub buckets: BTreeMap<Key, Bucket>,
    pub dual: BTreeSet<i64>,
    pub external: usize,
    pub papers: HashMap<i64, usize>,
    pub names: HashMap<i64, String>,
}
fn keys(s: &mut Scholar) {
    s.keys = std::iter::once(&s.name)
        .chain(&s.aliases)
        .chain(&s.keys)
        .filter_map(|n| share_mod_etl::name_key::indexable_name_key(&s.name, n).map(|(k, _)| k))
        .collect()
}
impl Index {
    pub async fn read(db: &mut PgConnection) -> Result<Self> {
        let names =
            sqlx::query_as("SELECT id,canonical_name FROM organizations WHERE id BETWEEN 1 AND 5")
                .fetch_all(&mut *db)
                .await?
                .into_iter()
                .collect();
        let ids:Vec<i64>=sqlx::query_scalar("SELECT DISTINCT scholar_id FROM scholar_org_memberships JOIN scholars s ON s.id=scholar_id WHERE organization_id BETWEEN 1 AND 5 AND s.publication_status IN ('candidate','published')").fetch_all(&mut *db).await?;
        let people = scholars(db, &ids).await?;
        let mut buckets = BTreeMap::<Key, Bucket>::new();
        for (i, s) in people.iter().enumerate() {
            for org in s.orgs.range(1..=5) {
                for key in &s.keys {
                    buckets
                        .entry((*org, key.clone()))
                        .or_default()
                        .people
                        .push(i)
                }
            }
        }
        // 根据署名证据独立复核机构归属，包括下级机构。
        let affiliations:Vec<(i64,bool,bool,i64)>=sqlx::query_as("WITH RECURSIVE schools(id) AS (
 SELECT id FROM organizations WHERE id BETWEEN 1 AND 5 UNION SELECT r.child_org_id FROM organization_relations r JOIN schools s ON s.id=r.parent_org_id
), facts AS (
 SELECT c.scholar_id,c.achievement_id,a.type='paper' paper,c.affiliation_org_id org,
 ARRAY(SELECT DISTINCT value::bigint FROM jsonb_array_elements_text(c.evidence->0->'org_ids')) ids
 FROM contributions c JOIN achievements a ON c.achievement_id=a.id WHERE c.status='confirmed' AND c.scholar_id=ANY($1))
 SELECT scholar_id,bool_or(array_append(ids,org) && ARRAY(SELECT id FROM schools)),
 coalesce(bool_and(org IS NULL AND cardinality(ids)>=2 AND ids && ARRAY[1,2,3,4,5]::bigint[]) FILTER(WHERE paper),false),
 count(DISTINCT achievement_id) FILTER(WHERE paper) FROM facts GROUP BY scholar_id").bind(&ids).fetch_all(&mut *db).await?;
        let mut dual = BTreeSet::new();
        let mut papers = HashMap::new();
        let mut external = people.len() - affiliations.len();
        for (id, local, both, n) in affiliations {
            external += usize::from(!local);
            if both {
                dual.insert(id);
            }
            papers.insert(id, n as usize);
        }
        let sql=format!("WITH pending AS (
 SELECT c.id,c.raw_name,c.achievement_id,a.type,{CREDIT_ORGS} orgs,
 a.publication_status IN ('published','pending_review') active,c.role_code
 FROM contributions c JOIN achievements a ON a.id=c.achievement_id
 WHERE c.status='unresolved' AND c.scholar_id IS NULL)
 SELECT id,raw_name,achievement_id,type,orgs[1],active,
 type='patent' AND NOT EXISTS(SELECT FROM contributions x WHERE x.achievement_id=p.achievement_id AND x.status='confirmed'),
 type='patent' AND role_code='inventor' AND EXISTS(SELECT FROM contributions x WHERE x.achievement_id=p.achievement_id AND x.id<>p.id AND x.role_code='inventor' AND x.status<>'rejected'),
 type='patent' AND (SELECT count(DISTINCT organization_id)>=2 AND min(organization_id) BETWEEN 1 AND 5 FROM achievement_organizations o WHERE o.achievement_id=p.achievement_id AND role_code='applicant')
 FROM pending p WHERE orgs && ARRAY[1,2,3,4,5]::bigint[] OR EXISTS(SELECT FROM achievement_organizations o WHERE o.achievement_id=p.achievement_id AND organization_id BETWEEN 1 AND 5) ORDER BY id");
        type Row = (
            i64,
            String,
            i64,
            String,
            Option<i64>,
            bool,
            bool,
            bool,
            bool,
        );
        for (id, name, w, kind, org, active, solo, multi, joint) in
            sqlx::query_as::<_, Row>(&sql).fetch_all(db).await?
        {
            let key = parse_name(&name).canonical_key;
            if let Some(o @ 1..=5) = org
                && active
            {
                let b = buckets.entry((o, key)).or_default();
                b.credits.push(id);
                b.patent_count += usize::from(kind == "patent");
                b.solo |= solo;
                b.joint |= joint;
                if multi {
                    b.patents.insert(w);
                }
                b.projects += usize::from(kind == "project");
                b.awards += usize::from(kind == "award");
            }
        }
        Ok(Self {
            people,
            buckets,
            dual,
            external,
            papers,
            names,
        })
    }
}
async fn scholars(db: &mut PgConnection, ids: &[i64]) -> Result<Vec<Scholar>> {
    let rows:Vec<Json<Scholar>>=sqlx::query_scalar("SELECT jsonb_build_object(
 'id',s.id,'public_id',s.public_id,'version',s.version,'name',s.name,'aliases',s.aliases,'status',s.publication_status,'scope',s.data_scope,'orcid',s.orcid,
 'bound',EXISTS(SELECT FROM ownership_bindings WHERE scholar_id=s.id AND status='active'),
 'disputed',EXISTS(SELECT FROM claim_applications WHERE scholar_id=s.id AND claim_status IN ('submitted','verifying','needs_supplement','pending_review'))
 OR EXISTS(SELECT FROM ownership_disputes WHERE scholar_id=s.id AND status='open'),
 'observed',ARRAY(SELECT DISTINCT c.evidence->0->>'orcid' FROM contributions c WHERE c.scholar_id=s.id AND status='confirmed' AND c.evidence->0->>'orcid' IS NOT NULL),
 'works',ARRAY(SELECT achievement_id FROM contributions WHERE scholar_id=s.id AND status='confirmed'),
 'keys',ARRAY(SELECT DISTINCT raw_name FROM contributions WHERE scholar_id=s.id AND status='confirmed'),
 'orgs',ARRAY(SELECT organization_id FROM scholar_org_memberships WHERE scholar_id=s.id),
 'organizations',ARRAY(SELECT o.canonical_name FROM scholar_org_memberships m JOIN organizations o ON o.id=m.organization_id WHERE m.scholar_id=s.id),
 'excluded',ARRAY(SELECT CASE WHEN primary_scholar_id=s.id THEN secondary_scholar_id ELSE primary_scholar_id END
 FROM disambiguation_exclusions WHERE pair_kind IN ('scholar_pair','scholar_merge') AND secondary_scholar_id IS NOT NULL AND s.id IN (primary_scholar_id,secondary_scholar_id)))
 FROM scholars s WHERE s.id=ANY($1) AND publication_status IN ('candidate','published') ORDER BY s.id")
 .bind(ids).fetch_all(&mut *db).await?;
    Ok(rows
        .into_iter()
        .map(|Json(mut s)| {
            keys(&mut s);
            s
        })
        .collect())
}

async fn credits(db: &mut PgConnection, ids: &[i64], org: i64) -> Result<Vec<Credit>> {
    let rows:Vec<Json<Credit>>=sqlx::query_scalar(&format!("WITH eligible AS (
 SELECT c.*,a.data_scope,{CREDIT_ORGS} orgs FROM contributions c JOIN achievements a ON a.id=c.achievement_id
 WHERE c.status='unresolved' AND c.scholar_id IS NULL AND c.id=ANY($1) AND a.publication_status IN ('pending_review','published'))
 SELECT jsonb_build_object('id',c.id,'public_id',c.public_id,'version',c.version,'scope',c.data_scope,'name',c.raw_name,
 'work',c.achievement_id,'orgs',c.orgs,'orcid',c.evidence->0->>'orcid',
 'blocked',coalesce(m.blocked,false),'mapped',ARRAY(SELECT unnest(m.active) UNION SELECT s.id FROM scholars s
 WHERE s.data_scope=c.data_scope AND s.orcid=c.evidence->0->>'orcid' AND c.evidence->0->>'orcid_verified'='true'),
 'excluded',ARRAY(SELECT primary_scholar_id FROM disambiguation_exclusions e WHERE e.contribution_id=c.id
 OR (e.pair_kind='contribution_link' AND (e.organization_id IS NULL OR e.organization_id=ANY(c.orgs)) AND lower(btrim(e.raw_name))=lower(btrim(c.raw_name)))))
 FROM eligible c LEFT JOIN LATERAL (
 SELECT array_agg(sm.scholar_id) FILTER(WHERE sm.status='active') active,
 bool_or(sm.status<>'active' OR s.data_scope<>c.data_scope OR s.publication_status NOT IN ('published','candidate')) OR count(DISTINCT sm.source_id)>1 blocked
 FROM scholar_source_mappings sm JOIN scholars s ON s.id=sm.scholar_id WHERE sm.external_author_key=c.source_author_key AND
 (NOT jsonb_path_exists(c.evidence,'$[*].source_record_id') OR EXISTS(SELECT FROM source_records r
 WHERE r.source_id=sm.source_id AND r.achievement_id=c.achievement_id AND c.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))))
 ) m ON true WHERE c.orgs[1] IS NOT DISTINCT FROM $2 ORDER BY c.id"))
 .bind(ids).bind(org).fetch_all(&mut *db).await?;
    Ok(rows
        .into_iter()
        .map(|Json(mut c)| {
            c.orcid = c
                .orcid
                .as_deref()
                .and_then(share_mod_etl::paper::normalize_orcid);
            c
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct Byline {
    id: i64,
    achievement_id: i64,
    raw_name: String,
    scholar_id: Option<i64>,
    trusted: bool,
}
pub async fn load(db: &mut PgConnection, index: &Index, key: &Key) -> Result<Block> {
    let mut credits = credits(db, &index.buckets[key].credits, key.0).await?;
    // 只为待定署名扩展上级机构，联合申请的执行机构仍取原始申请校的最小 ID。
    let orgs: Vec<_> = credits
        .iter()
        .flat_map(|c| c.orgs.iter().copied())
        .chain(Some(key.0))
        .collect();
    let ancestors: Vec<(i64,i64)>=sqlx::query_as("WITH RECURSIVE tree(child,parent) AS (
 SELECT child_org_id,parent_org_id FROM organization_relations WHERE child_org_id=ANY($1)
 UNION SELECT t.child,r.parent_org_id FROM tree t JOIN organization_relations r ON r.child_org_id=t.parent)
 SELECT child,parent FROM tree").bind(&orgs).fetch_all(&mut *db).await?;
    for c in &mut credits {
        let parents: Vec<_> = ancestors
            .iter()
            .filter(|(child, _)| c.orgs.contains(child))
            .map(|(_, parent)| *parent)
            .collect();
        c.orgs.extend(parents);
    }
    let mut orgs = orgs;
    orgs.extend(ancestors.iter().map(|(_, parent)| *parent));
    orgs.sort_unstable();
    orgs.dedup();
    let mut ids: Vec<_> = credits
        .iter()
        .flat_map(|c| c.mapped.iter().copied())
        .collect();

    let pattern = key.1.strip_prefix("initial:").map(|v| format!("full:{v}"));
    let local:Vec<(i64,String,Vec<String>,Vec<String>)>=sqlx::query_as("SELECT s.id,name,aliases,ARRAY(SELECT DISTINCT raw_name FROM contributions WHERE scholar_id=s.id AND status='confirmed')
 FROM scholars s WHERE publication_status IN ('candidate','published') AND id IN (SELECT scholar_id FROM scholar_org_memberships WHERE organization_id=ANY($1) AND organization_id NOT BETWEEN 1 AND 5)").bind(&orgs).fetch_all(&mut *db).await?;
    for (id, name, aliases, raw) in local {
        if std::iter::once(name).chain(aliases).chain(raw).any(|n| {
            let k = parse_name(&n).canonical_key;
            k == key.1 || pattern.as_ref().is_some_and(|p| k.starts_with(p))
        }) {
            ids.push(id)
        }
    }
    for org in orgs.into_iter().filter(|o| (1..=5).contains(o)) {
        let prefix = pattern.as_ref().unwrap_or(&key.1);
        for ((o, k), b) in index.buckets.range((org, prefix.clone())..) {
            if *o != org || !k.starts_with(prefix) {
                break;
            }
            if pattern.is_some() || *k == key.1 {
                ids.extend(b.people.iter().map(|i| index.people[*i].id))
            }
        }
        if pattern.is_some()
            && let Some(b) = index.buckets.get(&(org, key.1.clone()))
        {
            ids.extend(b.people.iter().map(|i| index.people[*i].id))
        }
    }
    ids.sort_unstable();
    ids.dedup();
    let mut people = scholars(db, &ids).await?;
    let work_ids: Vec<_> = people
        .iter()
        .flat_map(|s| s.works.iter().copied())
        .chain(credits.iter().map(|c| c.work))
        .collect();
    let works:Vec<Json<Work>>=sqlx::query_scalar("SELECT jsonb_build_object('id',a.id,'kind',a.type,'title',a.title,'keywords',a.keywords,
 'venue',a.venue,'year',a.statistical_year,'details',a.type_details,'topics',ARRAY(SELECT t.name FROM achievement_classifications ac
 JOIN topics t ON t.id=ac.topic_id WHERE ac.achievement_id=a.id ORDER BY t.name))
 FROM achievements a WHERE id=ANY($1) AND publication_status IN ('published','pending_review')")
 .bind(&work_ids).fetch_all(&mut *db).await?;
    let rows: Vec<Byline> = sqlx::query_as(
        "SELECT id,achievement_id,raw_name,scholar_id,
 status='confirmed' AND decision_source IN ('source','human','scholar_self') trusted
 FROM contributions WHERE achievement_id=ANY($1) AND status<>'rejected'",
    )
    .bind(&work_ids)
    .fetch_all(&mut *db)
    .await?;
    let mut authors = HashMap::<_, Vec<_>>::new();
    for row in rows {
        authors.entry(row.achievement_id).or_default().push(row)
    }
    let team = |work: &Work, owner: Option<i64>, credit: Option<i64>| {
        let mut team = Team::default();
        for x in authors.get(&work.id).into_iter().flatten() {
            if Some(x.id) == credit || owner.is_some() && owner == x.scholar_id {
                continue;
            }
            team.add_raw(&x.raw_name);
            if x.trusted {
                team.confirmed.extend(x.scholar_id)
            }
        }
        team
    };
    let works: HashMap<_, _> = works.into_iter().map(|Json(w)| (w.id, w)).collect();
    for s in &mut people {
        for w in s.works.iter().filter_map(|id| works.get(id)) {
            if authors
                .get(&w.id)
                .is_some_and(|a| a.iter().any(|x| x.scholar_id == Some(s.id) && x.trusted))
            {
                let t = team(w, Some(s.id), None);
                s.team.confirmed.extend(t.confirmed);
                s.team.raw.extend(t.raw);
            }
        }
    }
    for c in &mut credits {
        c.team = team(works.get(&c.work).ok_or("缺失署名成果")?, None, Some(c.id))
    }
    Ok(Block {
        org: Some(key.0),
        key: key.1.clone(),
        people,
        credits,
        works,
    })
}

// 放在快照末尾，超时后直接回滚整个只读事务。
pub async fn shared_groups(db: &mut PgConnection) -> Result<Value> {
    sqlx::query("SET LOCAL statement_timeout = '8s'")
        .execute(&mut *db)
        .await?;
    let result=sqlx::query_scalar::<_,i64>("WITH observed AS (
 SELECT id, data_scope, orcid FROM scholars WHERE publication_status IN ('published','candidate') AND orcid IS NOT NULL
 UNION SELECT s.id,s.data_scope,c.evidence->0->>'orcid' FROM contributions c JOIN scholars s ON s.id=c.scholar_id
 WHERE c.status='confirmed' AND s.publication_status IN ('published','candidate') AND c.evidence->0->>'orcid' IS NOT NULL
 ), shared AS (SELECT data_scope,orcid FROM observed WHERE orcid<>'' GROUP BY data_scope,orcid HAVING count(*)>1)
 SELECT count(*) FROM shared").fetch_one(db).await;
    match result {
        Ok(n) => Ok(json!({"status":"completed","shared_raw_orcid_groups":n})),
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("57014") => {
            Ok(json!({"status":"timeout"}))
        }
        Err(e) => Err(e.into()),
    }
}
