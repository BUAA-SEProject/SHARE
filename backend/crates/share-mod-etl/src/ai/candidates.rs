use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use super::{NameMatch, PinyinName, configured_model, normalized_name};
use crate::{
    scholar_input::invalid_input,
    scholar_tx::{Result, db},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CandidateQuery {
    organization_id: Option<Uuid>,
    pair_kind: Option<String>,
    limit: Option<usize>,
}

#[derive(FromRow, Serialize)]
pub(super) struct Scholar {
    #[serde(skip)]
    pub organization_id: Uuid,
    #[serde(skip)]
    organization_name: String,
    #[serde(skip)]
    published: bool,
    pub id: Uuid,
    pub version: i64,
    pub name: String,
    aliases: Vec<String>,
    work_count: i64,
    sample_titles: Vec<String>,
    #[serde(skip)]
    excluded_names: Vec<String>,
}

#[derive(FromRow, Serialize)]
struct Contribution {
    contribution_id: Uuid,
    version: i64,
    raw_name: String,
    role_code: String,
    achievement_id: Uuid,
    achievement_type: String,
    achievement_title: String,
    statistical_year: Option<i32>,
    source_url: Option<String>,
}

#[derive(FromRow)]
pub(super) struct Cluster {
    pub organization_id: Uuid,
    pub raw_name: String,
    pub total: i64,
    pub works: i64,
    pub ids: Vec<Uuid>,
}

#[derive(Serialize)]
struct Candidate<'a> {
    pair_kind: &'static str,
    organization_id: Uuid,
    organization_name: &'a str,
    match_reason: &'static str,
    rule_score: f64,
    primary_scholar: &'a Scholar,
    secondary_scholar: Option<&'a Scholar>,
    unlinked_count: usize,
    unlinked_contributions: Vec<&'a Contribution>,
}

impl<'a> Candidate<'a> {
    fn new(
        primary: &'a Scholar,
        secondary: Option<&'a Scholar>,
        cluster: Option<&Cluster>,
        (reason, score): NameMatch,
        samples: &'a HashMap<Uuid, Contribution>,
    ) -> Self {
        Self {
            pair_kind: if secondary.is_some() {
                "scholar_merge"
            } else {
                "contribution_link"
            },
            organization_id: primary.organization_id,
            organization_name: &primary.organization_name,
            match_reason: reason,
            rule_score: score,
            primary_scholar: primary,
            secondary_scholar: secondary,
            unlinked_count: cluster.map_or(0, |c| c.total as usize),
            unlinked_contributions: cluster
                .into_iter()
                .flat_map(|c| &c.ids)
                .filter_map(|id| samples.get(id))
                .collect(),
        }
    }
}

