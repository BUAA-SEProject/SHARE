use super::{PinyinName, configured_model, name_match, normalized_name};
use crate::scholar_tx::{Result, db, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection, PgPool};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CandidateQuery {
    organization_id: Option<Uuid>,
    #[serde(alias = "pair_kind")]
    kind: Option<String>,
    q: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

// 显式署名单位优先。仅缺失单位时才允许使用成果单位。
pub(super) const SCOPE:&str="(c.affiliation_org_id=o.id OR (c.affiliation_org_id IS NULL AND EXISTS (
    SELECT FROM achievement_organizations ao WHERE ao.achievement_id=c.achievement_id AND ao.organization_id=o.id)))";

// 扫描全库时先枚举每条署名可能的机构，再按同一条件核对，避免遍历机构笛卡尔积。
const ORGS: &str = "JOIN LATERAL (
    SELECT c.affiliation_org_id AS org_id WHERE c.affiliation_org_id IS NOT NULL
    UNION SELECT ao.organization_id FROM achievement_organizations ao
      WHERE c.affiliation_org_id IS NULL AND ao.achievement_id=c.achievement_id
) scope ON true JOIN organizations o ON o.id=scope.org_id";

pub(super) async fn validate_scope(pool: &PgPool, org: Uuid, ids: &[Uuid]) -> Result<()> {
    let count: i64 = sqlx::query_scalar(&format!(
        "SELECT count(*) FROM contributions c JOIN organizations o ON {SCOPE}
       WHERE o.public_id=$1 AND o.status='active' AND c.public_id=ANY($2)"
    ))
    .bind(org)
    .bind(ids)
    .fetch_one(pool)
    .await
    .map_err(db)?;
    if count != ids.len() as i64 {
        return Err(invalid("署名不属于指定机构"));
    }
    Ok(())
}

#[derive(FromRow, Serialize, Deserialize, Clone, Debug)]
pub(super) struct Scholar {
    pub id: Uuid,
    pub version: i64,
    pub name: String,
    pub aliases: Vec<String>,
    pub work_count: i64,
    sample_titles: Vec<String>,
    #[serde(skip)]
    excluded_names: Vec<String>,
    #[sqlx(default)]
    pub match_reason: String,
}

#[derive(FromRow)]
struct Member {
    organization_id: Uuid,
    organization_name: String,
    #[sqlx(flatten)]
    scholar: Scholar,
}

#[derive(Serialize, Deserialize, Clone, Debug, FromRow)]
pub(super) struct Credit {
    pub contribution_id: Uuid,
    pub version: i64,
    pub achievement_id: Uuid,
    pub achievement_version: i64,
    pub achievement_type: String,
    achievement_title: String,
    statistical_year: Option<i32>,
    role_code: String,
    #[serde(skip)]
    mapped: Vec<Uuid>,
    #[sqlx(json)]
    pub review_versions: HashMap<Uuid, i64>,
}

#[derive(FromRow)]
struct Unlinked {
    organization_id: Uuid,
    organization_name: String,
    raw_name: String,
    normalized: String,
    #[sqlx(flatten)]
    credit: Credit,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub(super) struct Card {
    pub organization_id: Uuid,
    pub organization_name: String,
    pub raw_name: String,
    pub credits: Vec<Credit>,
    pub candidates: Vec<Scholar>,
    pub pair: bool,
    pub review: Option<super::reviews::Case>,
}

impl Card {
    pub fn key(&self) -> String {
        if let Some(case) = &self.review {
            return format!("review_case:{}", case.id);
        }
        if self.pair {
            let (a, b) = (self.candidates[0].id, self.candidates[1].id);
            format!(
                "scholar_pair:{}:{}:{}",
                self.organization_id,
                a.min(b),
                a.max(b)
            )
        } else {
            format!(
                "contribution_group:{}:{}",
                self.organization_id,
                self.raw_name.trim().to_lowercase()
            )
        }
    }

    pub fn sample_ids(&self) -> Vec<Uuid> {
        self.credits
            .iter()
            .take(50)
            .map(|c| c.contribution_id)
            .collect()
    }

    fn matches(&self, q: &str) -> bool {
        self.organization_name.to_lowercase().contains(q)
            || self.raw_name.to_lowercase().contains(q)
            || self
                .credits
                .iter()
                .any(|c| c.achievement_title.to_lowercase().contains(q))
            || self.candidates.iter().any(|s| {
                std::iter::once(&s.name)
                    .chain(&s.aliases)
                    .any(|n| n.to_lowercase().contains(q))
            })
    }

