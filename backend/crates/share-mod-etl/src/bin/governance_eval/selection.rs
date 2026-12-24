use super::*;
use snapshot::{Index, Key};

fn han(n: &str) -> bool {
    n.chars().any(|c| matches!(c, '㐀'..='鿿'))
}
pub fn homophones(a: &str, b: &str) -> bool {
    let x = parse_name(a);
    let y = parse_name(b);
    x.canonical_key == y.canonical_key && x.han_name.zip(y.han_name).is_some_and(|(l, r)| l != r)
}
pub fn orcids(s: &Scholar) -> BTreeSet<String> {
    s.orcid
        .iter()
        .chain(&s.observed)
        .filter_map(|v| share_mod_etl::paper::normalize_orcid(v))
        .collect()
}
pub fn select(idx: &Index, max: &Key) -> Result<BTreeMap<Key, Value>> {
    const LABELS: [&str; 17] = [
        "无已确认合作者的专利",
        "多发明人专利至少三件",
        "联合申请专利",
        "最大桶",
        "清华王超",
        "高碰撞",
        "纯双机构",
        "不同 ORCID",
        "纯汉字同音异字",
        "刘洋方向",
        "杨柳方向",
        "至少四名单篇论文作者",
        "缩写",
        "双语姓名",
        "项目",
        "奖励",
        "超过两百篇论文",
    ];
    let quotas = [4, 4, 4, 1, 1, 3, 3, 2, 2, 1, 1, 2, 3, 2, 3, 2, 2];
    // 总共只选 40 个桶，每类保留排名前 40 的桶即可。
    let mut best = vec![std::collections::BinaryHeap::new(); quotas.len()];
    let mut matches = [0usize; 17];

    let describe = |key: &Key, b: &snapshot::Bucket, details: bool| {
        let (org, k) = key;
        let n = b.people.len();
        let u = b.credits.len();
        let mut ids = BTreeSet::new();
        let mut chinese = BTreeSet::new();
        let mut mixed = false;
        let mut dual = false;
        let mut singles = 0;
        let mut most = 0;
        for i in &b.people {
            let s = &idx.people[*i];
            let papers = idx.papers.get(&s.id).copied().unwrap_or_default();
            most = most.max(papers);
            singles += usize::from(papers == 1);
            let os = orcids(s);
            if os.len() == 1 {
                ids.extend(os);
            }
            if han(&s.name) {
                if s.name.chars().any(|c| c.is_ascii_alphabetic()) {
                    mixed = true
                } else if parse_name(&s.name).canonical_key == *k
                    && let Some(h) = parse_name(&s.name).han_name
                {
                    chinese.insert(h);
                }
            }
            dual |= idx.dual.contains(&s.id);
        }
        let preferred = matches!(
            k.as_str(),
            "full:zhang|peng" | "full:wang|wei" | "full:li|yang"
        );
        let initial = k.starts_with("initial:");
        let exact = [
            b.solo && n >= 2,
            b.patents.len() >= 3 && n >= 2,
            b.joint,
            key == max,
            *org == 2 && k == "full:wang|chao",
            n >= 2 && (preferred || u > 0),
            dual,
            ids.len() > 1,
            chinese.len() > 1,
            *org <= 3 && k == "full:liu|yang",
            *org <= 3 && k == "full:yang|liu",
            singles >= 4,
            initial && (n >= 2 || u > 0),
            mixed,
            b.projects > 0,
            b.awards > 0,
            most > 200,
        ];
        let near = [
            if b.solo {
                2
            } else {
                usize::from(b.patent_count > 0)
            },
            b.patents.len() * 2 + usize::from(b.patent_count > 0),
            b.patent_count,
            n,
            if k == "full:wang|chao" {
                2
            } else {
                usize::from(*org == 2)
            },
            n,
            dual as usize,
            ids.len(),
            chinese.len(),
            usize::from(k == "full:liu|yang"),
            usize::from(k == "full:yang|liu"),
            singles,
            initial as usize,
            mixed as usize,
            b.projects,
            b.awards,
            most,
        ];
        let ranks = std::array::from_fn::<_, 17, _>(|j| {
            let prefer = match j {
                5 => preferred,
                12 => matches!(k.as_str(), "initial:huang|h" | "initial:wang|c"),
                _ => false,
            };
            (exact[j], prefer, near[j], n > 0, u > 0, n, u)
        });
        let facts = details.then(|| {
            json!({
                "scholars": n,
                "unresolved": u,
                "patent_credits": b.patent_count,
                "zero_confirmed_patent": b.solo,
                "multi_inventor_patents": b.patents.len(),
                "joint": b.joint,
                "dual": dual,
                "orcids": ids.len(),
                "han_names": chinese,
                "single_paper": singles,
                "bilingual": mixed,
                "projects": b.projects,
                "awards": b.awards,
                "max_papers": most,
            })
        });
        (ranks, facts)
    };
    for (key, b) in &idx.buckets {
        let (ranks, _) = describe(key, b, false);
        for (j, rank) in ranks.into_iter().enumerate() {
            matches[j] += usize::from(rank.0);
            let heap = &mut best[j];
            heap.push((std::cmp::Reverse(rank), key));
            if heap.len() > 40 {
                heap.pop();
            }
        }
    }
    let choices: Vec<_> = best.into_iter().map(|h| h.into_sorted_vec()).collect();
    let mut order: Vec<_> = (0..quotas.len()).collect();
    order.sort_by_key(|&j| (!matches!(j, 3 | 4), matches[j].saturating_sub(quotas[j])));
    let mut selected = BTreeMap::new();
    let mut left = quotas;
    for fallback in [false, true] {
        for &j in &order {
            let list = &choices[j];
            let mut used_keys = BTreeSet::new();
            for (std::cmp::Reverse(rank), key) in list.iter() {
                if left[j] == 0 || (!fallback && !rank.0) {
                    break;
                }
                if selected.contains_key(*key)
                    || (!fallback && matches!(j, 5 | 12) && !used_keys.insert(&key.1))
                {
                    continue;
                }
                let group = match j {
                    0..=2 => "patent_mainforce",
                    3..=6 => "high_collision_and_dual",
                    7..=11 => "hard_negatives",
                    _ => "cross_lingual_and_special",
                };
                selected.insert((*key).clone(),json!({
    "group": group,
    "category": LABELS[j],
    "available": matches[j],
    "quota": quotas[j],
    "reason": if rank.0{"符合条件"}else{"符合条件的未选桶不足，按该类指标和候选数递补"},
    "exact": rank.0,
    "facts": describe(key,&idx.buckets[key],true).1,
}));
                left[j] -= 1;
            }
        }
    }
    if selected.len() != 40 {
        return Err("真实署名桶不足 40 个".into());
    }
    Ok(selected)
}