// 先去掉同一成果在同一机构下的多个角色，再统计署名数量。样本上限不影响总数和批处理范围。
pub(super) async fn clusters(
    pool: &PgPool,
    org: Option<Uuid>,
    names: &[String],
    min: i64,
    limit: Option<i64>,
) -> Result<Vec<Cluster>> {
    sqlx::query_as(r#"
        WITH unresolved AS (
            SELECT DISTINCT COALESCE(c.affiliation_org_id,ao.organization_id) AS org_id,
                   c.id,c.public_id,c.raw_name,c.achievement_id
            FROM contributions c JOIN achievements a ON a.id=c.achievement_id
            LEFT JOIN achievement_organizations ao ON ao.achievement_id=a.id AND c.affiliation_org_id IS NULL
            WHERE c.scholar_id IS NULL AND c.status='unresolved'
              AND a.data_scope='real' AND a.publication_status='published'
              AND (cardinality($2::text[])=0 OR a.type IN ('patent','project','award'))
              AND c.raw_name COLLATE "C" ~ '[一-鿿㐀-䶿]'
        )
        SELECT o.public_id AS organization_id,u.raw_name,count(*) total,count(DISTINCT u.achievement_id) works,
               (array_agg(u.public_id ORDER BY u.id DESC))[1:50] ids
        FROM unresolved u JOIN organizations o ON o.id=u.org_id AND o.status='active'
        WHERE ($1::uuid IS NULL OR o.public_id=$1)
          AND (cardinality($2)=0 OR o.canonical_name=ANY($2))
        GROUP BY o.public_id,u.raw_name HAVING count(*)>=$3
        ORDER BY total DESC,o.public_id,u.raw_name LIMIT $4
    "#).bind(org).bind(names).bind(min).bind(limit).fetch_all(pool).await.map_err(db)
}

const SCHOLARS: &str = r#"
    SELECT o.public_id AS organization_id,o.canonical_name AS organization_name,
           s.public_id AS id,s.version,s.name,s.aliases,s.publication_status='published' AS published,
           p.work_count,ARRAY(
               SELECT a.title::text FROM achievements a WHERE a.id=ANY(p.works)
               ORDER BY a.statistical_year DESC NULLS LAST,a.id LIMIT 3
           ) AS sample_titles,ARRAY(
               SELECT lower(btrim(e.raw_name)) FROM disambiguation_exclusions e
               WHERE e.pair_kind='contribution_link' AND e.primary_scholar_id=s.id
                 AND e.organization_id=o.id AND e.raw_name IS NOT NULL
           ) AS excluded_names
    FROM candidates p JOIN scholars s ON s.id=p.scholar_id
    JOIN organizations o ON o.id=p.org_id
    ORDER BY p.work_count DESC,p.org_id,p.scholar_id
"#;

pub(super) async fn link_scholars(
    pool: &PgPool,
    groups: &[Cluster],
    published_only: bool,
) -> Result<Vec<Scholar>> {
    let keys: HashSet<_> = groups
        .iter()
        .filter_map(|g| PinyinName::from_han(&g.raw_name).map(|py| (g.organization_id, py)))
        .flat_map(|(org, py)| py.keys().into_iter().map(move |key| (org, key)))
        .collect();
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let (orgs, keys): (Vec<_>, Vec<_>) = keys.into_iter().unzip();
    let sql = format!(
        r#"
        WITH candidates AS (
            SELECT o.id org_id,s.id scholar_id,count(DISTINCT a.id) work_count,array_agg(a.id) works
            FROM unnest($1::uuid[],$2::text[]) k(org,key)
            JOIN organizations o ON o.public_id=k.org
            JOIN scholars s ON regexp_replace(lower(s.name COLLATE "C"),'[^a-z]','','g')=k.key
            JOIN contributions c ON c.scholar_id=s.id AND c.status='confirmed'
            JOIN achievements a ON a.id=c.achievement_id
            LEFT JOIN achievement_organizations ao ON ao.achievement_id=a.id AND c.affiliation_org_id IS NULL
            WHERE s.data_scope='real' AND s.publication_status IN ('published','candidate')
              AND (NOT $3::boolean OR s.publication_status='published')
              AND a.data_scope='real' AND a.publication_status='published'
              AND COALESCE(c.affiliation_org_id,ao.organization_id)=o.id
            GROUP BY o.id,s.id
        ) {SCHOLARS}"#
    );
    sqlx::query_as(&sql)
        .bind(orgs)
        .bind(keys)
        .bind(published_only)
        .fetch_all(pool)
        .await
        .map_err(db)
}

pub(super) async fn merge_scholars(
    pool: &PgPool,
    org: Option<Uuid>,
    names: &[String],
    limit: Option<i64>,
) -> Result<Vec<Scholar>> {
    // 批处理只比较同机构同名学者。页面还需跨语种配对，直接从活跃学者中取样。
    let same_name = if names.is_empty() {
        "SELECT * FROM active"
    } else {
        "SELECT * FROM (SELECT active.*,count(*) OVER (PARTITION BY org_id,normalized_name) AS peers FROM active) p WHERE peers>1"
    };
    let sql = format!(
        r#"
        WITH active AS (
            SELECT o.id org_id,s.id scholar_id,s.normalized_name,count(DISTINCT a.id) work_count,array_agg(a.id) works
            FROM contributions c JOIN scholars s ON s.id=c.scholar_id
            JOIN achievements a ON a.id=c.achievement_id
            LEFT JOIN achievement_organizations ao ON ao.achievement_id=a.id AND c.affiliation_org_id IS NULL
            JOIN organizations o ON o.id=COALESCE(c.affiliation_org_id,ao.organization_id) AND o.status='active'
            WHERE c.status='confirmed' AND s.data_scope='real'
              AND (s.publication_status='published' OR (cardinality($2::text[])=0 AND s.publication_status='candidate'))
              AND a.data_scope='real' AND a.publication_status='published'
              AND ($1::uuid IS NULL OR o.public_id=$1) AND (cardinality($2)=0 OR o.canonical_name=ANY($2))
            GROUP BY o.id,s.id
        ), candidates AS (
            {same_name}
            ORDER BY work_count DESC,org_id,scholar_id LIMIT $3
        ) {SCHOLARS}"#
    );
    sqlx::query_as(&sql)
        .bind(org)
        .bind(names)
        .bind(limit)
        .fetch_all(pool)
        .await
        .map_err(db)
}

pub(super) async fn excluded_pairs(pool: &PgPool) -> Result<HashSet<(Uuid, Uuid)>> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT least(s.public_id,t.public_id),greatest(s.public_id,t.public_id)
        FROM disambiguation_exclusions e JOIN scholars s ON s.id=e.primary_scholar_id
        JOIN scholars t ON t.id=e.secondary_scholar_id WHERE e.pair_kind='scholar_merge'",
    )
    .fetch_all(pool)
    .await
    .map_err(db)?;
    Ok(rows.into_iter().collect())
}