    fn public(&self) -> Value {
        let kind = if self.pair {
            "scholar_merge"
        } else {
            "contribution_link"
        };
        let mut value = json!({"kind":kind,"pair_kind":kind,"group_key":self.key(),
            "organization_id":self.organization_id,"organization_name":self.organization_name});
        if self.pair {
            value["primary_scholar"] = json!(self.candidates[0]);
            value["secondary_scholar"] = json!(self.candidates[1]);
            value["match_reason"] = json!(self.candidates[1].match_reason);
        } else {
            let mut counts = HashMap::new();
            let mut works = HashSet::new();
            for c in &self.credits {
                if works.insert(c.achievement_id) {
                    *counts.entry(&c.achievement_type).or_insert(0) += 1;
                }
            }
            value["raw_name"] = json!(self.raw_name);
            value["contribution_count"] = json!(self.credits.len());
            value["work_type_counts"] = json!(counts);
            value["sample_works"] = json!(&self.credits[..self.credits.len().min(50)]);
            value["contribution_ids"] = json!(self.sample_ids());
            value["candidates"] = json!(self.candidates);
        }
        value
    }
}

pub(super) struct Catalog {
    members: HashMap<(Uuid, Uuid), Member>,
    names: HashMap<(Uuid, String), HashSet<Uuid>>,
}

impl Catalog {
    fn new(rows: Vec<Member>) -> Self {
        let mut catalog = Self {
            members: HashMap::new(),
            names: HashMap::new(),
        };
        for row in rows {
            let s = &row.scholar;
            for name in std::iter::once(&s.name).chain(&s.aliases) {
                for key in std::iter::once(normalized_name(name)).chain(
                    PinyinName::from_han(name)
                        .into_iter()
                        .flat_map(|py| py.keys()),
                ) {
                    catalog
                        .names
                        .entry((row.organization_id, key))
                        .or_default()
                        .insert(s.id);
                }
            }
            catalog.members.insert((row.organization_id, s.id), row);
        }
        catalog
    }

    pub async fn load(conn: &mut PgConnection, org: Option<Uuid>) -> Result<Self> {
        let sql=format!("WITH memberships AS (
          SELECT o.id org_id,s.id scholar_id,array_agg(DISTINCT a.id) works
          FROM contributions c JOIN scholars s ON s.id=c.scholar_id JOIN achievements a ON a.id=c.achievement_id
          {ORGS}
          WHERE {SCOPE} AND c.status='confirmed' AND o.status='active' AND ($1::uuid IS NULL OR o.public_id=$1)
          AND s.data_scope='real' AND s.publication_status IN ('published','candidate')
          AND a.data_scope='real' AND a.publication_status='published' GROUP BY o.id,s.id
        )
        SELECT o.public_id organization_id,o.canonical_name organization_name,s.public_id id,s.name,s.version,s.aliases,
          cardinality(m.works)::bigint work_count,ARRAY(SELECT a.title::text FROM achievements a WHERE a.id=ANY(m.works)
              ORDER BY a.statistical_year DESC NULLS LAST,a.id LIMIT 3) sample_titles,
          ARRAY(SELECT lower(btrim(e.raw_name)) FROM disambiguation_exclusions e
              WHERE e.primary_scholar_id=s.id AND e.organization_id=o.id AND e.pair_kind='contribution_link') excluded_names
        FROM memberships m JOIN scholars s ON s.id=m.scholar_id JOIN organizations o ON o.id=m.org_id");
        Ok(Self::new(
            sqlx::query_as(&sql)
                .bind(org)
                .fetch_all(conn)
                .await
                .map_err(db)?,
        ))
    }

    pub fn populate(&self, g: &mut Card, extra: &[Uuid]) {
        let raw = g.raw_name.trim().to_lowercase();
        let mapped: HashSet<_> = g
            .credits
            .iter()
            .flat_map(|c| c.mapped.iter().copied())
            .collect();
        let mut ids = mapped.clone();
        ids.extend(extra);
        for key in std::iter::once(normalized_name(&raw)).chain(
            PinyinName::from_han(&raw)
                .into_iter()
                .flat_map(|py| py.keys()),
        ) {
            if let Some(hits) = self.names.get(&(g.organization_id, key)) {
                ids.extend(hits);
            }
        }
        for id in ids {
            let Some(row) = self.members.get(&(g.organization_id, id)) else {
                continue;
            };
            let s = &row.scholar;
            if s.excluded_names.contains(&raw) {
                continue;
            }
            let reason = if mapped.contains(&id) {
                "source_mapping"
            } else if let Some((reason, _)) = name_match(&raw, &s.name) {
                reason
            } else if s.aliases.iter().any(|a| name_match(&raw, a).is_some()) {
                "alias"
            } else if extra.contains(&id) {
                "review_candidate"
            } else {
                continue;
            };
            let mut candidate = s.clone();
            candidate.match_reason = reason.into();
            candidate.excluded_names.clear();
            g.candidates.push(candidate);
        }
        g.candidates
            .sort_by_key(|s| (std::cmp::Reverse(s.work_count), s.id));
    }

