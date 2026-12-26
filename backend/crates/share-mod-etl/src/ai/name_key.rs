//! 每个署名只产生一个检索键。缩写匹配仅用于定向扩展和 ORCID 核对。
use pinyin::ToPinyin;
use std::{collections::HashSet, sync::LazyLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKeyKind {
    Canonical,
    Initial,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedName {
    pub canonical_key: String,
    pub kind: NameKeyKind,
    pub surname_py: Option<String>,
    pub given_py: Option<String>,
    pub given_initial: Option<char>,
    pub han_name: Option<String>,
}

const COMPOUND: &[(&str, &str)] = &[
    ("欧阳", "ouyang"),
    ("司马", "sima"),
    ("上官", "shangguan"),
    ("诸葛", "zhuge"),
    ("皇甫", "huangfu"),
    ("尉迟", "yuchi"),
    ("慕容", "murong"),
    ("长孙", "zhangsun"),
    ("宇文", "yuwen"),
    ("司徒", "situ"),
    ("司空", "sikong"),
    ("端木", "duanmu"),
    ("公孙", "gongsun"),
    ("南宫", "nangong"),
    ("夏侯", "xiahou"),
    ("东方", "dongfang"),
    ("西门", "ximen"),
    ("独孤", "dugu"),
    ("令狐", "linghu"),
    ("闻人", "wenren"),
    ("申屠", "shentu"),
    ("公冶", "gongye"),
    ("澹台", "tantai"),
    ("宗政", "zongzheng"),
    ("濮阳", "puyang"),
    ("淳于", "chunyu"),
    ("太叔", "taishu"),
    ("轩辕", "xuanyuan"),
    ("闾丘", "lvqiu"),
    ("百里", "baili"),
];
fn surname(c: char) -> Option<&'static str> {
    Some(match c {
        '单' => "shan",
        '解' => "xie",
        '区' => "ou",
        '查' => "zha",
        '仇' => "qiu",
        '曾' => "zeng",
        '沈' => "shen",
        '任' => "ren",
        '盖' => "ge",
        '朴' => "piao",
        '柏' => "bai",
        '乐' => "yue",
        '缪' => "miao",
        '翟' => "zhai",
        '覃' => "qin",
        '贾' => "jia",
        '石' => "shi",
        '盛' => "sheng",
        '种' => "chong",
        '冼' => "xian",
        '燕' => "yan",
        '折' => "she",
        '繁' => "po",
        '纪' => "ji",
        _ => c.to_pinyin()?.plain(),
    })
}
static COMMON: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    "王李张刘陈杨黄赵吴周徐孙马朱胡郭何林高罗郑梁谢宋唐许韩冯邓曹彭曾肖田董潘袁蔡蒋余于杜叶程魏苏吕丁任卢姚沈钟姜崔谭陆汪范金石廖贾夏韦付方白邹孟熊秦邱江尹薛闫段雷侯龙史陶黎贺顾毛郝龚邵万钱严赖覃洪武莫孔汤向常温康施文牛樊葛邢安齐易乔伍庞颜倪庄聂章鲁岳翟殷詹申欧耿关兰焦俞左柳甘祝包宁尚符舒阮柯纪梅童毕单季裴霍涂成苗谷盛曲翁冉骆蓝路游辛靳穆祁凌房牟卓池邝饶喻柴荣车华戴傅闵费骞沙萧隋阎庹应席项芦迟虞屈娄蒙燕尉景蒲支植解区查仇盖朴柏乐缪种冼折繁".chars().filter_map(surname).chain(COMPOUND.iter().map(|v|v.1)).collect()
});

