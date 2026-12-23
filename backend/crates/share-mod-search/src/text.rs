//! SP03 / DI20 查询文本：NFKC、DOI（切词前）、按空白与标点切词。

use unicode_normalization::UnicodeNormalization;

/// 解析后的查询文本（不含过滤字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedQueryText {
    /// 原始 `q`。
    pub raw: String,
    /// NFKC + 大小写折叠 + 空白折叠后的文本。
    pub normalized: String,
    /// 若整段查询是合法规范 DOI，则为规范小写 DOI。
    pub doi: Option<String>,
    /// 去重后的查询词；空表示浏览模式。
    pub terms: Vec<String>,
}

impl ParsedQueryText {
    pub fn is_browse(&self) -> bool {
        self.doi.is_none() && self.terms.is_empty()
    }
}

/// 解析检索词 `q`：先识别完整 DOI 和 ORCID，再切词。
pub fn parse_query_text(q: &str) -> ParsedQueryText {
    let raw = q.to_string();
    let normalized = normalize_query_string(q);

    if normalized.is_empty() {
        return ParsedQueryText {
            raw,
            normalized,
            doi: None,
            terms: Vec::new(),
        };
    }

    if let Some(doi) = try_canonicalize_doi(&normalized) {
        return ParsedQueryText {
            raw,
            normalized,
            doi: Some(doi),
            terms: Vec::new(),
        };
    }

    let terms = match crate::rank::canonicalize_orcid(&normalized) {
        Some(orcid) => vec![orcid],
        None => tokenize(&normalized),
    };
    ParsedQueryText {
        raw,
        normalized,
        doi: None,
        terms,
    }
}

/// 题名比对用规范化（NFKC、大小写折叠、空白折叠），供完整题名命中（等级 2）。
pub fn normalize_title_for_match(title: &str) -> String {
    normalize_query_string(title)
}

/// C04 DOI 规范化；非法则返回 `None`（检索侧不把无效串当 DOI）。
pub fn try_canonicalize_doi(input: &str) -> Option<String> {
    let mut s: String = input.trim().nfkc().collect();
    let lower = s.to_lowercase();
    if let Some(rest) = lower.strip_prefix("https://doi.org/") {
        s = rest.trim().to_string();
    } else if let Some(rest) = lower.strip_prefix("http://doi.org/") {
        s = rest.trim().to_string();
    } else if let Some(rest) = lower.strip_prefix("doi:") {
        s = rest.trim().to_string();
    } else {
        s = lower.trim().to_string();
    }
    s = s.trim().to_lowercase();
    if is_valid_doi(&s) {
        Some(s)
    } else {
        None
    }
}

fn normalize_query_string(input: &str) -> String {
    let nfkc: String = input.nfkc().collect();
    let folded = nfkc.to_lowercase();
    collapse_whitespace(&folded)
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_valid_doi(s: &str) -> bool {
    // 10. + 至少 4 位数字 + '/' + 非空且不含空白后缀
    let Some(rest) = s.strip_prefix("10.") else {
        return false;
    };
    let Some((prefix, suffix)) = rest.split_once('/') else {
        return false;
    };
    if prefix.len() < 4 || !prefix.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    if suffix.is_empty() || suffix.chars().any(|c| c.is_whitespace()) {
        return false;
    }
    true
}

fn tokenize(normalized: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut buf = String::new();
    let mut last_was_cjk = false;

    let flush = |buf: &mut String, terms: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        let t = buf.clone();
        if !terms.iter().any(|x| x == &t) {
            terms.push(t);
        }
        buf.clear();
    };

    for ch in normalized.chars() {
        let is_cjk = is_cjk(ch);
        let is_word = ch.is_alphanumeric() || is_cjk;
        if is_word {
            if !buf.is_empty() {
                // 连续中文短语保留为一个子串；中英切换则切开
                if last_was_cjk != is_cjk {
                    flush(&mut buf, &mut terms);
                }
            }
            buf.push(ch);
            last_was_cjk = is_cjk;
        } else {
            // 空白与标点为分隔符
            flush(&mut buf, &mut terms);
            last_was_cjk = false;
        }
    }
    flush(&mut buf, &mut terms);
    terms
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch,
        '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_punctuation_only_are_browse() {
        assert!(parse_query_text("").is_browse());
        assert!(parse_query_text("   ").is_browse());
        assert!(parse_query_text(" ,.;! ").is_browse());
    }

    #[test]
    fn splits_on_whitespace_and_punctuation_dedup() {
        let p = parse_query_text("Graph, Mining graph");
        assert_eq!(p.terms, vec!["graph", "mining"]);
        assert!(p.doi.is_none());
    }

    #[test]
    fn keeps_continuous_chinese_phrase() {
        let p = parse_query_text("图挖掘,系统");
        assert_eq!(p.terms, vec!["图挖掘", "系统"]);
    }

    #[test]
    fn recognizes_doi_before_tokenization() {
        let p = parse_query_text("DOI:10.5555/EXAMPLE");
        assert_eq!(p.doi.as_deref(), Some("10.5555/example"));
        assert!(p.terms.is_empty());
        assert!(!p.is_browse());
    }

    #[test]
    fn recognizes_doi_org_prefix() {
        let p = parse_query_text("https://doi.org/10.1234/abc.def");
        assert_eq!(p.doi.as_deref(), Some("10.1234/abc.def"));
    }

    #[test]
    fn invalid_doi_falls_back_to_tokens() {
        let p = parse_query_text("10.12/ab");
        assert!(p.doi.is_none());
        assert!(!p.terms.is_empty());
    }

    #[test]
    fn title_normalization_collapses_spaces() {
        assert_eq!(
            normalize_title_for_match("  Graph   Mining  "),
            "graph mining"
        );
    }
}
