/**
 * 统一 API 客户端占位（00-foundation）。
 * 运行 `npm run gen:api` 从 `docs/dev/contracts/openapi.json` 生成强类型 schema.d.ts 后接入 `openapi-fetch`。
 * 所有写请求须附带同源 Cookie 会话、X-CSRF-Token 与 Idempotency-Key（ADR08）。
 */
export const API_BASE_URL = '/api/v1'
