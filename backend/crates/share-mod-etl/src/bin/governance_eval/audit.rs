use super::*;
use provider::{Log, answer};
use selection::{homophones, orcids};
use snapshot::{Index, Key};

#[derive(Default)]
pub struct Gates {
    pub external: usize,
    pub chen: usize,
    pub han: usize,
    pub different: usize,
    pub single: usize,
}
fn names(s: &Scholar) -> impl Iterator<Item = &String> {
    std::iter::once(&s.name).chain(&s.aliases)
}
impl Gates {
    pub fn passed(&self) -> bool {
        self.external + self.chen + self.han + self.different + self.single == 0
    }
    pub fn json(&self) -> Value {
        json!({
            "external_only_scholars_in_core5": self.external,
            "chen_wang_in_wangchao_count": self.chen,
            "cjk_homophone_false_merges_or_links": self.han,
            "different_orcid_false_merges": self.different,
            "single_work_pure_semantic_false_merges": self.single,
            "passed": self.passed(),
        })
    }
    fn pair(&mut self, a: &Scholar, b: &Scholar, shared: Option<usize>) {
        self.han += usize::from(names(a).any(|x| names(b).any(|y| homophones(x, y))));
        self.different += usize::from(orcids(a).union(&orcids(b)).count() > 1);
        self.single += usize::from(shared == Some(0) && a.works.len() == 1 && b.works.len() == 1);
    }
}
pub type GlobalAudit = (Value, Key, Vec<(i64, i64)>);

pub fn global(idx: &Index, g: &mut Gates) -> Result<GlobalAudit> {
    let (max, b) = idx
        .buckets
        .iter()
        .max_by_key(|(_, b)| b.people.len())
        .ok_or("无机构桶")?;
    let wang = idx.buckets.get(&(2, "full:wang|chao".into()));
    g.external = idx.external;
    let chen: BTreeSet<_> = idx
        .buckets
        .iter()
        .filter(|(k, _)| k.1 == "full:wang|chao")
        .flat_map(|(_, b)| &b.people)
        .filter(|i| {
            idx.people[**i]
                .name
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .eq_ignore_ascii_case("Chen Wang")
        })
        .collect();
    g.chen = chen.len();
    let mut pairs = plan_global_orcid_merges(&idx.people);
    let get = |id| &idx.people[idx.people.binary_search_by_key(&id, |s| s.id).unwrap()];
    pairs.sort_by_key(|p| {
        (
            p.review.is_some(),
            std::cmp::Reverse(get(p.survivor).works.len() + get(p.absorbed).works.len()),
        )
    });
    let count = |r| pairs.iter().filter(|p| p.review == r).count();
    let mut samples = vec![];
    for p in &pairs {
        let a = get(p.survivor);
        let b = get(p.absorbed);
        if p.review.is_none() {
            g.pair(a, b, None)
        }
        if samples.len() < 20 {
            samples.push(json!({
                "survivor_name": a.name,
                "absorbed_name": b.name,
                "orcid": orcids(a).first(),
                "works_survivor": a.works.len(),
                "works_absorbed": b.works.len(),
                "review_reason": p.review.map(Review::reason),
            }))
        }
    }
    Ok((
        json!({
            "core5_scholars": idx.people.len(),
            "core5_total_buckets": idx.buckets.len(),
            "buckets_gt_50": idx.buckets.values().filter(|b|b.people.len()>50).count(),
            "max_bucket": {"org_id":max.0,
            "org_name": idx.names[&max.0],
            "key": max.1,
            "scholar_count": b.people.len(),
            "unresolved_count": b.credits.len()},
            "tsinghua_wangchao_scholars": wang.map_or(0,|b|b.people.len()),
            "chen_wang_in_wangchao_count": g.chen,
            "external_only_scholars_in_core5": g.external,
            "layer0_auto_merges": count(None),
            "layer0_identity_exceptions": count(Some(Review::Identity)),
            "layer0_ownership_exceptions": count(Some(Review::Ownership)),
            "layer0_alias_exceptions": count(Some(Review::AliasLimit)),
            "layer0_mapping_exceptions": count(Some(Review::Mapping)),
            "layer0_samples": samples,
        }),
        max.clone(),
        pairs
            .iter()
            .filter(|p| p.review.is_none())
            .map(|p| (p.survivor, p.absorbed))
            .collect(),
    ))
}
pub fn outcomes(b: &Block, p: Plan, log: &Log, g: &mut Gates) -> Value {
    let mut people: HashMap<_, _> = b.people.iter().map(|s| (s.id, s.clone())).collect();
    let by_uuid: HashMap<_, _> = b.people.iter().map(|s| (s.public_id, s.id)).collect();
    let titles = |s: &Scholar| {
        s.works
            .iter()
            .filter_map(|i| b.works.get(i).map(|w| &w.title))
            .collect::<Vec<_>>()
    };
    let mut merges = vec![];
    let mut auto = 0;
    for pair in p.pairs {
        let mut a = people[&pair.survivor].clone();
        let other = &people[&pair.absorbed];
        merges.push(json!({
            "survivor": a.name,
            "survivor_id": a.public_id,
            "absorbed": other.name,
            "absorbed_id": other.public_id,
            "survivor_titles": titles(&a),
            "absorbed_titles": titles(other),
            "review_reason": pair.review.map(Review::reason),
            "answer": answer(&pair.answer),
            "evidence": pair.evidence,
        }));
        if pair.review.is_none() {
            auto += 1;
            g.pair(&a, other, pair.evidence.map(|e| e.confirmed));
            a.aliases.extend(names(other).cloned());
            a.works.extend(&other.works);
            a.observed.extend(orcids(other));
            people.insert(a.id, a);
        }
    }
    let credits: HashMap<_, _> = b.credits.iter().map(|c| (c.id, c)).collect();
    let mut links = vec![];
    let mut counts = [0; 4];
    for l in p.links {
        let target = l.target.map(|id| &people[&by_uuid[&id]]);
        let i = if l.review.is_some() {
            2
        } else if target.is_none() {
            3
        } else {
            usize::from(l.answer.model.is_some())
        };
        counts[i] += l.credits.len();
        let mut subjects = vec![];
        for id in &l.credits {
            let c = credits[id];
            let w = &b.works[&c.work];
            if let Some(s) = target {
                g.han += usize::from(names(s).any(|n| homophones(n, &c.name)))
            }
            subjects.push(json!({"id":c.public_id,"name":c.name,"title":w.title,"kind":w.kind}));
        }
        let top: Vec<_> = l
            .scores
            .iter()
            .take(3)
            .map(|s| json!({"name":people[&by_uuid[&s.id]].name,"evidence":s}))
            .collect();
        let call = log
            .calls
            .iter()
            .find(|c| c.kind != "merge" && c.subject == l.credits[0]);
        let mut decision = answer(call.map_or(&l.answer, |c| &c.a.answer));
        if call.is_none() && decision["reason"] == "" {
            decision["reason"] = json!(l.review.map_or("没有可用候选", Review::reason))
        }
        let proposed = if call.is_some() {
            decision["choice"]
                .as_u64()
                .and_then(|n| n.checked_sub(1))
                .and_then(|i| l.scores.get(i as usize))
        } else if target.is_some() || l.review == Some(Review::Ownership) {
            l.scores.first()
        } else {
            None
        };
        links.push(json!({
            "subjects": subjects,
            "proposed_name": proposed.map(|s|&people[&by_uuid[&s.id]].name),
            "proposed_id": proposed.map(|s|s.id),
            "top3": top,
            "target": l.target,
            "target_name": target.map(|s|&s.name),
            "outcome": (["auto_rule","auto_llm","review","awaiting"][i]),
            "review_reason": l.review.map(Review::reason),
            "answer": decision,
        }));
    }
    json!({
        "merges_auto": auto,
        "merges_review": merges.len()-auto,
        "links_auto_rule": counts[0],
        "links_auto_llm": counts[1],
        "links_review": counts[2],
        "links_awaiting": counts[3],
        "merges": merges,
        "links": links,
    })
}

