//! 模块 `share-mod-claim`（OpenSpec Change: `openspec/changes/05-portal-claim/`）
//! 职责：学者门户展示维护、7 态认领闭环与绑定争议
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单。

pub const MODULE_ID: &str = "05-portal-claim";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "05-portal-claim");
    }
}
