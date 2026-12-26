# 架构决策记录（ADR）

版本 2.0（Architecture 2.0），2026年12月26日（历史版本：1.0—1.3版为2026年11月15—17日，1.4版为2026年12月1日）。

本文件共收录 **`ADR01`—`ADR13` 计 13 条核心架构决策**。每条 ADR 包含状态、背景、备选方案比较、决策与后果五个部分。状态在“提议 / 已接受 / 已废弃 / 被取代”基础上，据实标注截至 `HEAD`（2026-12-26）的代码落地、生产验证或后续演进扩展关系。

---

## ADR01 业务核心采用模块化单体

状态：已接受（已实现验证；统一 8 个后端业务 crate 与 7 个跨模块同事务 `TxServices`）

背景：认领、绑定、审核、治理裁决和审计要求在同一数据库事务内保持强一致；10 人课程团队与多智能体并行开发需要严格控制跨服务联调成本与越界写表风险。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 无边界单体 | 初期编码最快 | 模块互相直接写表，状态机与审计极易失控，并行开发合并冲突严重 |
| 模块化单体（选中） | 审批与治理写操作可单事务原子完成；进程内调用零网络开销；部署单元少 | 在线核心统一编译发布；必须依靠编译期模块边界约束写表权限 |
| 七类独立微服务 | 各服务可独立扩容和发布 | 跨服务分布式事务需 Saga 补偿；鉴权、链路追踪与运维成本远超团队规模 |

决策：按领域职责将后端划分为公共底座（`share-domain`、`share-core`、`share-storage`）与 8 个相互零循环依赖的业务模块 crate（`01-auth-sessions`、`02-collection-control`、`03-etl-pipeline`、`04-search-projection`、`05-portal-claim`、`06-governance-taxonomy`、`07-stats-coauthor`、`08-audit-ops`）。在线请求由 `share-api` 统一装配并共享 PostgreSQL 17 权威库；跨模块同事务协作仅通过 `share-core` 冻结的 7 个 `TxServices` trait 完成，严禁跨模块直接写对方独占表；后台重负载拆分为 `share-collector` 与 `share-projector` 两个独立进程。

后果：彻底消除了跨服务分布式事务补偿复杂度，支撑 10 个模块任务包零冲突合入 `main`；在线 API 模块须随 `share-api` 统一构建原子发布。已通过 `foundation_freeze` 架构边界测试与 100 并发认领批准冲突测试验证。

---

## ADR02 采集采用数据库持久任务与处理流水线

状态：已接受（已实现验证；演进为 `share-collector` 双连接池隔离、多源真实适配器与 `estimated_total` 进度估算，关联 ADR09）

背景：外部学术数据源（OpenAlex、OpenAlex Awards、The Lens Patents、NSF、离线公报文件）网络延迟高、存在限流与中途断连，在线管理接口绝不能同步等待抓取完成。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 请求内同步采集 | 调用链最短 | HTTP 请求必然超时；进程重启后抓取进度与部分入库状态无法恢复 |
| 外部消息中间件（Kafka / RabbitMQ） | 队列吞吐上限高 | 单机多维护一套重型中间件；任务游标水位与规范成果入库仍需数据库同事务对齐 |
| 数据库持久任务加租约与批次回执（选中） | 与规范数据同库，游标水位、Outbox 与数据可单事务原子提交 | 需合理控制轮询间隔、单批大小与数据库连接池隔离 |

决策：采用 PostgreSQL 持久任务表（`collection_tasks`，含迁移 `0010` 跨续跑规模估算列 `estimated_total`）、私有对象存储原始载荷归档（RustFS `stored_import_files` / raw bucket）与管道过滤器 ETL。`share-collector` 按来源预算抓取并并发归档原始记录，经映射、清洗、去重、受控术语提取与署名消歧后，在单数据库事务内同时提交规范实体、来源映射、统计计数、游标水位、`outbox_events` 以及 `(task_id, batch_seq)` 唯一批次回执（`collection_batch_receipts`）。重复批次直接返回既有回执，提交前二次复查任务租约与停止状态以拦截迟到写入。

后果：无需维护 Kafka 集群即可实现断点续跑与严格批次幂等；目前已稳定支撑 OpenAlex、OpenAlex Awards、The Lens 专利与海淀公开文件等约 9.3 万真实学术成果及 1 万/100 万模拟基准集入库。

---

## ADR03 权威库与检索索引通过事务 outbox 连接

状态：已接受（已实现验证；演进为 `share-projector` 6 协程隔离消费与 `housekeeping_worker` 周期自洁，关联 ADR11）

背景：若业务请求在提交 PostgreSQL 后同步双写检索引擎或同步发送 SMTP 邮件，任一下游抖动都会造成“库已改而索引未更”的双写缺口或拖垮在线请求延迟。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 在线请求同步双写 | 无异步传播窗口 | 检索引擎或邮件瞬时故障即导致数据分裂或接口雪崩 |
| 两阶段分布式事务（2PC） | 理论强一致 | OpenSearch 与 SMTP 不支持 XA 事务，工程不可行 |
| 同事务 Outbox + 幂等消费者（选中） | 业务事实与待发事件原子落盘，永不漏发且支持重放 | 普通更新存在秒级最终一致传播延迟；需定期清理历史已消费事件 |

