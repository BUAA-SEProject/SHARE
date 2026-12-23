//! SP03 确定性排序键（纯函数）：命中等级 + BM25 决胜 + 年 + UUID。

use std::cmp::Ordering;

use uuid::Uuid;

use crate::query::SearchSort;
use crate::text::{ParsedQueryText, normalize_title_for_match, try_canonicalize_doi};

/// 成果相关性命中等级（精确 DOI=3，完整题名=2，词项全中=1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct HitLevel(u8);

impl HitLevel {
    pub const NONE: Self = Self(0);
    pub const TERMS: Self = Self(1);
    pub const TITLE: Self = Self(2);
    pub const DOI: Self = Self(3);
    pub const ORCID: Self = Self(4);
}

/// 参与排序的成果字段（BM25 由检索引擎给出，本模块只比较）。
#[derive(Debug, Clone)]
pub struct AchievementSortInput<'a> {
    pub public_id: Uuid,
    pub title: &'a str,
    pub doi: Option<&'a str>,
    pub keywords: &'a [String],
    pub author_names: &'a [String],
    pub venue: Option<&'a str>,
    pub year: Option<i32>,
    /// OpenSearch 加权 BM25；浏览或无引擎分时为 0。
    pub bm25: f64,
}

/// 可比较的成果排序键。
#[derive(Debug, Clone, PartialEq)]
pub struct AchievementSortKey {
    pub hit_level: HitLevel,
    pub bm25: OrderedF64,
    pub year_rank: YearRank,
    pub public_id: String,
    pub time_primary: bool,
}

/// 把 `f64` 变成可 `Ord`（NaN 视为最小）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrderedF64(f64);

impl Eq for OrderedF64 {}

impl PartialOrd for OrderedF64 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OrderedF64 {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.partial_cmp(&other.0).unwrap_or(Ordering::Equal)
    }
}

/// 年份排序：有值按降序；未知年排最后。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct YearRank(Option<i32>);

impl PartialOrd for YearRank {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for YearRank {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.0, other.0) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater, // None 更大 → 升序时靠后
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => b.cmp(&a), // 年降序
        }
    }
}

impl AchievementSortKey {
    pub fn cmp_key(&self, other: &Self) -> Ordering {
        if self.time_primary {
            self.year_rank
                .cmp(&other.year_rank)
                .then_with(|| other.bm25.cmp(&self.bm25))
                .then_with(|| other.hit_level.cmp(&self.hit_level))
                .then_with(|| self.public_id.cmp(&other.public_id))
        } else {
            other
                .hit_level
                .cmp(&self.hit_level)
                .then_with(|| other.bm25.cmp(&self.bm25))
                .then_with(|| self.year_rank.cmp(&other.year_rank))
                .then_with(|| self.public_id.cmp(&other.public_id))
        }
    }
}

/// 计算成果命中等级（不含 BM25）。
pub fn achievement_hit_level(query: &ParsedQueryText, doc: &AchievementSortInput<'_>) -> HitLevel {
    if let Some(q_doi) = &query.doi
        && let Some(d) = doc.doi.and_then(try_canonicalize_doi)
        && &d == q_doi
    {
        return HitLevel::DOI;
    }

    if !query.normalized.is_empty()
        && normalize_title_for_match(doc.title) == query.normalized
    {
        return HitLevel::TITLE;
    }

    if query.is_browse() {
        return HitLevel::NONE;
    }

    if !query.terms.is_empty() && all_terms_hit(&query.terms, doc) {
        HitLevel::TERMS
    } else {
        HitLevel::NONE
    }
}

fn all_terms_hit(terms: &[String], doc: &AchievementSortInput<'_>) -> bool {
    let title = normalize_title_for_match(doc.title);
    let keywords: Vec<String> = doc
        .keywords
        .iter()
        .map(|k| normalize_title_for_match(k))
        .collect();
    let authors: Vec<String> = doc
        .author_names
        .iter()
        .map(|a| normalize_title_for_match(a))
        .collect();
    let venue = doc.venue.map(normalize_title_for_match).unwrap_or_default();

    terms.iter().all(|term| {
        title.split_whitespace().any(|t| t == term)
            || keywords.iter().any(|k| k.split_whitespace().any(|t| t == term) || k == term)
            || authors.iter().any(|a| a.split_whitespace().any(|t| t == term) || a == term)
            || venue.split_whitespace().any(|t| t == term)
    })
}

/// 构造成果排序键；浏览模式下 BM25 强制为 0。
pub fn achievement_sort_key(
    query: &ParsedQueryText,
    sort: Option<SearchSort>,
    doc: &AchievementSortInput<'_>,
) -> AchievementSortKey {
    let browse = query.is_browse();
    let hit_level = achievement_hit_level(query, doc);
    let bm25 = if browse { 0.0 } else { doc.bm25 };
    let time_primary = matches!(sort, Some(SearchSort::Time | SearchSort::YearDesc)) || browse;

    AchievementSortKey {
        hit_level,
        bm25: OrderedF64(bm25),
        year_rank: YearRank(doc.year),
        public_id: doc.public_id.as_hyphenated().to_string(),
        time_primary,
    }
}