pub(super) struct NameIndex<'a>(HashMap<(Uuid, String), Vec<&'a Scholar>>);
impl<'a> NameIndex<'a> {
    pub fn new(scholars: &'a [Scholar]) -> Self {
        let mut index = Self(HashMap::new());
        for s in scholars {
            let key = normalized_name(&s.name);
            if !key.is_empty() {
                index.0.entry((s.organization_id, key)).or_default().push(s);
            }
        }
        index
    }

    fn pinyin(&self, org: Uuid, name: &str) -> Vec<(&'a Scholar, NameMatch)> {
        let Some(py) = PinyinName::from_han(name) else {
            return vec![];
        };
        py.keys()
            .into_iter()
            .filter_map(|key| self.0.get(&(org, key)))
            .flatten()
            .filter_map(|&s| py.matches(&s.name).map(|m| (s, m)))
            .collect()
    }

    pub fn links(&self, g: &Cluster) -> Vec<(&'a Scholar, NameMatch)> {
        let raw = g.raw_name.trim().to_lowercase();
        let mut results = self.pinyin(g.organization_id, &g.raw_name);
        results.retain(|(s, _)| !s.excluded_names.contains(&raw));
        results.sort_by(|(a, x), (b, y)| y.1.total_cmp(&x.1).then(b.work_count.cmp(&a.work_count)));
        results
    }

    pub fn pairs(
        &self,
        scholars: &'a [Scholar],
        mut seen: HashSet<(Uuid, Uuid)>,
        exact_only: bool,
        limit: usize,
    ) -> Vec<(&'a Scholar, &'a Scholar, NameMatch)> {
        let mut items = Vec::new();
        for s in scholars {
            let exact = self
                .0
                .get(&(s.organization_id, normalized_name(&s.name)))
                .into_iter()
                .flatten()
                .filter(|other| !exact_only || other.name == s.name)
                .map(|&other| (other, ("exact_name", 0.85)));
            let cross = if exact_only {
                vec![]
            } else {
                self.pinyin(s.organization_id, &s.name)
            };
            for (other, reason) in exact.chain(cross) {
                if s.id == other.id || !seen.insert((s.id.min(other.id), s.id.max(other.id))) {
                    continue;
                }
                let (a, b) = if (other.work_count, other.published) > (s.work_count, s.published) {
                    (other, s)
                } else {
                    (s, other)
                };
                items.push((a, b, reason));
                if exact_only && items.len() >= limit {
                    return items;
                }
            }
        }
        items.sort_by(|(a, _, x), (b, _, y)| {
            y.1.total_cmp(&x.1).then(b.work_count.cmp(&a.work_count))
        });
        items.truncate(limit);
        items
    }
}

async fn samples(pool: &PgPool, ids: &[Uuid]) -> Result<HashMap<Uuid, Contribution>> {
    let rows:Vec<Contribution>=sqlx::query_as(
        "SELECT c.public_id AS contribution_id,c.version,c.raw_name,c.role_code,
               a.public_id AS achievement_id,a.type AS achievement_type,a.title AS achievement_title,
               a.statistical_year::int AS statistical_year,
               (SELECT r.source_url FROM source_records r
                WHERE r.achievement_id=a.id AND r.data_scope='real' AND r.source_url IS NOT NULL
                ORDER BY (c.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))) DESC,
                         r.id DESC LIMIT 1) AS source_url
        FROM contributions c JOIN achievements a ON a.id=c.achievement_id
        WHERE c.public_id=ANY($1) AND c.status='unresolved' AND c.scholar_id IS NULL
          AND a.data_scope='real' AND a.publication_status='published'")
        .bind(ids).fetch_all(pool).await.map_err(db)?;
    Ok(rows
        .into_iter()
        .map(|mut c| {
            c.source_url = c
                .source_url
                .filter(|url| crate::scholar_input::public_host(url).is_some());
            (c.contribution_id, c)
        })
        .collect())
}