决策：所有影响公开检索、统计图谱或用户通知的业务变更，均在业务事务内通过 `share-storage` 单条 SQL 写入 `outbox_events` 与消费者投递表 `outbox_consumer_deliveries`（仅携带事件 ID、对象类型、对象 ID、版本号、优先级与时间戳，绝不复制敏感证明正文）。`share-projector` 按消费者独立轮询、至少一次投递，使用对象版本号与墓碑机制拒绝乱序旧事件回写；确认下游成功后才推进该消费者状态，通知投递失败指数退避并进入死信表（`/admin/delivery-dead-letters` 可查询重发）。

后果：在线写接口与外部检索引擎、SMTP 完全解耦；为防止高吞吐入库后 Outbox 表膨胀，在 Architecture 2.0 中配套引入了 `housekeeping_worker` 周期分批清理与表级激进 `autovacuum`（见 ADR11）。

---

## ADR04 公开状态按对象核对，快照使用检索引擎时间点读视图

状态：已接受（已实现验证；取代 1.2 版“全局公开版本控制读取”，并在 Wave 1–3 演进为滚动 PIT 复用池与 `takedown_ver` 硬下架版本分离，关联 ADR11）

背景：DI21 要求管理员下架或隐藏成果/学者后立即停止对外暴露，DI20/DI21 同时要求同一检索会话翻页无重无漏且返回查询时刻 `total`。早期 1.2 版设计的“全局公开版本号 + 逐查询物化完整 ID 列表”在复核中被证明会导致日常单条下架引发全站检索返回 `503`，且百万级宽泛查询物化 ID 列表内存不可控。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 缓存 TTL 自然过期 | 实现最简单 | TTL 窗口内持续泄露已下架或涉隐私异议对象，违反 DI21 |
| 全局公开版本屏障（1.2 版废弃） | 一致性推理简单 | 任一对象下架均阻塞全站检索返回 503，系统可用性脆弱 |
| 逐查询物化完整 ID 顺序 | 不依赖检索引擎快照原语 | 宽泛查询需物化 $10^5$—$10^6$ 个 UUID，存储与首屏延迟失控 |
| OpenSearch PIT + `search_after` + 逐页核对权威库发布状态（选中） | 下架毫秒级即时生效且零 503；翻页快照稳定，无需物化全量 ID | 每页返回前增加一次最多 50 个 `public_id` 的权威库主键/索引批量查询；本页剔除项不跨页补位 |

决策：检索分页基于 OpenSearch Point-in-Time（PIT）读视图加确定性 `search_after` 排序游标（有效期 10 分钟），`total` 定义为打开 PIT 快照时刻的索引命中总数。每页（上限 50 条）在返回客户端前，用本页 `public_id` 列表批量回查 PostgreSQL 权威发布状态，即时剔除已非 `published` 的对象并返回 `visibility_adjusted` 与 `removed_in_page`。同时 `search_projector` 按 `priority = 1` 优先消费可见性变更事件写入版本墓碑。

后果：彻底消除下架导致的检索 503 故障，确保隐私异议与违规下架零窗口期生效；针对高并发下频繁创建 PIT 的段资源开销，已在 ADR11 中进一步通过 `SHARE_SEARCH_PIT_CACHE_SECS` 滚动 PIT 池优化。

---

## ADR05 统计按演进式预聚合落地，合作图按论文证据构建邻接投影

状态：已接受（已实现并由 ADR10、ADR11、ADR13 全面扩展为分区增量统计、下架抢占合并、Team Atlas 超图星图与多维关键词洞察）

背景：在十万至百万级成果规模下，每次请求实时全表扫描去重聚合无法稳定满足统计 P95 ≤ 3 秒与合作路径交互延迟预算；但初期一次性构建全维立方体又会阻塞核心功能闭环。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 每次请求全表实时聚合 | 零投影维护成本 | 大规模数据高并发下 CPU 与 I/O 迅速饱和，P95 远超 3 秒 |
| 首版一步到位构建全维立方体 | 理论读延迟最低 | 维度组合爆炸，局部失效状态机在需求早期开发代价过高 |
| 演进式预聚合汇总表 + 论文确认作者图投影（选中） | 严格保障去重口径与 DI21 下架 `503 VIEW_REBUILDING` 契约，可随压测平滑深化 | 需随真实数据规模演进增量分区重算与多维交叉表 |

决策：在 PostgreSQL 中建立版本化统计汇总表族（`stat_summary_meta`、`stat_yearly_totals`、`stat_org_yearly`、`stat_topic_yearly`、`stat_keyword_yearly`，并在迁移 `0020` 扩展 `stat_keyword_org_yearly`、`stat_keyword_topic_yearly`、`stat_keyword_dimension_totals`），严格执行按成果 ID 去重与包含无关键词成果的覆盖率分母规则。硬下架发生时仅将受影响范围标记为重建中（刷新完成前请求该受影响视图返回 `503 VIEW_REBUILDING`，未受影响范围正常返回）。合作网络仅基于已发布论文与已确认学者署名构建无向合作关系，最短路径在 Rust 内存中采用无权 BFS 搜索，并在读取边证据时逐篇复核发布状态。

后果：首版快速打通完整统计与最短路径闭环，并在 Architecture 2.0 中顺利演进出分区增量重建（ADR11）、多尺度团队超图（ADR10）与多维热词洞察（ADR13）。

---

## ADR06 按工作负载选择部署方式与出网安全边界