/// 学者排序输入。
#[derive(Debug, Clone)]
pub struct ScholarSortInput<'a> {
    pub public_id: Uuid,
    pub display_name: &'a str,
    pub aliases: &'a [String],
    pub orcid: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScholarSortKey {
    pub hit_level: HitLevel,
    pub public_id: String,
}

impl ScholarSortKey {
    pub fn cmp_key(&self, other: &Self) -> Ordering {
        other
            .hit_level
            .cmp(&self.hit_level)
            .then_with(|| self.public_id.cmp(&other.public_id))
    }
}

/// 规范 ORCID（去 URL 前缀，小写）。
pub fn canonicalize_orcid(raw: &str) -> Option<String> {
    let s = raw.trim().to_lowercase();
    let s = s
        .strip_prefix("https://orcid.org/")
        .or_else(|| s.strip_prefix("http://orcid.org/"))
        .unwrap_or(&s)
        .trim();
    // 0000-0000-0000-000X
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 4 {
        return None;
    }
    if !parts[..3].iter().all(|p| p.len() == 4 && p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let last = parts[3];
    if last.len() != 4 {
        return None;
    }
    if !last.chars().take(3).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let check = last.chars().nth(3)?;
    if !(check.is_ascii_digit() || check == 'x') {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}",
        parts[0], parts[1], parts[2], last
    ))
}

pub fn scholar_hit_level(query: &ParsedQueryText, doc: &ScholarSortInput<'_>) -> HitLevel {
    if query.is_browse() {
        return HitLevel::NONE;
    }

    if let Some(q_orcid) = canonicalize_orcid(&query.normalized)
        && let Some(d) = doc.orcid.and_then(canonicalize_orcid)
        && d == q_orcid
    {
        return HitLevel::ORCID;
    }

    let name = normalize_title_for_match(doc.display_name);
    if !query.normalized.is_empty() && name == query.normalized {
        return HitLevel::DOI; // 等级 3：规范显示姓名精确相等（复用数值 3）
    }

    for alias in doc.aliases {
        if normalize_title_for_match(alias) == query.normalized && !query.normalized.is_empty() {
            return HitLevel::TITLE; // 等级 2
        }
    }

    if !query.terms.is_empty() {
        let name_tokens: Vec<&str> = name.split_whitespace().collect();
        if query.terms.iter().all(|t| name_tokens.contains(&t.as_str())) {
            return HitLevel::TERMS;
        }
        for alias in doc.aliases {
            let an = normalize_title_for_match(alias);
            let tokens: Vec<&str> = an.split_whitespace().collect();
            if query.terms.iter().all(|t| tokens.contains(&t.as_str())) {
                return HitLevel::TERMS;
            }
        }
    }

    HitLevel::NONE
}