    pub async fn groups(&self, conn: &mut PgConnection, org: Option<Uuid>) -> Result<Vec<Card>> {
        let sql = format!(
            "SELECT o.public_id organization_id,o.canonical_name organization_name,
            btrim(c.raw_name) raw_name,lower(btrim(c.raw_name)) normalized,{CREDIT}
            FROM contributions c JOIN achievements a ON a.id=c.achievement_id {ORGS}
            WHERE {SCOPE} AND c.status='unresolved' AND c.scholar_id IS NULL AND a.data_scope='real'
            AND a.publication_status='published' AND a.type IN ('patent','project','award')
            AND o.status='active' AND ($1::uuid IS NULL OR o.public_id=$1)
            ORDER BY o.public_id,normalized,c.id DESC"
        );
        let rows: Vec<Unlinked> = sqlx::query_as(&sql)
            .bind(org)
            .fetch_all(conn)
            .await
            .map_err(db)?;
        let mut groups = Vec::new();
        for chunk in rows
            .chunk_by(|a, b| a.organization_id == b.organization_id && a.normalized == b.normalized)
        {
            let first = &chunk[0];
            let mut card = Card {
                organization_id: first.organization_id,
                organization_name: first.organization_name.clone(),
                raw_name: first.raw_name.clone(),
                credits: chunk.iter().map(|r| r.credit.clone()).collect(),
                candidates: vec![],
                pair: false,
                review: None,
            };
            self.populate(&mut card, &[]);
            groups.push(card);
        }
        groups.sort_by_key(|c| std::cmp::Reverse(c.credits.len()));
        Ok(groups)
    }