状态：已接受（生产计算与容器分层形态由 ADR12 细化为宿主机 Nginx + `systemd` 原生二进制 + Docker 持久化中间件）

背景：在线 API 要求低延迟与高可用，采集 ETL 与 AI 消歧包含大量长耗时外部 I/O，投影进程持续执行批量索引与重算，权威数据须具备清晰的内网隔离与备份恢复边界；且课程已同意部署不绑定特定云厂商。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 单机按工作负载隔离进程 + 持久化数据容器（选中） | 运维简单、资源利用率高、主机内回环通信零跨网开销 | 存在单台宿主机硬件单点风险（RK01），需靠每日备份兜底 |
| 多台云主机分布式部署 | 后台重任务与在线 API 物理隔离更彻底 | 多机私网组网、跨机传输与云服务器成本成倍增加 |
| Kubernetes 容器编排集群 | 具备自动扩缩容与编排自愈能力 | 控制面内存开销大，学习与排障复杂度超出 10 人课程团队需求 |

决策：将系统划分为 `share-api`、`share-collector`、`share-projector` 三个独立操作系统进程入口，同机隔离运行；PostgreSQL、OpenSearch、RustFS 与 Mailpit 仅绑定本机回环或私网端口，公网仅暴露 Nginx `443`（HTTPS）。外部数据源、LLM/Embedding 网关、SMTP 与 ORCID 访问由配置白名单及采集器逐跳 DNS/IP 校验（拒绝回环、私网、链路本地与云元数据地址，重定向上限 3 次）严格约束；所有密钥仅通过宿主机环境变量注入，数据库只存引用标识，缺省时按 DI24 返回 `503 CHANNEL_UNAVAILABLE` 或隐藏对应渠道。

后果：在单机资源约束下实现了清晰的进程级故障隔离与严密的 SSRF / 凭据安全边界；具体生产进程托管与自动化发布机制在 ADR12 中定型。

---

## ADR07 检索引擎选用 OpenSearch，精确置顶结合字段加权 BM25 排序

状态：已接受（已实现验证；生产运行 OpenSearch 2.18 双分片 v2 瘦身索引）

背景：系统需同时支撑中英文学术题名/关键词分词、多维布尔过滤、学者同名分行检索、10 分钟稳定快照分页以及高区分度的相关性排序。早期 1.3 版曾拟用 `script_score` 复现无 IDF 的词项占比公式 $R$，存在百万级 CPU 瓶颈（RK02）且无法区分专业术语与高频泛词。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| PostgreSQL 全文检索（`pg_trgm` / `tsvector`） | 少维护一套搜索引擎组件 | 缺乏原生 PIT 快照游标；百万级多字段布尔聚合与中文相关性排序调优困难 |
| OpenSearch + 定制 Painless `script_score`（1.3 版弃用） | 机械还原旧词项占比公式 | 无逆文档频率（IDF）区分力；逐文档执行脚本在高并发下 CPU 开销高 |
| OpenSearch 2.18 + 精确 DOI/题名置顶 + 原生字段加权 BM25（选中） | Apache 2.0 开源许可；倒排索引原生 BM25 兼具 IDF 区分力与毫秒级吞吐；原生支持 PIT + `search_after` | 需独立维护双索引映射与投影同步协程 |
| Meilisearch | 开箱即用、资源占用较轻 | 不具备 PIT 时间点快照原语与灵活的三层学术置顶控制 |

决策：选用 **OpenSearch 2.18.0**，维护 `share_works` 与 `share_scholars` 双索引（配置中文/CJK 二元分词与规范化 keyword 子字段，生产升级为双分片 `*_v2` 瘦身索引）。成果检索采用三层确定性排序：精确规范 DOI（等级 3）与完整规范题名（等级 2）通过 `keyword` 精确匹配置顶；常规关键词检索（等级 1）采用跨字段召回加原生字段加权 BM25（`title^5`、`keywords^3`、`author_names^2`、`venue^1`）；同分依次按统计年降序（空值排末）、规范小写 `public_id`（UUID）升序确定性决胜。

后果：彻底化解了早期 RK02 脚本评分性能风险，显著改善专业术语检索质量；线上 9.3 万真实数据实测检索响应处于数十毫秒级。

---

## ADR08 技术栈锁定 Rust + Vue 3，采用双键、服务端会话与 OpenSpec 模块隔离

状态：已接受（已实现验证；Schema v2.20 演进至 69 表，OpenAPI 3.0.0 演进至 138 操作，11 个 OpenSpec 模块包全部合入归档）

背景：SHARE 拥有复杂的治理状态机、严格拒收未知字段的契约载荷、高并发图与统计计算需求，且必须保障 10 名成员与多 AI 智能体并行编码时的类型安全、低内存占用与零合并冲突。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| Python（FastAPI）+ Vue 3 | 语法上手快，脚本生态丰富 | 缺乏编译期穷尽类型约束；GIL 与解释器内存开销在多工作进程高并发图计算下劣势明显 |
| Java / Spring Boot + Vue 3 | 企业级生态成熟 | 3 个常驻 JVM 进程在单机环境下与 PostgreSQL、OpenSearch 剧烈争抢物理内存，且存在 GC 停顿 |
| Rust Cargo Workspace（`Axum` + `SQLx` + `Serde`）+ Vue 3.5 + TypeScript + OpenSpec（选中） | 编译期强类型与代数枚举严控状态机；原生二进制常驻内存极低、无 GC 毛刺；Rust 内存图聚类与 BFS 达亚毫秒至毫秒级；Workspace 物理隔离模块写边界 | 编译时间略长，团队需统一配置 Rust 工具链 |