// 给同音异字提供相同向量、两位共同作者及始终同意的裁判，强制检验姓名阻断。
struct Stress;
#[async_trait::async_trait]
impl Models for Stress {
    type Error = Error;
    async fn embed(&self, t: &HashMap<i64, String>) -> Result<Vectors> {
        Ok(t.keys().map(|i| (*i, vec![1.])).collect())
    }
    async fn judge(&self, _: &str, _: Value, _: &LlmOptions) -> Result<Answer> {
        Ok(Answer {
            choice: 1,
            confidence: 1.,
            ..Default::default()
        })
    }
}
pub async fn stress(settings: &Settings) -> Result<usize> {
    let mut failed = 0;
    for (a, b) in [("王超", "王潮"), ("张伟", "章伟")] {
        if !homophones(a, b) {
            return Err("合成样本未形成同音桶".into());
        }
        let key = parse_name(a).canonical_key;
        let team = Team {
            confirmed: [10, 11].into(),
            ..Default::default()
        };
        let scholar = |id, n: &str| Scholar {
            id,
            name: n.into(),
            public_id: uuid::Uuid::from_u128(id as u128),
            status: "candidate".into(),
            orgs: [1].into(),
            keys: [key.clone()].into(),
            works: [id].into(),
            team: team.clone(),
            ..Default::default()
        };
        let mut block = Block {
            org: Some(1),
            key: key.clone(),
            people: vec![scholar(1, a), scholar(2, b)],
            works: (1..=3)
                .map(|id| {
                    (
                        id,
                        Work {
                            id,
                            kind: "paper".into(),
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            credits: vec![],
        };
        failed += block
            .solve(&Stress, settings)
            .await?
            .pairs
            .iter()
            .filter(|p| p.review.is_none())
            .count();
        block.people.pop();
        block.credits.push(Credit {
            id: 3,
            work: 3,
            name: b.into(),
            orgs: [1].into(),
            team,
            ..Default::default()
        });
        failed += block
            .solve(&Stress, settings)
            .await?
            .links
            .iter()
            .filter(|l| l.target.is_some())
            .count();
    }
    Ok(failed)
}