pub fn scholar_sort_key(query: &ParsedQueryText, doc: &ScholarSortInput<'_>) -> ScholarSortKey {
    ScholarSortKey {
        hit_level: scholar_hit_level(query, doc),
        public_id: doc.public_id.as_hyphenated().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::parse_query_text;

    fn uuid(n: u8) -> Uuid {
        Uuid::from_bytes([n; 16])
    }

    fn doc<'a>(
        id: Uuid,
        title: &'a str,
        doi: Option<&'a str>,
        year: Option<i32>,
        bm25: f64,
    ) -> AchievementSortInput<'a> {
        AchievementSortInput {
            public_id: id,
            title,
            doi,
            keywords: &[],
            author_names: &[],
            venue: None,
            year,
            bm25,
        }
    }

    #[test]
    fn doi_outranks_title_and_terms() {
        let q = parse_query_text("10.5555/example");
        let doi_hit = doc(uuid(1), "Other", Some("10.5555/example"), Some(2020), 1.0);
        let title_hit = doc(uuid(2), "10.5555/example", None, Some(2024), 99.0);
        assert!(achievement_hit_level(&q, &doi_hit) > achievement_hit_level(&q, &title_hit));
    }

    #[test]
    fn exact_title_is_level_two() {
        let q = parse_query_text("Graph Mining");
        let d = doc(uuid(1), "  Graph   Mining  ", None, Some(2024), 1.0);
        assert_eq!(achievement_hit_level(&q, &d), HitLevel::TITLE);
    }

    #[test]
    fn relevance_orders_by_level_then_year_then_uuid() {
        let q = parse_query_text("mining");
        let a = doc(uuid(2), "mining systems", None, Some(2024), 1.0);
        let b = doc(uuid(1), "mining systems", None, Some(2025), 1.0);
        let ka = achievement_sort_key(&q, Some(SearchSort::Relevance), &a);
        let kb = achievement_sort_key(&q, Some(SearchSort::Relevance), &b);
        assert_eq!(ka.cmp_key(&kb), Ordering::Greater); // 2024 after 2025
    }

    #[test]
    fn time_sort_prefers_year_first() {
        let older = doc(uuid(1), "A", Some("10.5555/example"), Some(2020), 1.0);
        let newer = doc(uuid(2), "example paper", None, Some(2025), 50.0);
        let q = parse_query_text("example");
        let ka = achievement_sort_key(&q, Some(SearchSort::Time), &older);
        let kb = achievement_sort_key(&q, Some(SearchSort::Time), &newer);
        assert_eq!(kb.cmp_key(&ka), Ordering::Less); // 2025 before 2020
    }

    #[test]
    fn unknown_year_sorts_last() {
        let q = parse_query_text("");
        let known = doc(uuid(1), "A", None, Some(2020), 0.0);
        let unknown = doc(uuid(2), "B", None, None, 0.0);
        let ka = achievement_sort_key(&q, None, &known);
        let kb = achievement_sort_key(&q, None, &unknown);
        assert_eq!(ka.cmp_key(&kb), Ordering::Less);
    }

    #[test]
    fn scholar_orcid_outranks_name() {
        let q = parse_query_text("0000-0002-1825-0097");
        let by_orcid = ScholarSortInput {
            public_id: uuid(1),
            display_name: "Alice",
            aliases: &[],
            orcid: Some("https://orcid.org/0000-0002-1825-0097"),
        };
        let by_name = ScholarSortInput {
            public_id: uuid(2),
            display_name: "0000-0002-1825-0097",
            aliases: &[],
            orcid: None,
        };
        assert!(scholar_hit_level(&q, &by_orcid) > scholar_hit_level(&q, &by_name));
    }

    #[test]
    fn terms_hit_via_keywords_authors_venue_and_browse_zeros_bm25() {
        let q = parse_query_text("mining ada");
        let via_kw = AchievementSortInput {
            public_id: uuid(1),
            title: "Other",
            doi: None,
            keywords: &["mining systems".into()],
            author_names: &["Ada Lovelace".into()],
            venue: Some("ICML"),
            year: Some(2022),
            bm25: 12.0,
        };
        // "mining" in keywords, "ada" in authors
        assert_eq!(achievement_hit_level(&q, &via_kw), HitLevel::TERMS);

        let via_venue = AchievementSortInput {
            public_id: uuid(2),
            title: "x",
            doi: None,
            keywords: &[],
            author_names: &[],
            venue: Some("mining ada venue"),
            year: None,
            bm25: 1.0,
        };
        assert_eq!(achievement_hit_level(&q, &via_venue), HitLevel::TERMS);

        let browse = parse_query_text("");
        let key = achievement_sort_key(&browse, None, &via_kw);
        assert_eq!(key.bm25.0, 0.0);
        assert!(key.time_primary);
    }

    #[test]
    fn scholar_name_alias_terms_and_orcid_helpers() {
        let exact = parse_query_text("Alice Smith");
        let by_name = ScholarSortInput {
            public_id: uuid(1),
            display_name: "Alice Smith",
            aliases: &[],
            orcid: None,
        };
        assert_eq!(scholar_hit_level(&exact, &by_name), HitLevel::DOI);

        let by_alias = ScholarSortInput {
            public_id: uuid(2),
            display_name: "A S",
            aliases: &["Alice Smith".into()],
            orcid: None,
        };
        assert_eq!(scholar_hit_level(&exact, &by_alias), HitLevel::TITLE);

        let terms = parse_query_text("alice");
        assert_eq!(scholar_hit_level(&terms, &by_name), HitLevel::TERMS);
        let alias_terms = ScholarSortInput {
            public_id: uuid(3),
            display_name: "x",
            aliases: &["alice bob".into()],
            orcid: None,
        };
        assert_eq!(scholar_hit_level(&terms, &alias_terms), HitLevel::TERMS);

        let browse = parse_query_text("");
        assert_eq!(scholar_hit_level(&browse, &by_name), HitLevel::NONE);
        assert!(canonicalize_orcid("http://orcid.org/0000-0002-1825-0097").is_some());
        assert!(canonicalize_orcid("not-an-orcid").is_none());
        assert!(canonicalize_orcid("0000-0002-1825-009X").is_some());

        assert!(
            scholar_hit_level(&exact, &by_name) > scholar_hit_level(&exact, &by_alias)
        );
        let ka = scholar_sort_key(&exact, &by_name);
        let kb = scholar_sort_key(&exact, &by_alias);
        assert_ne!(ka.cmp_key(&kb), Ordering::Equal);

        // NaN：`partial_cmp` 为 None 时按 Equal（实现约定，非数值最小）。
        let nan = OrderedF64(f64::NAN);
        let zero = OrderedF64(0.0);
        assert_eq!(nan.cmp(&zero), Ordering::Equal);
        assert_eq!(OrderedF64(1.0).cmp(&OrderedF64(2.0)), Ordering::Less);
    }
}
