# Verification Scenarios: `10-web-console`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## FE-CON-01 账号认证、会话恢复与 CSRF 闭环
- **Given**：用户访问 `/console/register`、`/console/activate`、`/console/login`、`/console/reset-password`。
- **When**：完成注册、激活、登录、刷新页面恢复会话（`get_session`）与修改密码。
- **Then**：全部使用同源 Cookie（不存 localStorage），`apiClient` 自动同步 `X-CSRF-Token`，非幂等认证接口不强加 `Idempotency-Key`。

## FE-CON-02 门户认领 7 态向导、ORCID 302 跳转与门户维护
- **Given**：已登录用户进入 `/console/claims/new`、`/console/claims/:claim_id` 与 `/console/portal`。
- **When**：提交 1—5 条公开 HTTPS 材料（已有门户时填写 `multi_portal_reason`），点击 ORCID 验证触发 `startOrcidNavigation(claimId)` 顶层导航，并在回调页 `?orcid=completed` 查看验证状态。
- **Then**：按 `/api/v1/capabilities` 动态显隐邮箱/ORCID/人工渠道，写操作均携带 `generateIdempotencyKey()` 与乐观锁 `expected_version`。

## FE-CON-03 管理员来源导入、审核、治理与审计后台
- **Given**：管理员登录 `/console/admin/*`。
- **When**：通过 `uploadImportFile({ file, declaredFormat })` 上传 JSONL/PDF 并查看 30 分钟预览、控制采集任务、审核认领（展示 `multi_portal_reason` 与自审提示）、处理复核队列/补录更正/合并拆分/隐私异议与死信重发。
- **Then**：请求体严格匹配 `schema.d.ts`（含 `scope`、`source_record_version`、`expected_versions`），服务端 403/409/422 错误码可读展示 `message` 与 `request_id`。

## FE-CON-04 类型零漂移与构建门禁
- **Then**：`cd frontend && npm run gen:api && npm run type-check && npm run build` 0 报错且 `schema.d.ts` 无未提交漂移。

