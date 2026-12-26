# Technical Design: `02-collection-control`

## 1 权威引用（禁止复述业务原文，按编号对齐）

- 统一 OpenAPI 3.1：[`docs/dev/contracts/openapi.json`](../../../../docs/dev/contracts/openapi.json)
- 数据库物理基线：[`infra/postgres/migrations/0001_initial_schema.sql`](../../../../infra/postgres/migrations/0001_initial_schema.sql)
- 架构与 ADR：[`docs/dev/architecture/02-系统架构设计说明书.md`](../../../../docs/dev/architecture/02-系统架构设计说明书.md)、[`05-架构决策记录ADR.md`](../../../../docs/dev/architecture/05-架构决策记录ADR.md)

## 2 关键实现约束与必防反例

- 支持 `api`/`html`/`file`/`manual_public` 四类取得方式；新建来源一律 disabled；凭据只存 `credential_ref`（DI07/DI12/DI24/DI31）。
- upload_import_file 采用 `multipart/form-data` 二进制上传（JSONL/文本 PDF ≤20MiB），通过 `state.config.s3_*` 写入 RustFS/S3 私有桶 `s3_bucket_raw_sources`；预览 30 分钟有效且单次消费。
- 每来源最多一个 queued/running/retrying 任务（部分唯一索引兜底）；停止递增 execution_version 并撤销租约。
- 网络抓取与重定向必须执行逐跳 DNS 解析 IP 检查，阻断本地/回环/私网/云元数据地址，最多 3 次重定向（DI09）。

## 3 提交前自检命令

```bash
cd backend && cargo test -p share-mod-collection
```