决策：
1. **后端技术栈**：Rust Cargo Workspace（`Axum 0.8` + `Tokio` + `SQLx` 显式事务 + `Serde` `#[serde(deny_unknown_fields)]`），划分为 3 个底座 crate、8 个业务 `share-mod-*` crate、3 个守护进程二进制与 8 个模块 `[[bin]]` CLI。
2. **前端技术栈**：Vue 3.5 + TypeScript + Vite 6 + Tailwind CSS v4 + Pinia + Reka UI + `openapi-typescript`/`openapi-fetch`（由统一 OpenAPI 3.1 自动派生 `schema.d.ts` 强类型契约）+ ECharts 5.6 + Sigma.js v3。
3. **双键与会话安全规范**：PostgreSQL 内部主外键统一采用高效 `bigint`，所有对外业务实体配备不可复用小写 `public_id uuid NOT NULL UNIQUE`；认证弃用无状态 JWT，采用 PostgreSQL `sessions` 服务端会话表 + `HttpOnly`/`SameSite=Lax`/`Secure` Cookie + 内存态 `X-CSRF-Token` 请求头校验（单账号最多保留 5 个有效会话，第 6 次登录自动淘汰最早会话）。
4. **OpenSpec 并行治理与演进**：前期以 `openspec/changes/00..10` 实施文件与表写入白名单隔离；全量合入后归档至 `openspec/changes/archive/00..10` 并沉淀 `openspec/specs/00..10.md` As-Built 权威规范，数据库增量演进严格通过 `0002`—`0020` 幂等 SQL 迁移推进（共 69 张基表）。

后果：全栈编译期类型护栏拦截了绝大多数契约失配与越界写表缺陷，3 个原生 Rust 守护进程常驻内存仅数十至百余 MB，为单机承载完整搜索引擎与近十万真实数据留出充裕内存预算。

---

## ADR09 AI 自主可逆消歧治理架构（v4/v5：分层规则 + 向量/LLM + 90s 脏桶租约 + 亚分日预算 + 事务级 undo）

状态：已接受（2026-12-24 至 2026-12-26 新增并上线验证，对应 `DI33`、迁移 `0006`—`0009`）

背景：在接入约 9.3 万多源真实成果后，大量专利、科研项目、获奖公报与中文论文缺乏 ORCID，拉丁拼音缩写同名学者在重点高校内高度聚集，且外部开放数据源偶发“单篇论文挂错他人 ORCID”或“同一学者持有多个 ORCID”。若仅靠确定性硬键规则，跨源成果归属覆盖率严重不足；若采用早期 v1—v3 离线批跑写接口直接调用大模型不可逆改库，不仅可能阻塞采集连接池、导致模型费用失控，一旦发生误并更会污染学者已认领门户且无法无损回退。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 仅依赖硬键规则 + 全量人工审核单 | 零自动误并风险、零模型调用成本 | 无 ORCID 成果长期悬空，人工审核队列积压数万单无法闭环 |
| 触发式离线黑盒 AI 批跑写任务（早期 `POST /admin/ai/runs*`） | 一次性批处理逻辑直观 | 批跑与 ETL 争抢数据库连接；缺乏细粒度增量唤醒；误并后缺乏原始署名快照，无法安全撤销 |
| 事件驱动脏桶租约 + 分层规则/向量/LLM + 亚分预算护栏 + 事务级可逆账本（v4/v5，选中） | 增量低成本自治；连接池物理隔离；每次归并 100% 留存前后快照并支持一键无损 `undo` 与学者门户协同确认 | 需维护脏桶调度、决策效果快照账本与撤销冲突检测逻辑 |

决策：
1. **双连接池物理隔离与 90s 脏桶租约**：在 `share-collector` 内建立独立的 `etl_pool(8)` 与 `ai_pool(32)`；ETL 入库或治理变更按 `(COALESCE(organization_id, 0), name_key)` 标记 `governance_dirty_buckets`（含 `priority_tier`、`evidence_version` 与指数退避 `next_retry_at`）。AI 治理协程通过 `FOR UPDATE SKIP LOCKED` 领取 **90 秒租约**（`lease_until`）并后台心跳续约；进程收到 `SIGTERM`/`SIGINT` 时立即停止领桶，等待最多 3 秒在途落库后主动调用 `release_owned_ai_governance_leases` 归还全部租约，实现秒级无缝重启。清退早期批跑写路由（`create/cancel/retry_ai_governance_run`），仅保留 `GET /admin/ai/runs*` 供历史与系统每日汇总（`policy_version='v5'`）只读查询。
2. **分层消歧引擎（Layer 0 规则 + 语义向量 + `N-choose-1` LLM）**：
   - **Layer 0 零 Token 快路径**：优先执行同源作者键精确延续、同 `data_scope` 唯一干净 ORCID 归并（自动识别并剥离同篇多人共用或跨名污染 ORCID）、中英双语确认署名汉字主名优先提升，以及强合作者重叠 + 同机构唯一候选确定性关联。
   - **向量召回与 LLM 精判**：对存在歧义的署名微簇（`contribution_micro_cluster`）与疑似同名学者对（`scholar_pair`）建立 `governance_cases`，懒加载学者最近 80 篇代表作语义向量（`semantic_embeddings`）计算余弦相似度筛选候选，构造前缀缓存友好的 `N-choose-1` 结构化 Prompt 调用 LLM（兼容 `AI_THINKING_MODE` 多网关并在遭遇 HTTP 429 时触发冷却且不扣减脏桶有效尝试次数）。
