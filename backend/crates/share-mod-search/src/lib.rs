//! 模块 `share-mod-search`（OpenSpec Change: `openspec/changes/04-search-projection/`）
//! 职责：OpenSearch 检索投影、加权 BM25、PIT 与逐页核对
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单。

pub const MODULE_ID: &str = "04-search-projection";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "04-search-projection");
    }
}
