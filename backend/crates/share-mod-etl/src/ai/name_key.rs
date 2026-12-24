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

pub(super) fn normalized_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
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
    let tokens: Vec<_> = name
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.len() < 2 {
        return None;
    }
    let first = tokens[0];
    let last = tokens[tokens.len() - 1];
    let (family, given) = if let Some((l, r)) = name.split_once([',', '，']) {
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
    let lower = name.to_lowercase();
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
    if x.surname_py.is_some() && x.surname_py == y.given_py && x.given_py == y.surname_py {
        return true;
    }
    if x.surname_py.is_some()
        && x.surname_py == y.surname_py
        && let (Some(gx), Some(gy)) = (x.given_py.as_deref(), y.given_py.as_deref())
    {
        let (short, long) = if gx.len() <= gy.len() { (gx, gy) } else { (gy, gx) };
        if short.len() >= 2 && long.starts_with(short) {
            return true;
        }
        // 多字母缩写（如 "H. R. Huang" -> given_py="hr" 对 "haoran"）
        if short.len() == 2
            && long.len() > 2
            && short.chars().next() == long.chars().next()
            && (a.contains('.') ^ b.contains('.'))
        {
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