3. **亚分精度日预算与并发硬护栏**：由单行配置表 `ai_governance_policy` 动态控制总开关、关联/合并置信度阈值（默认 `0.82` / `0.90`）、并发上限（`1..48`）及每日 Token / 费用上限；`ai_usage_daily` 采用预扣 `reserved_tokens` 与 **`cost_nano_cny`（$10^{-8}$ 元亚分精度）** 累计当日消耗，消除逐次向上取整导致的预算虚高偏差，触线自动挂起待次日东八区零点恢复。
4. **事务级可逆决策账本与门户协同**：每项自动规则、AI、管理员（`/admin/ai/governance/cases/{case_id}/decide`）或已认领学者本人（`/portal/suggested-contributions/{case_id}/respond`）作出的裁决，均在同一事务内写入 `governance_decisions`、归档被合并署名的 `contribution_history` 以及逐对象记录前后状态与版本号的 `governance_decision_effects`。管理员对任意未撤销决策调用 `POST /admin/ai/governance/decisions/{decision_id}/undo` 时，系统在单事务内校验后续版本演进（若目标已被后续无关变更覆盖则返回结构化 `409 UNDO_CONFLICT`），无冲突时精确还原被吸收学者档案、来源作者映射与成果署名，并可原子写入 `disambiguation_exclusions` 永久阻断同一对实体再次自动误并，同时发出 Outbox 事件刷新检索与统计投影。

后果：在单机低成本约束下打通了“自动快路径归并 → 疑难案件人工/学者协同 → 误判一键无损回滚 + 负向排除记忆”的完整可信治理闭环，并通过 `governance-eval` CLI 在 40-block 标注集上建立了可重复的精度与成本回归基线；代价是新增 `0006`—`0009` 治理账本表族与历史快照存储。

---

## ADR10 大规模合作网络多尺度架构（Team Atlas 离线星图 + 实时聚类 + Sigma.js v3 WebGL + Graphology WebWorker）

状态：已接受（2026-12-25 至 2026-12-26 新增并上线验证，对应 `DI23`、`DI34`、迁移 `0007`、`0011`、`0012`、`0015`、`0018`）

背景：随着平台汇聚数万名已确认学者与十余万条合著关系，若仅提供单层学者节点图，前端不仅因节点与连边密集重叠沦为不可读“毛球”，力导向布局与鼠标悬停重绘还会严重阻塞浏览器主线程；同时，全站合作概览若在每次 HTTP 请求时现算社区聚类，高并发下数据库与 CPU 开销过高。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 仅提供单学者一跳列表与固定小图（Canvas 2D / SVG） | 前后端实现最轻 | 无法洞察高校/学科宏观研究团队版图与跨团队合作桥梁；超千节点即明显卡顿 |
| 每次请求在线全量运行图社区发现并下发全量学者节点 | 无需离线物化表 | 高并发下后端 CPU 飙升、JSON 载荷达数 MB，前端布局耗时长达数秒 |
| Team Atlas 离线超图星图 + 实时过滤聚类 + Sigma.js v3 WebGL + WebWorker 离线程布局（选中） | 宏观团队星图毫秒级首屏；多尺度下钻语义清晰；WebGL + Worker 保障数千节点/万级边 60fps 零闪烁交互 | 需维护后端星图刷新协程与前端 Worker/WebGL 坐标归一化管线 |

决策：
1. **后端“离线星图 + 实时局部聚类”双引擎**：
   - `share-projector` 内置 `team_atlas_worker`（默认每 900s，`TEAM_ATLAS_INTERVAL_SECS`），对全站真实公开论文合作图执行确定性社区聚类，生成离线星图存入 `coauthor_team_atlas`（分离完整 `payload`、Top 3,500 核心 `core_payload` 与首屏推荐种子 `overview_seeds`）、关系化团队检索表 `coauthor_teams`（配 `pg_trgm` GIN 索引使关键词搜团队从 4s 降至 `<30ms`）及成员表 `coauthor_team_members`。
   - 当用户附加年份、机构、学科或三档团队粒度筛选时，`share-mod-stats` 基于 `contributions` 自连接与大论文作者隔离表（`coauthor_large_paper_authors`，隔离超多作者巨型合著论文防团簇失真）在 Rust 内存中实时完成毫秒级确定性团队聚类（核心边上限 `CORE_EDGE_CAP = 5,600`）。
