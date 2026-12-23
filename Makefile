.PHONY: help env infra-up infra-down infra-reset infra-ps db-shell init-storage init-search verify-search verify-schema check-docs check-contracts check-rust check-all smoke-prod

COMPOSE := docker compose
UV := uv

help:
	@echo "SHARE 开发与校验常用命令："
	@echo "  make env                 生成本地 .env（从 .env.example 复制，不覆盖已有文件）"
	@echo "  make infra-up            启动本地基础服务（PostgreSQL 17 + OpenSearch 2.18 + RustFS + Mailpit）"
	@echo "  make infra-ps            查看本地基础服务状态"
	@echo "  make infra-down          停止本地基础服务（保留数据卷）"
	@echo "  make infra-reset         停止服务并清空本地数据卷（重置数据库/索引/对象存储）"
	@echo "  make db-shell            连接本地 PostgreSQL 容器执行 psql"
	@echo "  make init-storage        初始化 RustFS/S3 私有桶（share-raw-sources 与 share-claim-proofs）"
	@echo "  make init-search         按 OpenSearch v2 映射初始化 share_works 与 share_scholars 索引"
	@echo "  make verify-search       在运行中的 OpenSearch 2.18 上执行 v2 检索与 PIT 原型验证"
	@echo "  make verify-schema       在运行中的 PostgreSQL 容器上执行 Schema v2 约束反例验证（自动回滚）"
	@echo "  make check-docs          校验全部 Markdown 链接、契约 JSON、OpenAPI 映射与敏感信息"
	@echo "  make check-contracts     运行 jsonschema 全量正反例契约校验（validate_design_input.py）"
	@echo "  make check-rust          自动加载 .env 并运行 Rust Cargo Workspace 编译与测试（含数据库冻结测试）"
	@echo "  make check-all           一次性运行 check-docs + check-contracts + check-rust"

env:
	@if [ ! -f .env ]; then cp .env.example .env && echo "Created .env from .env.example"; else echo ".env already exists"; fi

infra-up:
	$(COMPOSE) up -d

infra-ps:
	$(COMPOSE) ps

infra-down:
	$(COMPOSE) down

infra-reset:
	$(COMPOSE) down -v

db-shell:
	$(COMPOSE) exec postgres psql -U $${POSTGRES_USER:-share_dev} -d $${POSTGRES_DB:-share}

init-storage:
	python3 infra/rustfs/init-buckets.py

init-search:
	./infra/opensearch/init-index.sh

verify-search:
	./infra/opensearch/init-index.sh --verify

verify-schema:
	$(COMPOSE) exec -T postgres psql -U $${POSTGRES_USER:-share_dev} -d $${POSTGRES_DB:-share} -v ON_ERROR_STOP=1 < infra/postgres/verify_schema_v2.sql

check-docs:
	python3 scripts/check_repo_integrity.py

check-contracts:
	$(UV) run --with jsonschema python3 scripts/validate_design_input.py

check-rust:
	bash -lc 'set -a; [ -f .env ] && source .env; set +a; cd backend && cargo test --workspace'

check-all: check-docs check-contracts check-rust

smoke-prod:
	bash scripts/deploy/smoke_check.sh https://share.ubaa.top