fn decode_html_entity(entity: &str) -> Option<String> {
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        let code = u32::from_str_radix(hex, 16).ok()?;
        let ch = char::from_u32(code).filter(|c| !c.is_control())?;
        return Some(ch.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let code = dec.parse::<u32>().ok()?;
        let ch = char::from_u32(code).filter(|c| !c.is_control())?;
        return Some(ch.to_string());
    }
    let lower = entity.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "aacute" | "agrave" | "acirc" | "atilde" | "auml" | "aring" | "amacr" | "abreve"
        | "aogon" => "a",
        "aelig" => "ae",
        "ccedil" | "cacute" | "ccaron" => "c",
        "dcaron" | "dstrok" => "d",
        "eacute" | "egrave" | "ecirc" | "euml" | "emacr" | "edot" | "eogon" | "ecaron" => "e",
        "gbreve" => "g",
        "iacute" | "igrave" | "icirc" | "iuml" | "imacr" | "iogon" | "inodot" => "i",
        "lstrok" => "l",
        "ntilde" | "nacute" | "ncaron" => "n",
        "oacute" | "ograve" | "ocirc" | "otilde" | "ouml" | "oslash" | "omacr" | "odblac" => "o",
        "oelig" => "oe",
        "racute" | "rcaron" => "r",
        "sacute" | "scaron" | "scedil" => "s",
        "szlig" => "ss",
        "tcaron" | "tcedil" => "t",
        "uacute" | "ugrave" | "ucirc" | "uuml" | "umacr" | "uring" | "udblac" => "u",
        "yacute" | "yuml" => "y",
        "zacute" | "zdot" | "zcaron" => "z",
        "quot" | "ldquo" | "rdquo" => "\"",
        "apos" | "lsquo" | "rsquo" => "'",
        "nbsp" | "ensp" | "emsp" | "thinsp" => " ",
        "middot" => "·",
        "amp" => "&",
        "ndash" | "mdash" => "-",
        _ => return None,
    };
    Some(mapped.to_owned())
}