2. **三级渐进下钻与双路径搜索接口**：构建“① 全站/筛选范围团队超级图（`GET /collaboration/teams`）→ ② 团队内部学者诱导子图（`GET /collaboration/teams/{team_id}`）与跨团队合作论文证据（`GET /collaboration/team-edges/{source_team_id}/{target_team_id}/evidence`）→ ③ 学者个人 1.5 跳 Ego 合作网（`GET /collaboration/scholars/{scholar_id}`）与学者间边证据（`GET /collaboration/edges/{source}/{target}/evidence`）”三级探索闭环；最短路径同时支持轻量直连 BFS（`POST /collaboration/path-direct`，`max_hops` `1..6`）与带展示图快照复用的最短路径（`POST /collaboration/shortest-path` 及兼容别名 `/collaboration/path`）。
3. **前端 Graphology WebWorker 离线程布局与 Sigma.js v3 WebGL 渲染**：
   - `graph-pipeline.ts` 封装纯函数构图管线，集成 `graphology`、Louvain 社区发现、Kruskal 最大生成森林（MSF）骨干边提取以及 ForceAtlas2 + Noverlap 2D 大陆防重叠布局。
   - `graph-worker-client.ts` 剥离 Vue 响应式 Proxy 后将高开销 Ego / 团队详情布局投递至 `graph-layout.worker.ts` 离线程执行（若运行环境不支持 Worker 则自动降级主线程同步计算）。
   - `SigmaGraphCanvas.vue` 采用 **Sigma.js v3 + `@sigma/node-border`** WebGL 渲染引擎，通过非响应式坐标缓存、屏幕网格零碰撞标签筛选及 `O(deg)` 邻域局部重绘，支持骨干网/弦图切换、社区/机构着色、桥梁高亮与实时参数调优。

后果：实现了从宏观百级研究团队星图到微观单篇合著论文证据的无缝多尺度交互，首屏与悬停交互流畅度质的飞跃；代价是前端图管线代码量较大，且需保证每次硬下架通过 `takedown_ver` 即时击穿星图缓存。

---

## ADR11 Wave 0–3 全栈高并发读性能架构（`takedown_ver` 分离、无锁 `Bytes`/统计缓存、滚动 PIT 池、分区增量统计与下架抢占合并、PG JIT 关闭与 456MB 死索引清理）

状态：已接受（2026-12-25 至 2026-12-26 经 Wave 0—Wave 3 R3 压测实证落地，对应 `DI21`—`DI25`、迁移 `0013`—`0019`）

背景：在约 9.3 万真实数据线上摸底及 200 VU / 500 VU 压力测试中，定位到六类真实系统级瓶颈：① AI 治理高频产生的 `SCHOLAR_MERGED` 事件与硬下架共用同一可见性查询，导致可见性探针耗时 `182ms` 并频繁清空图谱缓存；② 热门星图与统计 JSON 反复序列化消耗大量 CPU；③ 每轮检索单独创建 OpenSearch PIT 造成高并发延迟毛刺；④ 连续采集批次触发密集全量统计重算；⑤ 慢速 SMTP 投递若在请求线程执行会拖垮 API 连接池；⑥ PostgreSQL 默认开启的 LLVM JIT 对数十毫秒短查询产生反优化开销，高频更新表死元组膨胀且存在 ~456MB 零扫描冗余二级索引。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 引入外部 Redis 集群 + PostgreSQL 读写分离从库 | 传统互联网通用缓存扩容套路 | 增加单机内存负担与缓存双写失效复杂度；从库复制延迟会破坏认领审批与下架核对的一致性 |
| 单纯升级多倍 CPU / 内存硬件规格 | 不改应用代码 | 无法根治锁竞争、冗余全表扫、JIT 负优化与慢 SMTP 连接池饥饿等结构性退化 |
| 内核级版本分离 + 进程内无锁 `Bytes` 缓存 + 滚动 PIT 池 + 分区抢占合并 + PG 17 深度调优（Wave 0–3，选中） | 零新增外部组件；缓存严格锚定权威数据版本与硬下架版本；单机吞吐与尾延迟数量级提升 | 需精细设计版本键、索引谓词与后台合并抢占状态机 |