pub(crate) async fn list(pool: &PgPool, query: CandidateQuery) -> Result<Value> {
    let limit = query.limit.unwrap_or(30).clamp(1, 100);
    let size = Some((limit * 20).max(100) as i64);
    let kind = query.pair_kind.as_deref();
    if !matches!(kind, None | Some("scholar_merge" | "contribution_link")) {
        return Err(invalid_input("候选类型无效"));
    }
    let links = async {
        if kind == Some("scholar_merge") {
            return Result::Ok(Vec::new());
        }
        let groups = clusters(pool, query.organization_id, &[], 1, size).await?;
        let scholars = link_scholars(pool, &groups, false).await?;
        let index = NameIndex::new(&scholars);
        let hits: Vec<_> = groups
            .iter()
            .flat_map(|g| index.links(g).into_iter().map(move |(s, m)| (g, s, m)))
            .take(limit)
            .collect();
        let ids: Vec<_> = hits
            .iter()
            .flat_map(|(g, _, _)| g.ids.iter().copied())
            .collect();
        let rows = samples(pool, &ids).await?;
        Ok(hits
            .into_iter()
            .map(|(g, s, m)| Candidate::new(s, None, Some(g), m, &rows))
            .filter(|c| !c.unlinked_contributions.is_empty())
            .map(|c| json!(c))
            .collect::<Vec<_>>())
    };
    let merges = async {
        if kind == Some("contribution_link") {
            return Result::Ok(Vec::new());
        }
        let (scholars, excluded) = tokio::try_join!(
            merge_scholars(pool, query.organization_id, &[], size),
            excluded_pairs(pool)
        )?;
        let index = NameIndex::new(&scholars);
        let rows = HashMap::new();
        Ok(index
            .pairs(&scholars, excluded, false, limit)
            .into_iter()
            .map(|(s, t, m)| json!(Candidate::new(s, Some(t), None, m, &rows)))
            .collect::<Vec<_>>())
    };
    let (links, merges): (Vec<Value>, Vec<Value>) = tokio::try_join!(links, merges)?;
    let mut items = Vec::new();
    let mut links = links.into_iter();
    let mut merges = merges.into_iter();
    while items.len() < limit {
        let before = items.len();
        items.extend(links.next());
        items.extend(merges.next());
        if before == items.len() {
            break;
        }
    }
    items.truncate(limit);
    let model = configured_model();
    Ok(json!({"ai_configured":model.is_some(),"model":model,"items":items}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn invalid_pair_kind_is_rejected_before_querying() {
        let pool = sqlx::postgres::PgPoolOptions::new().connect_lazy_with(Default::default());
        let query = serde_json::from_value(json!({"pair_kind":"invalid"})).unwrap();
        assert_eq!(
            list(&pool, query).await.unwrap_err().to_response("").code,
            "INVALID_INPUT"
        );
        assert!(serde_json::from_value::<CandidateQuery>(json!({"extra":1})).is_err());
    }

    #[test]
    fn ranks_within_institution_and_groups_unlinked_rows() {
        let scholar = |id, org, name: &str, work_count| Scholar {
            organization_id: Uuid::from_u128(org),
            organization_name: "甲大学".into(),
            published: true,
            id: Uuid::from_u128(id),
            name: name.into(),
            version: 2,
            work_count,
            aliases: vec!["别名".into()],
            excluded_names: vec![],
            sample_titles: Vec::new(),
        };
        let mut scholars = [
            scholar(1, 1, "张大义", 5),
            scholar(2, 1, "Dayi Zhang", 2),
            scholar(3, 1, "D. Zhang", 7),
            scholar(4, 2, "Dayi Zhang", 8),
            scholar(5, 3, "孙明", 2),
            scholar(6, 3, "孙 明", 3),
            scholar(1, 4, "张大义", 1),
            scholar(2, 4, "Dayi Zhang", 3),
        ];
        let g = Cluster {
            organization_id: scholars[0].organization_id,
            raw_name: "张大义".into(),
            total: 177,
            works: 177,
            ids: vec![],
        };
        let index = NameIndex::new(&scholars);
        let links = index.links(&g);
        assert_eq!(links.len(), 2);
        let rows = HashMap::new();
        let item = Candidate::new(links[0].0, None, Some(&g), links[0].1, &rows);
        assert_eq!(item.unlinked_count, 177);
        assert_eq!(item.primary_scholar.id, scholars[1].id);
        assert_eq!(json!(item)["primary_scholar"]["aliases"], json!(["别名"]));
        let pairs = index.pairs(&scholars, HashSet::new(), false, 10);
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0].0.work_count, 5);
        assert_eq!(pairs[1].2.0, "exact_name");
        assert_eq!(pairs[2].2.0, "initial_match");
        assert_eq!(
            index
                .pairs(
                    &scholars,
                    HashSet::from([(scholars[0].id, scholars[1].id)]),
                    false,
                    10
                )
                .len(),
            2
        );
        scholars[1].excluded_names.push("张大义".into());
        assert_eq!(NameIndex::new(&scholars).links(&g).len(), 1);
    }
}