    pub async fn pairs(&self, conn: &mut PgConnection) -> Result<Vec<Card>> {
        let (orgs, ids): (Vec<_>, Vec<_>) = self.members.keys().copied().unzip();
        let pairs:Vec<(Uuid,Uuid,Uuid,String)>=sqlx::query_as("
        WITH members AS (
            SELECT m.org,s.id,s.public_id,s.normalized_name,s.name,s.aliases
            FROM unnest($1::uuid[],$2::uuid[]) m(org,uid) JOIN scholars s ON s.public_id=m.uid
        ), hits AS (
            SELECT s.org,s.id a,t.id b,1 priority FROM members s JOIN members t
              ON t.org=s.org AND t.normalized_name=s.normalized_name AND t.id>s.id
            UNION ALL
            SELECT s.org,s.id,t.id,2 FROM members s JOIN scholars t
              ON public.share_sorted_latin_tokens(t.name)=public.share_sorted_latin_tokens(s.name)
              AND t.data_scope='real' AND t.publication_status IN ('published','candidate') AND t.id>s.id
              AND t.name ~ '^[a-zA-Z .,-]+$' AND s.name ~ '^[a-zA-Z .,-]+$'
              JOIN members n ON n.org=s.org AND n.id=t.id
            UNION ALL
            SELECT s.org,least(s.id,t.id),greatest(s.id,t.id),3 FROM members s
              CROSS JOIN LATERAL unnest(s.aliases) alias(name)
              JOIN members t ON t.normalized_name=lower(btrim(alias.name)) AND s.org=t.org AND s.id<>t.id
        )
        SELECT h.org,s.public_id,t.public_id,CASE min(h.priority) WHEN 1 THEN 'exact_name'
            WHEN 2 THEN 'reversed_name' ELSE 'alias' END
        FROM hits h JOIN scholars s ON s.id=h.a JOIN scholars t ON t.id=h.b
        WHERE NOT EXISTS(SELECT FROM disambiguation_exclusions e WHERE e.pair_kind='scholar_merge'
            AND least(e.primary_scholar_id,e.secondary_scholar_id)=h.a
            AND greatest(e.primary_scholar_id,e.secondary_scholar_id)=h.b)
        GROUP BY h.org,s.id,t.id ORDER BY h.org,s.id,t.id").bind(orgs).bind(ids).fetch_all(conn).await.map_err(db)?;
        // 星形拓扑缩减：同一机构同一连通同名簇（如 18 个分身）只保留作品最多的主候选为枢纽，
        // 把 O(k^2) 配对压缩为 O(k)，按影响力降序优先合并高频学者，大幅减少版本冲突与 Token 消耗。
        let mut parent: HashMap<(Uuid, Uuid), Uuid> = HashMap::new();
        fn find_root(parent: &mut HashMap<(Uuid, Uuid), Uuid>, org: Uuid, id: Uuid) -> Uuid {
            let mut cur = id;
            while let Some(&p) = parent.get(&(org, cur)) {
                if p == cur {
                    break;
                }
                cur = p;
            }
            let mut node = id;
            while let Some(&p) = parent.get(&(org, node)) {
                if p == cur {
                    break;
                }
                parent.insert((org, node), cur);
                node = p;
            }
            cur
        }
        for &(org, a, b, _) in &pairs {
            parent.entry((org, a)).or_insert(a);
            parent.entry((org, b)).or_insert(b);
            let ra = find_root(&mut parent, org, a);
            let rb = find_root(&mut parent, org, b);
            if ra != rb {
                parent.insert((org, rb), ra);
            }
        }
        type PairEdge = (Uuid, Uuid, String);
        let mut components: HashMap<(Uuid, Uuid), Vec<PairEdge>> = HashMap::new();
        for (org, a, b, reason) in pairs {
            let root = find_root(&mut parent, org, a);
            components.entry((org, root)).or_default().push((a, b, reason));
        }

        let mut cards = Vec::new();
        for ((org, _), edges) in components {
            let mut members_in_comp: HashSet<Uuid> = HashSet::new();
            for &(a, b, _) in &edges {
                members_in_comp.insert(a);
                members_in_comp.insert(b);
            }
            let Some(&hub) = members_in_comp
                .iter()
                .max_by_key(|&&id| (self.members[&(org, id)].scholar.work_count, std::cmp::Reverse(id)))
            else {
                continue;
            };
            let mut hub_edges: Vec<(Uuid, String)> = Vec::new();
            let mut covered: HashSet<Uuid> = HashSet::from([hub]);
            for (a, b, reason) in &edges {
                let other = if *a == hub {
                    Some(*b)
                } else if *b == hub {
                    Some(*a)
                } else {
                    None
                };
                if let Some(o) = other
                    && covered.insert(o)
                {
                    hub_edges.push((o, reason.clone()));
                }
            }
            // 若枢纽与某个节点已被人工排除、该节点仅与其他节点相连，保留其直接边。
            for (a, b, reason) in edges {
                if !covered.contains(&a) && !covered.contains(&b) {
                    covered.insert(a);
                    covered.insert(b);
                    let (first_id, second_id) =
                        if self.members[&(org, a)].scholar.work_count >= self.members[&(org, b)].scholar.work_count {
                            (a, b)
                        } else {
                            (b, a)
                        };
                    let first = &self.members[&(org, first_id)];
                    let mut candidates = vec![
                        first.scholar.clone(),
                        self.members[&(org, second_id)].scholar.clone(),
                    ];
                    for s in &mut candidates {
                        s.excluded_names.clear();
                        s.match_reason = reason.clone();
                    }
                    cards.push(Card {
                        organization_id: org,
                        organization_name: first.organization_name.clone(),
                        raw_name: format!("{} / {}", candidates[0].name, candidates[1].name),
                        credits: vec![],
                        candidates,
                        pair: true,
                        review: None,
                    });
                }
            }
            for (other, reason) in hub_edges {
                let first = &self.members[&(org, hub)];
                let mut candidates = vec![
                    first.scholar.clone(),
                    self.members[&(org, other)].scholar.clone(),
                ];
                for s in &mut candidates {
                    s.excluded_names.clear();
                    s.match_reason = reason.clone();
                }
                cards.push(Card {
                    organization_id: org,
                    organization_name: first.organization_name.clone(),
                    raw_name: format!("{} / {}", candidates[0].name, candidates[1].name),
                    credits: vec![],
                    candidates,
                    pair: true,
                    review: None,
                });
            }
        }
        cards.sort_by_key(|c| {
            let weight: i64 = c.candidates.iter().map(|s| s.work_count).sum();
            (std::cmp::Reverse(weight), c.organization_id, c.candidates[0].id, c.candidates[1].id)
        });
        Ok(cards)
    }
}

pub(super) const CREDIT:&str="c.public_id contribution_id,c.version,c.role_code,a.public_id achievement_id,
    a.version achievement_version,a.type achievement_type,a.title achievement_title,a.statistical_year::int statistical_year,
    (SELECT coalesce(jsonb_object_agg(rc.public_id::text,rc.version),'{}'::jsonb) FROM review_cases rc
        WHERE rc.target_type='contribution' AND rc.target_public_id=c.public_id AND rc.status='open') review_versions,
    ARRAY(SELECT s.public_id FROM scholar_source_mappings m JOIN scholars s ON s.id=m.scholar_id
        JOIN source_records r ON r.source_id=m.source_id AND r.achievement_id=c.achievement_id
        WHERE m.status='active' AND m.external_author_key=c.source_author_key
          AND (c.evidence='[]'::jsonb OR c.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id)))) mapped";