决策：
1. **硬下架版本分离（`takedown_ver`）与进程内预序列化 `Bytes` 快路径**：建立部分索引 `ix_outbox_events_hard_takedown`（仅匹配 `priority = 1` 且排除 `SCHOLAR_MERGED` 的真实成果/学者硬下架），使可见性版本探针从 `182ms` 降至 `<2ms`，且常规学者消歧合并期间不再误失效合作图谱缓存。`share-api` 对默认团队星图维护预序列化 `Bytes` 内存响应并在启动后 200ms 自动预热（压测命中达 **~3.5k RPS**）；对统计与热词洞察维护 600 秒 TTL、以 `(请求参数, data_version, takedown_ver)` 为键的就绪 `Bytes` 快路径与在途互斥合并（防缓存击穿）。
2. **OpenSearch 128 连接复用与滚动 PIT 缓存池**：`share-mod-search` 使用高复用 HTTP 连接池，并在 `SHARE_SEARCH_PIT_CACHE_SECS`（默认 10 秒）窗口内按索引共享滚动 PIT 读视图，大幅削减高并发首页检索的 PIT 创建开销；同时通过 `reindex_opensearch_v2.sh` 将双索引迁移为双分片瘦身结构（剥离 `share_scholars` 中体积庞大的 `confirmed_works[].organization_ids`）。
3. **分区增量统计重建与下架抢占感知合并**：`stats_projector` 仅对事件波及的 `(data_scope, achievement_type, stat_year)` 分区执行增量重算；正常连续入库时按 `STATS_COALESCE_MS`（默认 30,000ms）窗口合并重算请求以削减写放大，但在等待窗口内每秒调用 `has_urgent_takedown_pending` 探针——一旦检测到待处理硬下架事件立即中断休眠抢占重算，确保硬下架 60 秒内完成统计收敛。
4. **查询路径重构、慢 I/O 异步隔离与 PG 17 存储自洁**：
   - 合著边计算切换为基于 `contributions` 覆盖索引的流式自连接（经 `verify_p04_ab.py` A/B 校验结果 100% 一致），配合非公开实体微索引（~1.6MB）将大机构发现与冷启种子扫描压缩至 `<150ms`；补齐审批收件箱 5 张待办部分索引、`audit_logs (created_at DESC, id DESC)` 时间前导索引与治理决策部分索引。
   - 匿名隐私异议撤回码等在线触发邮件一律交由 `tokio::spawn` 后台异步发送，配合全局 `API_REQUEST_TIMEOUT_SECS`（60s）与 `DB_STATEMENT_TIMEOUT_MS`（30,000ms）防止慢下游拖垮连接池。
   - PostgreSQL 显式设置 `jit = off`；迁移 `0014` 为 12 张高周转表配置激进表级 `autovacuum`（`vacuum_scale_factor = 0.01~0.05`、`cost_limit = 2000`），并由 `share-projector` 的 `housekeeping_worker` 每 900 秒小批清理过期幂等记录、过期会话与已投递历史 Outbox 行；迁移 `0016` 删除 5 个经生产 `pg_stat_user_indexes` 证实 `idx_scan = 0` 的纯二级冗余索引，直接释放约 **456 MB** 存储空间并显著降低入库写放大。
   - 前端配套实施 ECharts 按需引入 Tree-shaking、客户端 LRU 短缓存与在途 Promise 合并（`public-api.ts`）以及全链路 `AbortController` 过期请求取消。

后果：在不增加任何外部缓存中间件的前提下，全面消除了线上长尾慢查询与高并发连接饥饿风险，形成由 `scripts/bench/`（`bench_read_mix.py`、`wave3_full_suite.py`、`wave3_isolated_stress.py`、`chrome_perf_trace.mjs`）持续守护的性能回归体系。

---

## ADR12 生产混合部署与 GitHub Actions 增量原子发布架构（`share.ubaa.top` 宿主机 Nginx + `systemd` 原生 Rust Release 二进制 + Docker 持久化中间件 + `.rollback` 原子切换）

状态：已接受（已在线上生产环境 `https://share.ubaa.top` 稳定运行，对应 `DI36`）

背景：在单台生产云主机资源约束下，若将 Rust 后端与前端静态站点也打包为多层 Docker 容器镜像，不仅每次微调代码都需要漫长的整镜像构建与跨网传输，更严重的是：生产环境存在持续高频读写的 `share-collector`（含 32 连接 AI 池）与 `share-projector`（6 协程），若在守护进程不停机的情况下直接在线重放 `ALTER TABLE` / `CREATE INDEX` 增量迁移，极易触发锁队列堆积与 DDL 死锁。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 全栈容器化（应用 + 数据全部跑在 Docker Compose） | 本地与生产编排文件形式统一 | Rust 整镜像打包上传慢；应用容器网络转发与内存开销冗余；缺少迁移前停后台 Worker 的精细编排易引发 DDL 锁冲突 |
| 宿主机手工编译拉码重启 | 无需 CI 构建产物 | 宿主机编译 Rust Release 瞬间占满全部 CPU 与内存，直接导致线上服务卡死 |
| GitHub Actions 变更感知构建 + 宿主机 Nginx/`systemd` 原生二进制 + Docker 持久化数据层 + `.rollback` 原子切换（选中） | 生产机零编译负载；原生二进制零容器开销；停 Worker 幂等迁移彻底杜绝 DDL 死锁；支持秒级备份回滚与公网自动冒烟 | 需统一维护 `systemd` 单元、`server_apply.sh` 发布脚本及迁移幂等性规范 |

决策：
1. **宿主机原生计算层 + Docker 持久化数据层混合拓扑**：
   - **入口与静态层**：宿主机原生 Nginx 监听 `443` 终止 HTTPS（`share.ubaa.top`），直接托管 `frontend/dist` 静态产物并将 `/api/v1/*` 反向代理至 `http://127.0.0.1:8000`。
   - **应用守护层**：`share-api`、`share-collector`、`share-projector` 编译为 `x86_64-unknown-linux-gnu` 原生 Release 二进制（连同 `set-admin-role`、`batch-disambiguate`、`backfill-keywords` 共 6 个核心二进制），由宿主机 `systemd` 独立监管、自动拉起并采集 `journald` 结构化日志。
   - **持久化中间件层**：PostgreSQL 17、OpenSearch 2.18.0、RustFS 与 Mailpit 通过 Docker Compose 运行于同一主机的受限资源容器中，仅暴露本机端口并挂载独立持久化数据卷。
