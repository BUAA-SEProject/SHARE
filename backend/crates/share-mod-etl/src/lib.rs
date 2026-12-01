//! 模块 `share-mod-etl`（OpenSpec Change: `openspec/changes/03-etl-pipeline/`）
//! 职责：多源适配清洗、去重消歧与批次回执
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单。

pub const MODULE_ID: &str = "03-etl-pipeline";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "03-etl-pipeline");
    }
}
