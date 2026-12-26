# Verification Scenarios: `01-auth-sessions`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## AC01 (`register`)
- **Given**：无账号，SMTP测试替身可用
- **When**：合法注册、激活、登录
- **Then**：pending不能登录；有效激活后active；普通用户没有管理权限
- **涉及操作**：`register, activate_account, resend_activation, login, logout, get_session`

## AC02 (`set_account_status`)
- **Given**：账号有会话及门户绑定
- **When**：管理员禁用后用旧会话写门户
- **Then**：旧会话拒绝；门户仍公开；恢复须重新登录，不产生第二绑定
- **涉及操作**：`set_account_status, list_accounts, edit_portal`

## AC03 (`confirm_password_reset`)
- **Given**：已有登录会话和一个有效重置令牌
- **When**：重置后重放令牌并使用旧会话
- **Then**：只第一次改密码；重放拒绝；所有旧会话失效
- **涉及操作**：`confirm_password_reset, request_password_reset, change_password`

## AC04 (`set_admin_role`)
- **Given**：只剩一个active管理员
- **When**：执行撤角色或自禁
- **Then**：拒绝且保留管理员；记录管理失败审计
- **涉及操作**：`set_admin_role`

## AC36 (`get_session`)
- **Given**：备份后的账号/绑定已被撤销
- **When**：隔离恢复并准备上线
- **Then**：重放安全撤销审计；不可用则全部会话失效并冻结编辑，不恢复旧权限
- **涉及操作**：`get_session`

## AC47 (`expire_pending_accounts`)
- **Given**：pending超过24小时，没有业务关联
- **When**：清理后重新注册同用户名邮箱
- **Then**：清理释放唯一性，旧激活令牌无效，保留最小审计
- **涉及操作**：`expire_pending_accounts`

## AC59 (`get_capabilities`)
- **Given**：SMTP与ORCID均未配置
- **When**：读取能力、注册、发起ORCID认领
- **Then**：capabilities显示邮箱与ORCID渠道关闭、人工渠道开放；注册503 CHANNEL_UNAVAILABLE且不留半成品账号；start_orcid 503
- **涉及操作**：`get_capabilities, register, start_orcid`

