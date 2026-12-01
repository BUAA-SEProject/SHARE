//! 模块 `share-mod-collection`（OpenSpec Change: `openspec/changes/02-collection-control/`）
//! 职责：来源登记、文件上传预览与采集任务调度控制
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单。

pub const MODULE_ID: &str = "02-collection-control";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "02-collection-control");
    }
}