fn decode_html_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(rel_end) = text[i + 1..].find(';')
            && (2..=12).contains(&rel_end)
            && let Some(decoded) = decode_html_entity(&text[i + 1..i + 1 + rel_end])
        {
            out.push_str(&decoded);
            i += rel_end + 2;
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_template_noise(text: &str) -> String {
    if !text.contains('$') {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let mut j = i + 1;
            if j < bytes.len() && bytes[j] == b'!' {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'{' {
                if let Some(rel) = text[j + 1..].find('}') {
                    out.push(' ');
                    i = j + 1 + rel + 1;
                    continue;
                }
            } else if j < bytes.len()
                && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_')
            {
                while j < bytes.len()
                    && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'.'))
                {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'(' {
                    let mut depth = 0usize;
                    let mut k = j;
                    while k < bytes.len() {
                        match bytes[k] {
                            b'(' => depth += 1,
                            b')' => {
                                depth -= 1;
                                if depth == 0 {
                                    k += 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                        k += 1;
                    }
                    if depth == 0 {
                        out.push(' ');
                        i = k;
                        continue;
                    }
                }
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_quoted_middle_nickname(text: &str) -> String {
    if !text.contains('"') && !text.contains('“') {
        return text.to_owned();
    }
    let has_name_char = |s: &str| {
        s.chars()
            .any(|c| c.is_ascii_alphabetic() || matches!(c, '\u{3400}'..='\u{9fff}'))
    };
    let mut cur = text.to_owned();
    loop {
        let mut replaced = false;
        for (open, close) in [('"', '"'), ('“', '”')] {
            if let Some(start) = cur.find(open) {
                let after_open = start + open.len_utf8();
                if let Some(rel_end) = cur[after_open..].find(close) {
                    let inner = &cur[after_open..after_open + rel_end];
                    let end = after_open + rel_end + close.len_utf8();
                    let before = &cur[..start];
                    let after = &cur[end..];
                    if !inner.trim().is_empty()
                        && inner.chars().count() <= 24
                        && has_name_char(before)
                        && has_name_char(after)
                    {
                        cur = format!("{before} {after}");
                        replaced = true;
                        break;
                    }
                }
            }
        }
        if !replaced {
            break;
        }
    }
    cur
}

fn is_superscript_digit(c: char) -> bool {
    matches!(
        c,
        '⁰' | '¹' | '²' | '³' | '⁴' | '⁵' | '⁶' | '⁷' | '⁸' | '⁹'
    )
}

fn is_footnote_symbol(c: char) -> bool {
    matches!(c, '*' | '†' | '‡' | '§' | '¶')
}

fn strip_trailing_footnotes(text: &str) -> &str {
    let trimmed = text.trim_end();
    let mut cut = trimmed.len();
    for (idx, ch) in trimmed.char_indices().rev() {
        if ch.is_ascii_digit()
            || is_superscript_digit(ch)
            || is_footnote_symbol(ch)
            || matches!(ch, ',' | ';' | '，' | '；')
            || ch.is_whitespace()
        {
            cut = idx;
        } else {
            break;
        }
    }
    if cut == trimmed.len() || cut == 0 {
        return trimmed;
    }
    let prefix = &trimmed[..cut];
    let suffix = &trimmed[cut..];
    let prefix_ends_name = prefix
        .chars()
        .next_back()
        .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '\u{3400}'..='\u{9fff}'));
    if !prefix_ends_name {
        return trimmed;
    }
    let has_marker = suffix
        .chars()
        .any(|c| c.is_ascii_digit() || is_superscript_digit(c) || is_footnote_symbol(c));
    let attached = !suffix.starts_with(char::is_whitespace);
    let explicit_footnote = suffix
        .chars()
        .any(|c| is_superscript_digit(c) || is_footnote_symbol(c) || matches!(c, ',' | ';' | '，' | '；'));
    if has_marker && (attached || explicit_footnote) {
        prefix
    } else {
        trimmed
    }
}

/// 清洗上游元数据常见脏字符（HTML 实体如 `&ntilde;`/`&uuml;`/`&quot;`、Velocity 模板残片、
/// 夹在姓名中间的引号昵称如 `Xuhai "Orson" Xu`、以及紧贴姓名的角标/机构编号如 `WANG Guan-bo2,3`、`CHEN Yu²`），
/// 不误伤正常拼音/汉字姓名及以空格分隔的纯测试编号（如 `Scholar 1`）。
pub fn clean_raw_name(name: &str) -> String {
    let decoded = decode_html_entities(name);
    let no_tpl = strip_template_noise(&decoded);
    let no_nick = strip_quoted_middle_nickname(&no_tpl);
    let stripped = strip_trailing_footnotes(&no_nick);
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fold_diacritic(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ŕ' | 'ř' => 'r',
        'ś' | 'š' | 'ş' => 's',
        'ť' | 'ţ' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}
fn fold_latin(text: &str) -> String {
    clean_raw_name(text)
        .chars()
        .flat_map(char::to_lowercase)
        .map(fold_diacritic)
        .collect()
}
pub(super) fn normalized_name(name: &str) -> String {
    fold_latin(name)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn parts(family: &str, given: &str, han_name: Option<String>) -> ParsedName {
    let initial = given.len() == 1 && han_name.is_none();
    let prefix = if initial { "initial" } else { "full" };
    ParsedName {
        canonical_key: format!("{prefix}:{family}|{given}"),
        kind: if initial {
            NameKeyKind::Initial
        } else {
            NameKeyKind::Canonical
        },
        surname_py: Some(family.into()),
        given_py: (!initial).then(|| given.to_owned()),
        given_initial: given.chars().next(),
        han_name,
    }
}
fn chinese(name: &str) -> Option<ParsedName> {
    let mut chars = name.chars();
    let (family, given) = COMPOUND
        .iter()
        .find_map(|(han, py)| {
            name.strip_prefix(han)
                .filter(|s| !s.is_empty())
                .map(|rest| (*py, rest))
        })
        .or_else(|| Some((surname(chars.next()?)?, chars.as_str())))?;
    if given.is_empty() {
        return None;
    }
    let py = given
        .chars()
        .map(|c| Some(c.to_pinyin()?.plain()))
        .collect::<Option<String>>()?;
    Some(parts(family, &py, Some(name.into())))
}
fn latin(name: &str) -> Option<ParsedName> {
    let folded = fold_latin(name);
    let tokens: Vec<_> = folded
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.len() < 2 {
        return None;
    }
    let first = tokens[0];
    let last = tokens[tokens.len() - 1];
    let (family, given) = if let Some((l, r)) = folded.split_once([',', '，']) {
        (normalized_name(l), normalized_name(r))
    } else if last.len() == 1
        || (COMMON.contains(first) && !COMMON.contains(last) && first.len() > 1)
    {
        (first.into(), tokens[1..].concat())
    } else {
        (last.into(), tokens[..tokens.len() - 1].concat())
    };
    (family.len() > 1 && !given.is_empty()).then(|| parts(&family, &given, None))
}
pub fn parse_name(name: &str) -> ParsedName {
    let lower = fold_latin(name);
    let is_han = |c: char| matches!(c, '㐀'..='鿿');
    let han: String = lower.chars().filter(|&c| is_han(c)).collect();
    let norm = normalized_name(name);
    let literal = || ParsedName {
        canonical_key: format!("literal:{norm}"),
        kind: NameKeyKind::Canonical,
        surname_py: None,
        given_py: None,
        given_initial: None,
        han_name: (norm == han && !han.is_empty()).then(|| han.clone()),
    };
    if han.is_empty() {
        return latin(&lower).unwrap_or_else(literal);
    }
    if norm == han {
        return chinese(&han).unwrap_or_else(literal);
    }
    let Some(en) = latin(&lower.replace(is_han, " ")) else {
        return literal();
    };
    // 英文名在前的双语署名中，汉字姓可能排在汉字名后面。
    for (offset, _) in han.char_indices() {
        let rotated = format!("{}{}", &han[offset..], &han[..offset]);
        if let Some(cn) = chinese(&rotated)
            && cn.canonical_key == en.canonical_key
        {
            return cn;
        }
    }
    literal()
}
pub fn names_hard_conflict(a: &str, b: &str) -> bool {
    parse_name(a)
        .han_name
        .zip(parse_name(b).han_name)
        .is_some_and(|(a, b)| a != b)
}

/// 若输入去除空白后为 2–6 个纯汉字姓名，返回紧凑汉字姓名；否则返回 None。
pub fn pure_han_name(name: &str) -> Option<String> {
    let compact: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    let len = compact.chars().count();
    if !(2..=6).contains(&len) {
        return None;
    }
    compact
        .chars()
        .all(|c| matches!(c, '\u{4e00}'..='\u{9fff}'))
        .then_some(compact)
}

/// 提取纯汉字姓名或中英混排双语署名中的规范汉字姓名（如 `"Kaiyue 凯玥 WU 吴"` -> `"吴凯玥"`），
/// 与 `names_hard_conflict` 保持完全一致，防止同桶规划与中文名提升漏检混排汉字冲突。
pub fn extracted_han_name(name: &str) -> Option<String> {
    pure_han_name(name).or_else(|| parse_name(name).han_name)
}

/// 判断一个纯汉字姓名是否与学者当前展示名相容（可用于从英文/混排主名提升为中文主名）。
pub fn pure_han_compatible(current: &str, han: &str) -> bool {
    let Some(han) = pure_han_name(han) else {
        return false;
    };
    if names_hard_conflict(current, &han) {
        return false;
    }
    names_orcid_compatible(current, &han)
}

fn strip_han_latin_matching(mixed: &str, pure_han: &str) -> Option<String> {
    let is_han = |c: char| matches!(c, '\u{3400}'..='\u{9fff}');
    let mut saw_han = false;
    for ch in mixed.chars() {
        if is_han(ch) {
            saw_han = true;
            if !pure_han.contains(ch) {
                return None;
            }
        }
    }
    if !saw_han {
        return None;
    }
    let stripped = mixed.replace(is_han, " ");
    let trimmed = stripped.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// 提取拉丁名的 `(主名 token, 可选单字母中间名缩写)`，仅识别独立的单字母中间名（如 `Chao M. Wang` / `Wang, Chao M.`），
/// 绝不把双字中文拼音名（如 `Jianyu` / `Jian-Yu` / `Bo-Yuan`）误当作前缀匹配。
fn latin_base_and_middle_initial(name: &str) -> Option<(String, Option<char>)> {
    let folded = fold_latin(name);
    let tokens: Vec<&str> = folded
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.len() < 2 {
        return None;
    }
    let given_tokens: Vec<&str> = if let Some((_, r)) = folded.split_once([',', '，']) {
        r.split(|c: char| !c.is_ascii_alphabetic())
            .filter(|s| !s.is_empty())
            .collect()
    } else {
        let first = tokens[0];
        let last = tokens[tokens.len() - 1];
        if last.len() == 1 || (COMMON.contains(first) && !COMMON.contains(last) && first.len() > 1)
        {
            tokens[1..].to_vec()
        } else {
            tokens[..tokens.len() - 1].to_vec()
        }
    };
    match given_tokens.as_slice() {
        [first] if first.len() >= 2 => Some(((*first).to_owned(), None)),
        [first, mid] if first.len() >= 2 && mid.len() == 1 => {
            Some(((*first).to_owned(), mid.chars().next()))
        }
        _ => None,
    }
}

pub fn names_orcid_compatible(a: &str, b: &str) -> bool {
    if names_hard_conflict(a, b) {
        return false;
    }
    if name_match(a, b).is_some() {
        return true;
    }
    let (x, y) = (parse_name(a), parse_name(b));
    if x.canonical_key == "literal:" || y.canonical_key == "literal:" {
        return false;
    }
    // 兼容纯汉字与中英混排署名（如 "Y. 云 Zheng 郑" <-> "郑云"）：核对混排汉字均属于该纯汉字名后再按拉丁拼音核对。
    if (x.surname_py.is_none() || y.surname_py.is_none())
        && (pure_han_name(a).is_some() || pure_han_name(b).is_some())
    {
        if let Some(hb) = pure_han_name(b)
            && let Some(la) = strip_han_latin_matching(a, &hb)
            && names_orcid_compatible(&la, &hb)
        {
            return true;
        }
        if let Some(ha) = pure_han_name(a)
            && let Some(lb) = strip_han_latin_matching(b, &ha)
            && names_orcid_compatible(&ha, &lb)
        {
            return true;
        }
    }
    // 允许双常见姓反序（Yang Liu <-> Liu Yang）、独立单字母中间名（Chao Wang <-> Chao M. Wang）
    // 及多字母缩写（Hao-Ran Huang <-> H. R. Huang），但绝不放行不同全名或单/双字前缀串并（Jian vs Jianyu、Ying vs Yinghong）。
    let (Some(sx), Some(sy)) = (x.surname_py.as_deref(), y.surname_py.as_deref()) else {
        return false;
    };
    // 折叠 ü 的不同拼音写法（检索键仍保留原拼音）。
    let fold = |s: &str| {
        s.replace('ü', "u")
            .replace("lyu", "lu")
            .replace("lv", "lu")
            .replace("nv", "nu")
    };
    let same = |a: &str, b: &str| a == b || fold(a) == fold(b);
    if let (Some(gx), Some(gy)) = (x.given_py.as_deref(), y.given_py.as_deref()) {
        if same(sx, gy) && same(gx, sy) {
            return true;
        }
        if !same(sx, sy) {
            return false;
        }
        if same(gx, gy) {
            return true;
        }
        // 允许独立单字母中间名缩写（Chao Wang <-> Chao M. Wang、王超 <-> Chao M. Wang、
        // John M. Smith <-> John Michael Smith、Jian Y. Zhang <-> Jian-Yu Zhang / 张建宇），
        // 但严禁无中间名缩写的单字名直接做双字名前缀（Jian Zhang vs Jianyu Zhang、Bo Li vs Bo-Yuan Li）。
        let base_x = if x.han_name.is_some() {
            Some((gx.to_owned(), None))
        } else {
            latin_base_and_middle_initial(a)
        };
        let base_y = if y.han_name.is_some() {
            Some((gy.to_owned(), None))
        } else {
            latin_base_and_middle_initial(b)
        };
        if let (Some((bx, mx)), Some((by, my))) = (&base_x, &base_y)
            && (mx.is_some() || my.is_some())
            && (mx.is_none() || my.is_none() || mx == my)
            && same(bx, by)
        {
            return true;
        }
        let middle_expands = |with_mid: &Option<(String, Option<char>)>, full_g: &str| {
            let Some((base, Some(mid))) = with_mid else {
                return false;
            };
            let folded_base = fold(base);
            let folded_full = fold(full_g);
            folded_full
                .strip_prefix(folded_base.as_str())
                .is_some_and(|rest| rest.starts_with(*mid))
        };
        if middle_expands(&base_x, gy) || middle_expands(&base_y, gx) {
            return true;
        }
        // 多字母缩写（如 "H. R. Huang" / "W -T Ye" -> given_py="hr"/"wt" 对 "haoran"/"wentao"）
        let (short, long) = if gx.len() <= gy.len() { (gx, gy) } else { (gy, gx) };
        if short.len() == 2
            && long.len() > 2
            && short.chars().next() == long.chars().next()
            && short
                .chars()
                .nth(1)
                .is_some_and(|second| long[1..].contains(second))
            && (is_double_initial(a) ^ is_double_initial(b))
        {
            return true;
        }
        return false;
    }
    same(sx, sy) && x.given_initial == y.given_initial
}

fn effective_full_names<'a>(primary: &'a str, aliases: &'a [String]) -> Vec<&'a str> {
    if parse_name(primary).kind == NameKeyKind::Canonical && !is_double_initial(primary) {
        vec![primary]
    } else {
        aliases
            .iter()
            .map(String::as_str)
            .filter(|a| {
                parse_name(a).kind == NameKeyKind::Canonical
                    && !is_double_initial(a)
                    && names_orcid_compatible(primary, a)
            })
            .collect()
    }
}

/// 校验双方有效全名集合在 Layer-0 同 ORCID 拼写复核语义下是否均满足 `names_orcid_review_worthy`（兼防首字母桥接）。
pub fn effective_full_names_review_worthy(
    name_a: &str,
    aliases_a: &[String],
    name_b: &str,
    aliases_b: &[String],
) -> bool {
    let full_a = effective_full_names(name_a, aliases_a);
    let full_b = effective_full_names(name_b, aliases_b);
    for fa in &full_a {
        for fb in &full_b {
            if names_hard_conflict(fa, fb) || !names_orcid_review_worthy(fa, fb) {
                return false;
            }
        }
    }
    true
}

/// 学者对姓名兼容性检查：
/// 1) 任意纯汉字名硬冲突直接拒绝；
/// 2) 双方主名必须兼容（彻底禁止 Jian Zhang vs Jing Zhang、Jian Zhang vs Jianyu Zhang、Jian Zhang vs 张靖 等串并）；
/// 3) 防止首字母主名桥接（如主名为 J. Zhang 且已含别名 Jian Zhang 的学者再吸收 Jing Zhang）。
pub fn scholars_name_compatible(
    name_a: &str,
    aliases_a: &[String],
    name_b: &str,
    aliases_b: &[String],
) -> bool {
    for na in std::iter::once(name_a).chain(aliases_a.iter().map(String::as_str)) {
        for nb in std::iter::once(name_b).chain(aliases_b.iter().map(String::as_str)) {
            if names_hard_conflict(na, nb) {
                return false;
            }
        }
    }
    if !names_orcid_compatible(name_a, name_b) {
        return false;
    }
    let full_a = effective_full_names(name_a, aliases_a);
    let full_b = effective_full_names(name_b, aliases_b);
    for fa in &full_a {
        for fb in &full_b {
            if !names_orcid_compatible(fa, fb) {
                return false;
            }
        }
    }
    true
}

/// 待归属署名与候选学者的姓名兼容性检查：阻止不同全名署名归属及首字母主名桥接。
pub fn scholar_credit_name_compatible(
    scholar_name: &str,
    scholar_aliases: &[String],
    credit_name: &str,
) -> bool {
    for ns in std::iter::once(scholar_name).chain(scholar_aliases.iter().map(String::as_str)) {
        if names_hard_conflict(ns, credit_name) {
            return false;
        }
    }
    if !names_orcid_compatible(scholar_name, credit_name) {
        return false;
    }
    if parse_name(credit_name).kind == NameKeyKind::Canonical {
        for fs in effective_full_names(scholar_name, scholar_aliases) {
            if !names_orcid_compatible(fs, credit_name) {
                return false;
            }
        }
    }
    true
}

/// 判定候选别名/历史署名能否写入 `scholar_name_keys`：
/// - 主名本身总是入索引；
/// - 非主名必须与主名兼容，彻底阻断 OpenAlex 脏署名污染其他姓名桶；
/// - 全名学者不写冗余 `initial:*` 键（`load` 与 `index_credits_collect` 已支持 `full:{prefix}%` 前缀扩展）；
/// - 纯缩写主名学者不从脏署名派生冲突的 `full:*` 键。
pub fn indexable_name_key(primary_name: &str, candidate_name: &str) -> Option<(String, &'static str)> {
    let primary = parse_name(primary_name);
    let kind_str = |k: NameKeyKind| match k {
        NameKeyKind::Canonical => "canonical",
        NameKeyKind::Initial => "initial",
    };
    if candidate_name == primary_name {
        return Some((primary.canonical_key, kind_str(primary.kind)));
    }
    if !names_orcid_compatible(primary_name, candidate_name) {
        return None;
    }
    let cand = parse_name(candidate_name);
    if cand.canonical_key == "literal:" {
        return None;
    }
    if primary.kind != cand.kind {
        return None;
    }
    Some((cand.canonical_key, kind_str(cand.kind)))
}
fn is_double_initial(name: &str) -> bool {
    let folded = fold_latin(name);
    let tokens: Vec<_> = folded
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| !s.is_empty())
        .collect();
    tokens.len() == 3 && tokens.iter().filter(|t| t.len() == 1).count() == 2
}
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 2 {
        return 3;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}
/// 判断同 ORCID 但未通过自动兼容检查的一对姓名，是「值得人工裁决的拼写/混排变体」
/// 还是「明显不同人的上游脏 ORCID（应静默跳过，不污染例外裁决队列）」。
pub fn names_orcid_review_worthy(a: &str, b: &str) -> bool {
    if names_orcid_compatible(a, b) {
        return true;
    }
    let (x, y) = (parse_name(a), parse_name(b));
    // 同拼音异汉字（如 黄浩 / 黄昊）值得人工核实
    if x.canonical_key != "literal:" && x.canonical_key == y.canonical_key {
        return true;
    }
    // 中英混排署名（如 "Luis C. 子山 Ho 何" vs "Luis C. Ho"）：剥离汉字后若兼容则送人工
    let is_han = |c: char| matches!(c, '㐀'..='鿿');
    if a.chars().any(is_han) ^ b.chars().any(is_han) {
        let sa = a.replace(is_han, " ");
        let sb = b.replace(is_han, " ");
        if !sa.trim().is_empty() && !sb.trim().is_empty() && names_orcid_compatible(&sa, &sb) {
            return true;
        }
    }
    if let (Some(sx), Some(sy), Some(gx), Some(gy)) = (
        x.surname_py.as_deref(),
        y.surname_py.as_deref(),
        x.given_py.as_deref(),
        y.given_py.as_deref(),
    ) {
        if sx == sy {
            let dist = edit_distance(gx, gy);
            let min_len = gx.len().min(gy.len());
            return (dist == 1 && min_len >= 3) || (dist == 2 && min_len >= 5);
        }
        if gx == gy && gx.len() >= 3 && edit_distance(sx, sy) == 1 {
            return true;
        }
    }
    false
}
pub(super) fn name_match(a: &str, b: &str) -> Option<(&'static str, f64)> {
    let (x, y) = (parse_name(a), parse_name(b));
    if x.han_name
        .as_ref()
        .zip(y.han_name.as_ref())
        .is_some_and(|(a, b)| a != b)
        || x.canonical_key == "literal:"
    {
        return None;
    }
    if x.canonical_key == y.canonical_key {
        return Some(if normalized_name(a) == normalized_name(b) {
            ("exact_name", 0.85)
        } else {
            ("exact_full", 0.90)
        });
    }
    ([x.kind, y.kind].contains(&NameKeyKind::Initial)
        && x.surname_py == y.surname_py
        && x.given_initial == y.given_initial)
        .then_some(("initial_match", 0.68))
}
