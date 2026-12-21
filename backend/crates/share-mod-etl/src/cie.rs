//! Pre-extracted tables of the registered 2025 CIE official award list.
use crate::envelope::SourceRecord;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use share_domain::{AchievementType, DataScope};
use std::path::{Path, PathBuf};

const ANNOUNCEMENT: &str =
    "https://www.cie.org.cn/static/upload/file/20260126/1769413358189994.pdf";

#[derive(Debug, PartialEq, Eq)]
pub enum TableError {
    ReadFailed,
    Malformed,
    Layout,
    Sequence,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    page: u16,
    cells: Vec<Option<String>>,
}

fn path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/dev/evidence/data-source-tests/2026-10-24/round3/cie_pdf/tables.json")
}

/// Only the registered historical artifact establishes official status.
/// Other editions and unverified uploads must not inherit this provenance.
pub fn archive() -> Result<Vec<SourceRecord>, TableError> {
    parse_table(&std::fs::read(path()).map_err(|_| TableError::ReadFailed)?)
}

const PERSONAL: &[&str] = &[
    "序号",
    "姓名",
    "专业技术职称",
    "所在单位",
    "专业方向",
    "提名者",
];
const YOUTH: &[&str] = &[
    "序号",
    "姓名",
    "性别",
    "年龄",
    "专业技术职称",
    "所在单位",
    "专业方向",
    "提名者",
];
const PROJECT: &[&str] = &[
    "序号",
    "奖种",
    "项目名称",
    "主要完成人",
    "主要完成单位",
    "提名者",
];
const THIRD: &[&str] = &["序号", "奖种", "项目名称", "完成人", "完成单位", "提名者"];

pub(crate) fn parse_table(bytes: &[u8]) -> Result<Vec<SourceRecord>, TableError> {
    if bytes.len() > 1024 * 1024 {
        return Err(TableError::Malformed);
    }
    let rows: Vec<Row> = serde_json::from_slice(bytes).map_err(|_| TableError::Malformed)?;
    let mut rows = rows.into_iter().peekable();
    let mut result = Vec::new();
    // Numbering continues across pages but resets for each section. Check
    // the last sequence too: a truncated final page can otherwise look valid.
    for (pages, label, headers, total) in [
        (1..=1, "创新成就奖（个人）", PERSONAL, 1),
        (2..=2, "青年科学家奖", YOUTH, 17),
        (3..=8, "一等奖", PROJECT, 40),
        (9..=14, "二等奖", PROJECT, 54),
        (15..=20, "三等奖", THIRD, 75),
    ] {
        let mut sequence = 0;
        for page in pages {
            let heading = rows.next().ok_or(TableError::Layout)?;
            let header = rows.next().ok_or(TableError::Layout)?;
            if heading.page != page
                || header.page != page
                || heading.cells.len() != headers.len()
                || heading.cells[0].as_deref() != Some(label)
                || heading.cells[1..].iter().any(Option::is_some)
                || !header
                    .cells
                    .iter()
                    .map(|v| v.as_deref().unwrap_or_default().replace('\n', ""))
                    .eq(headers.iter().copied())
            {
                return Err(TableError::Layout);
            }
            let start = sequence;
            while let Some(row) = rows.next_if(|r| r.page == page) {
                if row.cells.len() != headers.len() {
                    return Err(TableError::Layout);
                }
                sequence += 1;
                if row.cells[0].as_deref() != Some(sequence.to_string().as_str()) {
                    return Err(TableError::Sequence);
                }
                result.push(record(row, label, sequence)?);
            }
            if sequence == start {
                return Err(TableError::Layout);
            }
        }
        if sequence != total {
            return Err(TableError::Sequence);
        }
    }
    if rows.next().is_some() {
        return Err(TableError::Layout);
    }
    Ok(result)
}

fn record(row: Row, section: &str, sequence: usize) -> Result<SourceRecord, TableError> {
    let mut fields = Map::from_iter([
        ("award_year".into(), json!(2025)),
        ("source_page".into(), json!(row.page)),
        ("status".into(), json!("正式授奖")),
    ]);
    let (source_record_id, title, source_fields) = if row.page <= 2 {
        fields.insert("award_category".into(), json!(section));
        let mut private = fields.clone();
        private.insert("personal_award".into(), json!(true));
        private.insert("cells".into(), json!(row.cells));
        (
            format!("2025:{section}:{sequence}"),
            section.to_owned(),
            private,
        )
    } else {
        let text = |i: usize| {
            row.cells[i]
                .as_deref()
                .unwrap_or_default()
                .replace('\n', "")
        };
        let category = match text(1).as_str() {
            "自然科学" => "自然科学奖",
            "技术发明" => "技术发明奖",
            "科技进步" => "科技进步奖",
            _ => return Err(TableError::Layout),
        };
        let title = text(2).split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() || title.contains('\0') || title.chars().count() > 500 {
            return Err(TableError::Layout);
        }
        let organizations = text(4);
        fields.insert("award_category".into(), json!(category));
        fields.insert("grade".into(), json!(section));
        fields.insert("persons_raw".into(), json!(text(3)));
        fields.insert(
            "organizations_raw".into(),
            if organizations.is_empty() {
                Value::Null
            } else {
                Value::String(organizations)
            },
        );
        fields.insert("nominator".into(), json!(text(5)));
        (
            format!("2025:{category}:{section}:{sequence}"),
            title,
            fields.clone(),
        )
    };
    Ok(SourceRecord {
        kind: AchievementType::Award,
        source: "cie_award".into(),
        source_url: Some(ANNOUNCEMENT.into()),
        data_scope: DataScope::Real,
        source_record_id,
        title,
        fields,
        source_fields,
    })
}

#[cfg(test)]
#[path = "cie_tests.rs"]
mod tests;
