//! 模块 `share-mod-governance`（OpenSpec Change: `openspec/changes/06-governance-taxonomy/`）
//! 职责：补录更正、合并拆分、复核队列、分类版本与隐私异议
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单。

pub const MODULE_ID: &str = "06-governance-taxonomy";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "06-governance-taxonomy");
    }
}