2. **GitHub Actions CI/CD 与 `server_apply.sh` 四步原子发布协议**：
   - `ci.yml` 在每次提交/PR 时校验契约与文档完整性、在全新 PG17 容器按序执行全部 `0001`—`0020` 迁移与 `verify_schema_v2.sql`、运行 Clippy `-D warnings`、Workspace 全量测试、`--once` 冒烟及前端 `gen:api` 零漂移类型构建。
   - `deploy.yml` 按路径变更增量编译前端包或后端二进制包并上传至生产机临时目录，调用 `scripts/deploy/server_apply.sh` 执行：① **停 Worker 重放幂等迁移**（先 `systemctl stop share-collector share-projector`，按序重放 `0002`—`0020` 幂等 SQL）；② **备份与原子替换**（将旧版 `frontend/dist` 与二进制移入 `.rollback/`，原子切换新版本）；③ **拉起与本机探针核验**（重启三大 `systemd` 服务，30 秒内轮询 `127.0.0.1:8000/api/v1/capabilities` 并确认 `nginx` 与三大服务均为 `active`，写入 `.current_release`）；④ **公网端到端冒烟**（运行 `smoke_check.sh` 校验核心 API 与 `/`、`/stats`、`/coauthor`、`/console/login` 四大前端入口）；配合 `backup_db.sh` 每日 `pg_dump` 压缩校验与留存策略保障数据可恢复。

后果：实现了零生产编译抖动、零 DDL 锁死、分钟级增量交付与 `.rollback` 快速回退；本地开发 `docker-compose.yml` 及 `bootstrap_*.sh` 已同步改为整目录/全量循环加载 `0001`—`0020` 全部迁移，现存待演进项为生产迁移依赖 SQL 严格幂等（`IF NOT EXISTS`）尚未引入独立版本账本表，已如实纳入架构风险与运维规范。

---

## ADR13 双模式发现首页、多维关键词预聚合洞察与缺词标题术语受控补提架构（`kw-v2`）

状态：已接受（2026-12-26 新增并上线验证，对应 `DI08`、`DI22`、`DI35`、迁移 `0020`）

背景：在多源真实学术数据上线后暴露两项产品与数据架构短板：① 传统单一搜索框首页在访客未输入查询词时信息密度低，缺乏对平台真实成果家底、学科版图与前沿趋势的直观导览；② 真实采集的专利（The Lens）、科研项目（OpenAlex Awards / NSF）、官方获奖记录及部分中文论文在原始元数据中天然没有 `keywords` 字段，若维持早期“严禁从题名提取关键词”的一刀切禁令，非论文成果的热词统计覆盖率将长期接近于零；但若放任大模型自由生成关键词，又会引入不可复现的幻觉词汇污染统计口径。

| 备选 | 优点 | 缺点 |
| --- | --- | --- |
| 维持禁止题名提取 + 首页仅展示静态占位或默认空检索列表 | 规则最保守，开发改动为零 | 专利/项目/获奖热词趋势大面积空白；访客首屏缺乏全局学术发现导览 |
| 入库时全量调用 LLM 为缺词成果自由生成关键词 + 在线实时聚合词频 | 几乎每条成果都能凑出关键词 | LLM 造词不可复现、Token 成本高且违背原始事实边界；在线按机构/学科交叉扫表延迟过高 |
| 双模式公开发现首页 + 确定性标题术语词典受控补提（`kw-v2`）+ 多维交叉预聚合与词形归并洞察（选中） | 零幻觉、100% 确定性可重放；首屏导览与分面检索无缝切换；机构/学科交叉热词毫秒级响应且严格保持真实总分母口径 | 需维护领域术语词典、`backfill-keywords` 回填 CLI 以及 `0020` 三张多维热词统计表 |

决策：
1. **双模式公开发现首页（`GET /public/home-overview`）**：前端 `PublicHomeView.vue` 根据查询态动态切换视图——无检索词与过滤条件时渲染“学术发现导览模式”（`HomePortalSection.vue`），由后端 `home_overview.rs` 基于真实公开数据（`data_scope = 'real'`）聚合返回四类成果总量、热门一级学科分布、前沿研究风向标（内嵌轻量 `SparklineSvg` 年度趋势线）、重点机构及近期活跃确认学者；用户输入任意查询或点击学科/热词卡片后，立即平滑切换至 OpenSearch 分面检索列表模式。
2. **来源优先、缺词受控补提规则（`kw-v2`）**：修订早期过度禁令——凡原始来源已提供关键词的成果一律原样清洗采用；仅针对原始关键词为空的专利、科研项目、获奖及空词中文论文，由 `share-mod-etl` 的 `keyword_extract.rs`（及存量回填工具 `backfill-keywords` CLI）按最长匹配专业术语表与确定性技术短语规则从标题中受控补提；若标题仅包含资助类别或奖励等级等泛化行政词，则保持空集，绝不拼凑噪声词或调用生成式模型造词。
3. **多维关键词交叉预聚合与词形归并洞察（`POST /statistics/keyword-insights`）**：迁移 `0020` 建立 `stat_keyword_org_yearly`（机构维度年度词频）、`stat_keyword_topic_yearly`（学科维度年度词频）与 `stat_keyword_dimension_totals`（独立记录各维度含无关键词成果的 `year_total` 与 `covered_count`，严防将各词频次之和误作分母）。读侧 `keyword_insights.rs` 在排序前自动执行大小写、单复数与标点词形归并（保留最高频原始词形供点击跳转检索），对跨年候选回查完整统计区间、按年补零并计算同比变化，前端通过 `KeywordInsightsPanel.vue` 实现跨类型、跨机构、跨学科的交互式热词洞察与下钻。

后果：在严守确定性事实边界与 DI22 统计分母口径的前提下，补齐了四类学术成果统一的热点演化分析能力与门户首屏探索体验。
