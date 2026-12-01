//! 模块 `share-mod-auth`（OpenSpec Change: `openspec/changes/01-auth-sessions/`）
//! 职责：账号注册、激活、服务端会话与权限管理
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单。

pub const MODULE_ID: &str = "01-auth-sessions";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "01-auth-sessions");
    }
}
