# Verification Scenarios: `08-audit-ops`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## AC30 (`retry_dead_letter`)
- **Given**：批准已提交，SMTP故障
- **When**：首次及5次重试失败后人工重发
- **Then**：绑定不回滚；站内通知唯一；dead可见；重发不重复批准
- **涉及操作**：`retry_dead_letter, list_dead_letters, list_notifications, read_notification`

## AC31 (`query_audit`)
- **Given**：含验证码、密码、令牌的正常测试流程
- **When**：管理员与普通账号分别查日志
- **Then**：管理员能查动作及版本，普通用户403；秘密和证明正文均不在日志
- **涉及操作**：`query_audit`

## AC39 (`retry_dead_letter`)
- **Given**：同一事件两名接收人，一人已发送一人死信
- **When**：按死信attempt_id重发
- **Then**：只重新发送失败收件人，站内通知和业务决定不增加
- **涉及操作**：`retry_dead_letter`

