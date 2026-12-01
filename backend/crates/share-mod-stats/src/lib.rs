//! 模块 `share-mod-stats`（OpenSpec Change: `openspec/changes/07-stats-coauthor/`）
//! 职责：统计汇总与交互式合作网络最短路径
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单。

pub const MODULE_ID: &str = "07-stats-coauthor";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "07-stats-coauthor");
    }
}