pub(crate) async fn list(pool: &PgPool, query: CandidateQuery) -> Result<Value> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let offset = query.offset.unwrap_or_default();
    let kind = query.kind.as_deref().unwrap_or("all");
    if !matches!(kind, "all" | "contribution_link" | "scholar_merge") {
        return Err(invalid("候选类型无效"));
    }
    let mut conn = pool.acquire().await.map_err(db)?;
    let catalog = Catalog::load(&mut conn, query.organization_id).await?;
    let mut cards = vec![];
    if kind != "scholar_merge" {
        cards = catalog.groups(&mut conn, query.organization_id).await?;
    }
    if kind != "contribution_link" {
        cards.extend(catalog.pairs(&mut conn).await?);
    }
    let q = query.q.unwrap_or_default().trim().to_lowercase();
    cards.retain(|c| !c.candidates.is_empty() && (q.is_empty() || c.matches(&q)));
    let items: Vec<_> = cards
        .iter()
        .skip(offset)
        .take(limit)
        .map(Card::public)
        .collect();
    let model = configured_model();
    Ok(
        json!({"ai_configured":model.is_some(),"model":model,"total":cards.len(),"offset":offset,"limit":limit,"items":items}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_unknown_filters_before_querying() {
        let pool = sqlx::postgres::PgPoolOptions::new().connect_lazy_with(Default::default());
        let query = serde_json::from_value(json!({"pair_kind":"invalid"})).unwrap();
        assert_eq!(
            list(&pool, query).await.unwrap_err().to_response("").code,
            "INVALID_INPUT"
        );
        assert!(serde_json::from_value::<CandidateQuery>(json!({"extra":1})).is_err());
    }

    #[test]
    fn one_card_contains_all_matches_in_scope() {
        let org = Uuid::from_u128(1);
        let member = |id, org, name: &str, alias: &str, exclude: bool| Member {
            organization_id: org,
            organization_name: "甲大学".into(),
            scholar: Scholar {
                id: Uuid::from_u128(id),
                work_count: id as i64,
                name: name.into(),
                version: 1,
                aliases: vec![alias.into()],
                sample_titles: vec![],
                match_reason: String::new(),
                excluded_names: if exclude {
                    vec!["张大义".into()]
                } else {
                    vec![]
                },
            },
        };
        let index = Catalog::new(vec![
            member(1, org, "张大义", "Dayi Zhang", false),
            member(2, org, "Dayi Zhang", "张大义", false),
            member(3, org, "Zhang Dayi", "", false),
            member(4, org, "其他姓名", "张大义", false),
            member(5, org, "D. Zhang", "", true),
            member(6, Uuid::from_u128(2), "Dayi Zhang", "", false),
            member(7, org, "来源确认姓名", "", false),
        ]);
        let mut card = Card {
            organization_id: org,
            organization_name: "甲大学".into(),
            raw_name: "张大义".into(),
            credits: vec![Credit {
                contribution_id: Uuid::new_v4(),
                version: 1,
                achievement_id: Uuid::new_v4(),
                achievement_version: 2,
                achievement_type: "patent".into(),
                achievement_title: "成果".into(),
                statistical_year: None,
                role_code: "inventor".into(),
                mapped: vec![Uuid::from_u128(7)],
                review_versions: HashMap::new(),
            }],
            candidates: vec![],
            pair: false,
            review: None,
        };
        index.populate(&mut card, &[]);
        let dto = card.public();
        assert_eq!(dto["work_type_counts"]["patent"], 1);
        assert_eq!(dto["contribution_count"], 1);
        assert_eq!(dto["candidates"].as_array().unwrap().len(), 5);
        assert_eq!(dto["candidates"][0]["match_reason"], "source_mapping");
        assert!(card.matches("dayi"));
        let restored: Card = serde_json::from_value(json!(card)).unwrap();
        assert_eq!(restored.sample_ids(), card.sample_ids());
        assert_eq!(restored.candidates.len(), 5);
    }
}
