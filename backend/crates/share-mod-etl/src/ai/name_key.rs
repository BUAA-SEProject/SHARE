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
    text.chars()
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

/// 判断一个纯汉字姓名是否与学者当前展示名相容（可用于从英文/混排主名提升为中文主名）。
pub fn pure_han_compatible(current: &str, han: &str) -> bool {
    let Some(han) = pure_han_name(han) else {
        return false;
    };
    if names_hard_conflict(current, &han) {
        return false;
    }
    if names_orcid_compatible(current, &han) {
        return true;
    }
    // 兼容中英混排主名（如 "Y. 云 Zheng 郑" vs "郑云"）：剥离汉字后与该中文名拼音兼容即放行。
    let is_han = |c: char| matches!(c, '\u{3400}'..='\u{9fff}');
    if current.chars().any(is_han) {
        let stripped = current.replace(is_han, " ");
        if !stripped.trim().is_empty() && names_orcid_compatible(&stripped, &han) {
            return true;
        }
    }
    false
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
    // 同 ORCID 下允许双常见姓反序（Yang Liu <-> Liu Yang）及全名带中间名/多字母缩写（Chao Wang <-> Chao M. Wang, Hao-Ran Huang <-> H. R. Huang），但绝不放行两个不同全名（Chen Wang vs 王超）。
    let (Some(sx), Some(sy)) = (x.surname_py.as_deref(), y.surname_py.as_deref()) else {
        return false;
    };
    // 只在 ORCID 核对时折叠 ü 的不同写法，检索键仍保留原拼音。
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
        let (short, long) = if gx.len() <= gy.len() { (gx, gy) } else { (gy, gx) };
        if short.len() >= 2 && long.starts_with(short) {
            return true;
        }
        // 多字母缩写（如 "H. R. Huang" / "W -T Ye" -> given_py="hr"/"wt" 对 "haoran"/"wentao"）
        if short.len() == 2
            && long.len() > 2
            && short.chars().next() == long.chars().next()
            && (is_double_initial(a) ^ is_double_initial(b))
        {
            return true;
        }
        return false;
    }
    same(sx, sy) && x.given_initial == y.given_initial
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
