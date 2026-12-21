# Agentic Coding 模块证据记录：`03-etl-pipeline`

- **对应任务包**：[`openspec/changes/03-etl-pipeline/`](../../../../openspec/changes/03-etl-pipeline/proposal.md)
- **负责人**：模块负责人尚未署名
- **PR / Commit 链接**：H1–H6 见 `534aa60`。H7、H8 见 `0c0a682`。B1、B2 见 `bc89ec0`。B3、B4 见 `feat(etl): normalize project funding and patent publication evidence (B3-B4)`。

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

| Operation / AC 编号 | 实现文件与函数 | 自动化测试文件 | 行覆盖率（`cargo llvm-cov` / 前端构建） | 状态 |
| --- | --- | --- | --- | --- |
| DI17 / `create_scholar` 幂等 | `scholar_http.rs::create_idempotently` | `scholar_tests.rs` 重放、冲突、回滚释放 | 未测 | 事务及路由重放测试通过 |
| DI10、DI30 / AC09 建人 | `scholar_store.rs::insert_scholar`、`current_source`、`display_topics` | `scholar_tests.rs` 版本、映射、发布、隔离 | 未测 | 模块测试通过，AC09 未执行 |
| DI07–DI09 / `process_batch` 输入 | `envelope.rs` 中的 `archive`、`generated`、`upload` | `envelope_tests.rs` 全量归档、字段与坏行、混合数据集、上传边界 | 未测 | 读取测试通过 |
| SP01、DI07–DI09 / AC08 论文 | `openalex.rs::OpenAlex`、`parse_page`、`paper.rs::clean_paper` | `openalex_tests.rs`、`paper_tests.rs`、`envelope_tests.rs` | 未测 | 离线清洗与模拟分页通过，未执行真实分页和入库 |
| DI05–DI09、DI30、SP01/02 / 项目 | `nsf.rs::Nsf`、`project.rs::clean_project`、`evidence.rs::save_fundings` | `nsf_tests.rs`、`project_tests.rs`、`evidence_tests.rs` | 未测 | 归档分页、身份、年度事件与临时表重放通过 |
| DI07、DI08、DI30 / AC08 专利 | `patent.rs::clean_patent`、`evidence.rs` 中的 `save_publication`、`mark_pending_patent` | `patent_tests.rs`、`evidence_tests.rs` | 未测 | 125 条归档清洗和临时表验证通过，AC08 未执行 |
| DI08、DI09、DI13 / AC06、AC08 | `lib.rs::run_batch_worker_tick` 仍为占位实现 | 尚无批处理验收测试 | 未测 | `not_executed` |
| DI10 / `create_scholar` 输入 | `share-mod-etl/src/scholar_input.rs` 的请求、规格和证据类型 | 同文件 `tests` | 未实测行覆盖率 | 字段与路由输入测试通过 |
| DI10 / `create_scholar` 校验与路由 | `scholar_input.rs::CreateScholarInput::validate`、`scholar_http.rs::create_scholar` | `scholar_input.rs` 字段及证据边界单元测试 | 未实测行覆盖率 | 鉴权、CSRF 和请求错误测试通过 |
| DI10、DI17、DI19、DI30 / `create_scholar` 提交 | `scholar_http.rs::create_in_tx`、`audit`，`scholar_store.rs::CreatedScholar::response` | `scholar_tests.rs` 的 `http_*` 路由测试 | 未测 | 创建、冲突、脱敏审计及双路投递写入测试通过 |

2026-12-02，基线 `0e27003`。为适配请求上限 300 字符与 Schema v2 存储上限 240 字符，人工决定存储值取前 240 个字符。输入保留原值，供后续计算请求幂等摘要。执行 `cargo test -p share-mod-etl`，共 5 项通过。AC06、AC08、AC09 保持 `not_executed`。

2026-12-02，DI10 学者创建入口新增公共 UUID、HTTPS 证据及字符数量校验。ORCID 按 Schema v2 仅允许末位为 `X`。请求通过鉴权和校验后暂时返回 503，幂等事务、持久化与审计待接入。模块测试 7 项通过，workspace Clippy 通过。`make check-all` 通过文档、契约与 workspace 测试检查，契约检查覆盖 97 项操作、40 个 Schema 和 31 个示例。

### 2026-12-21　H5、H6 阶段记录

以 `0e27003` 及接手时未提交的 H1–H4 为输入，核对 Baseline 2.2、Architecture 1.4、OpenAPI 2.2.0 和 Schema v2。现有路由仅校验请求，可能把同键异载荷误当重试，也没有判断来源是否已过期。本次变更涉及 DI05、DI10、DI17、DI30、`create_scholar` 和 AC09 的创建前置条件。

- **幂等。** 管理员公开 ID、操作、空目标和幂等键共同确定作用域。摘要包含截断前的作者键和两层证据。成功时在同一事务保存结果，失败回滚并释放占位。幂等成功和重放使用测试事务返回值验证。
- **建人与发布。** 只按姓名或手填 ORCID 不会创建学者。管理员在任一层提交公开机构页面及有效说明，即可确认身份。页面归属由管理员核实，服务端检查 HTTPS 和主机形式，不抓取页面。仅有来源作者键及其有效来源时建立候选，不自动确认贡献关系。
- **实现取舍。** 有来源作者键时要求来源唯一且可定位。无来源或多来源无法确定归属时返回 422。引用的来源须为当前规范化记录，两层均核验，版本过期返回 409。真实与模拟来源不得混用，映射冲突不得覆盖旧决定。展示主题须为启用的平台主题。
- **验证范围。** 在 PostgreSQL 17 用连接级临时表复制 Schema v2 的列、检查约束和索引。未复制外键，未验证跨连接并发。运行 `cargo test -p share-mod-etl -- --include-ignored`，15 项通过，其中 8 项是数据库测试。默认模块命令忽略这 8 项。环境缺少 `cargo-llvm-cov`，无行覆盖率结论。
- **未完成。** H7 接入脱敏审计、Outbox 和正式 201 响应前，新请求即使通过业务检查也回滚并返回 503。H8 的 HTTP 验证、批次处理和两个写入器未完成。AC06、AC08、AC09 仍为 `not_executed`。

### 2026-12-21　H7、H8 阶段记录

输入为 `534aa60`、Baseline 2.2、Architecture 1.4、OpenAPI 2.2.0 与 Schema v2。H6 的回滚保护使合法请求无法完成创建。H7、H8 打通 DI10、DI17、DI19、DI30 的创建、审计、投影通知和重放，涉及 `create_scholar` 及 AC09 建人环节。

- **写入与重放。** 成功时在同一事务提交学者、可选来源映射、脱敏审计和 201 结果。只有已发布学者产生 `SCHOLAR_UPSERTED`，由检索和统计各接收一条投递。映射或版本冲突时回滚保存点，再提交失败审计和 409 结果。重放沿用原业务结果，错误响应使用本次请求标识。审计或投递写入失败时整体回滚并释放幂等占位。
- **响应与审计。** 初始门户版本取学者版本，公开更新时间取数据库写入时间。公开来源按网址去重，网页使用域名及建人时间，来源记录使用来源名称及采集时间。缺失网址或未通过公开 HTTPS 校验的来源不列入引用。审计使用角色和预定义原因，不复制姓名、证明正文、网页地址或请求头。
- **测试与修正。** 合法创建、损坏 JSON 和注入写入失败最初分别得到 503、422、503。接入事务并按 DI17 区分 JSON 语法错误后，路由测试分别验证 201、400、500。另覆盖撤权后重放、同键异载荷、409 重放、同名学者隔离、公开来源过滤与故障后同键重试。`cargo test -p share-mod-etl -- --include-ignored` 实测 19 项通过，其中 12 项使用 PostgreSQL 17 临时表，包含 5 项路由测试。
- **验证边界。** 临时表测试不覆盖外键、跨连接并发、投影消费者处理或跨模块检索与人工关联。未安装 `cargo-llvm-cov`，行覆盖率未测。批处理、两个事务写入器及整体验收待完成。AC06、AC08、AC09 保持 `not_executed`。

### 2026-12-21　B1、B2 阶段记录

基线 `0c0a682`，输入为冻结底座 §3.2、DI05–DI09、SP01、Schema v2、2026-10-24 历史归档及 OpenAlex 首批响应。本次只处理 `process_batch` 的来源读取与论文清洗。存储、批次回执和游标提交留在 B6–B11。

- **归档差异及适用范围。** 指定归档前 65 行没有 `source_url`，后 422 行没有 `source_fields`。经人工确认，仅固定归档入口保留空网址及稳定来源键，或把其余原始属性保存在来源对象中。生成及上传入口仍按冻结契约校验六个必填字段。逐行限制 1 MiB，上传另限 20 MiB 和 10,000 行。生成集可以混合读取，单条记录只接受 `real` 或 `simulated`。
- **样本验证。** 487 条归档均能读取，来源与外部 ID 的组合不重复。论文 35、专利 125、项目 40、奖项 287，64 条专利申请号仍为空。35 篇论文可清洗，唯一无作者的 Crossref 论文保留 1967 年 1 月的精度，署名列表为空。论文清洗分开保存原始署名、逐人机构、来源主题与关键词。无效 DOI 不作为强标识，未来年份和冲突日期标记待复核。没有登记子类型的 arXiv 样本按预印本处理，Europe PMC 样本按文章处理。署名中的 ORCID 仅作来源证据。
- **采集边界。** 只接受已登记的 OpenAlex Works 固定 HTTPS 入口，校验并固定解析地址，禁用跳转和代理。每页 100 条，间隔至少一秒。支持更新时间和发表年两种窗口，由任务选择。临时错误最多重试三次，服从较长的来源等待要求，超过 15 分钟返回限流结果。出于内存控制，响应体上限取 32 MiB。归档首批 5 篇、8 人次及可控双页测试通过。未用真实凭据访问外部服务，未更改来源状态。
- **回归与范围。** 重复顶层字段、空文件或整份坏行、503 等待和混合数据集四项用例先失败后通过。`cargo test -p share-mod-etl -- --include-ignored` 实测 44 项通过。08 的生成器尚未提供，10,001 行合成样本只验证读取上限。当前环境缺少 `cargo-llvm-cov`，未测行覆盖率。未执行真实连续分页、批次入库或规模验收，AC06、AC08、AC09 仍为 `not_executed`。

### 2026-12-21　B3、B4 阶段记录

基线 `bc89ec0`，按 DI05–DI09、DI11、DI13、DI30、SP01/02、OpenAPI 2.2.0 与 Schema v2 检查历史归档、两页 NSF 响应和规范文件。年度申请和公布版本都可能使同一成果被多计，本阶段在清洗时区分身份，并为调用方提供同一事务内的附属记录写入函数。

- **项目。** 40 条来源对应 39 个资助机构与批准号组合。NSF 10 个项目仅有 7 个不同题名。10 条的立项年是 2027，按 2026 年基准均待复核。10 笔 2026 财年拨款合计 4,110,759.00 美元，未用项目总额倒推年度事件。NIH 的 10 个申请对应 9 个核心项目，同一项目的两笔 2025 财年申请分开保存，未知金额和币种同时留空。20 条高校项目按 NSFC 和批准号识别，其中 2 条仅保留立项年份。缺失状态为 `unknown`。
- **采集。** NSF 仅接受已登记的固定 HTTPS 入口，按关键词和从 1 起算的偏移读取，核对每页条数、偏移及总数。与 OpenAlex 共用请求间隔、重试、响应体上限和地址核验，NSF 不读取 OpenAlex 凭据。两页各 5 条的归档响应与 JSONL 清洗结果一致。没有启用外部来源，也未进行线上分页验证。
- **专利。** 59 条大连化物所记录包含 9 个 X 校验位和 210 人次。2 条缺种类代码、1 条申请年份夹空格，均保留原文待复核，另 56 条满足清洗层授权条件。只有该已登记名单可默认以名单网址作授权依据，普通文件需独立授权依据。2 条 Google 记录只供已知公告补充，不从公布日推定授权日或有效法律状态。每条输入按一个公告版本处理，多值公告数组交复核，避免挑选首项。南京水科院 64 条缺申请号线索有 62 个不同公告号，全部按来源行保留。
- **事务与测试。** PostgreSQL 临时表验证同年多笔资助、重放、缺值补充、冲突不部分写入、过期来源拒绝、隐藏状态保护及调用方回滚。同申请的 A、B 两个版本共用一项成果。64 条线索用测试夹具预置来源行后逐条执行待关联和重放，结果为 64 条 `pending_link`、0 个关联成果、0 个公布版本。年度资助表没有唯一约束，在事务内锁定父成果再核对财年和外部拨款号。冲突交调用方复核。
- **边界。** `cargo test -p share-mod-etl -- --include-ignored` 实测 78 项通过，含 18 项数据库测试。临时表未复制外键，未验证跨连接并发。未安装 `cargo-llvm-cov`，行覆盖率未测。来源内容版本、规范成果写入与治理保护、回执及调度仍待 B6–B11 接入。AC06、AC08、AC09 保持 `not_executed`。

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（贴出具体文件/提交） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 模块/代码生成 | `nsf.rs`、`project.rs`、`patent.rs` | 区分项目、年度拨款、申请与公告 | 争议金额、残缺授权证据仍需人工决定 |
| 代码续写与补全 | `transport.rs`、`normalize.rs` | 复用已验证的传输限制和日期精度，保留论文接口 | 外部来源启用和预算由调度方核验 |
| 代码解释与依赖梳理 | `evidence.rs` 与 Schema v2 | 识别年度拨款缺少唯一索引，按父成果加锁核对事件 | 未验证多连接竞争 |
| 单元测试与集成测试生成 | `evidence_tests.rs`、`patent_tests.rs` | 验证同年两笔申请、同号多版本和 64 条待关联线索 | 临时表预置了上游来源，不能代替批处理验收 |
| 调试与缺陷修复 | `project_tests.rs`、`project.rs` | 归档发现空计划名，补测两页响应、身份冲突和非法财年 | 线上字段变化仍需复核 |
| 模块/代码生成 | `envelope.rs`、`paper.rs`、`openalex.rs` | 实现严格读取、论文清洗及分页 | 归档例外由人工确认，实际连续分页待验证 |
| 模块/代码生成 | `scholar_input.rs` | 定义严格请求类型及来源作者键截断 | 人工决定按 240 个字符截断存储值 |
| 代码续写与补全 | `scholar_input.rs`、`scholar_http.rs` | 补齐字段边界并接入共享管理员会话、CSRF 和幂等键校验 | 门户初始版本与时间采用学者写入值，后续更新需与门户模块联调 |
| 代码解释与依赖梳理 | OpenAPI `ScholarSpec` 与 Schema v2 | 核对来源作者键的长度差异 | 依靠人工明确机构页面确认口径 |
| 单元测试与集成测试生成 | `scholar_input.rs`、`scholar_tests.rs` | 验证字段、来源版本、同名隔离、幂等与回滚 | 已验证 HTTP 路由，未验证多连接并发和跨模块联调 |
| 调试与缺陷修复 | `scholar_store.rs::current_source` | 旧 UUID 仍可命中历史版本，补查同来源同键的更新记录并验证 409 | 并发追加新版本的场景尚未验证 |

## 3 实际提示词资产（第三章⑥，须保留正文、版本与效果评价，严禁含密钥/令牌）

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-03-01 | 历史提示 | v1.0 | 未留存 | 无可核对正文，不追填 |
| P-03-02 | 决定来源作者键的存储边界 | v1.0 | Codex | 对 241–300 字符的合法输入生成 240 字符的存储值 |
| P-03-03 | 继续执行下一批两个实施子项 | v1.0 | Codex | 完成字段校验与路由接入 |
| P-03-04 | 接手并核对现状 | v1.0 | Codex | 确认 H1–H4、503 保护和未实现的批处理 |
| P-03-05 | 继续到下一个两项检查点 | v1.0 | Codex | 实施 H5、H6 |
| P-03-06 | 明确 DI10 机构页面确认条件 | v1.0 | 人工决定，Codex 实施 | 两层任一有效页面均可确认 |
| P-03-07 | 提交已完成变更，继续至下一个检查点 | v1.0 | Codex | 完成 H7、H8 的事务提交、路由验证和故障回滚测试 |
| P-03-08 | 开始 B1、B2 | v1.0 | Codex | 逐行核对归档，发现与 §3.2 的差异后暂停上报 |
| P-03-09 | 确定 487 条历史归档的兼容范围 | v1.0 | 人工决定，Codex 实施 | 限定历史入口，其他入口继续严格校验 |
| P-03-10 | 继续 B3、B4 | v1.0 | Codex | 完成项目与专利适配，验证来源数量、年度拨款及公告版本重放 |

### 提示词正文（脱敏）

P-03-02 完整正文

```text
超过240的截断吧
```

P-03-03 完整正文

```text
继续
```

P-03-04 完整正文（仅还原 Markdown 转义）

```text
请作为 SHARE 项目的模块开发工程师，接手 OpenSpec 任务包 `openspec/changes/<feat/03-etl-pipeline>/`。

硬性约束（违反任意一条均视为失败）：
1. 开始编码前，必须先完整阅读：
   - 根目录 `AGENTS.md`
   - 已冻结底座说明 `openspec/specs/00-foundation.md`
   - 本任务包全部 4 份文件：`openspec/changes/<change-id>/{proposal.md,design.md,specs/delta.md,tasks.md}`
   - `docs/dev/contracts/openapi.json` 中本模块对应的路径与 Schema 定义
2. 严禁修改 `proposal.md` 白名单之外的任何共享文件（尤其是 `share-core`、`share-storage`、`0001_initial_schema.sql`、`backend/apps/*`、`frontend/src/router/index.ts` 及其他模块目录）。跨模块同事务一律通过 `state.tx_services` 调用冻结 trait 并在本 crate 导出自己的 `*_tx_writer()`；后台任务直接实现本 crate 预接的 `run_*_tick`；前端路由一律写在各自 `features/*/routes.ts`。如发现底座缺口立即停止并上报。
3. 后端所有外部输入结构体必须启用 `#[serde(deny_unknown_fields)]`，对外 ID 一律使用 `public_id` 小写 UUID，子路由不含 `/api/v1` 前缀且路径参数用 Axum 0.8 `{param}` 语法，Outbox 事件统一引用 `share_domain::outbox_events` 常量；严格按 `proposal.md` 操作表逐项执行鉴权、版本号乐观锁与幂等（仅 **HTTP** `idempotent: yes` 操作强制 `Idempotency-Key` 头并调用 `acquire_idempotency` / `complete_idempotency_in_tx` / `release_idempotency`；内部 `process_batch` 按 `(task_id, batch_seq)` 批次回执保证幂等；`idempotent: no` 如注册/登录/退出不强加幂等头），并写脱敏审计。前端严格遵守 `00-foundation.md` §3.3 共享路由表，JSON 请求使用 `frontend/src/api/client.ts` 的 `apiClient`，multipart 上传使用 `uploadImportFile`，ORCID 302 授权启动使用浏览器顶层导航 `startOrcidNavigation`。
4. 写代码前先按 `proposal.md` 接口组/页面清单将 `tasks.md` 细化为原子子项；预计超过 1 小时的任务，每完成 `tasks.md` 中 2 个子项即勾选 `- [x]` 并暂停汇报当前 diff 与测试结果，待人工确认后再继续。
5. 提交前必须运行本模块 `design.md` 中的验证命令、`cargo clippy --workspace --all-targets -- -D warnings`（或前端 `npm run type-check && npm run build`）以及 `make check-all`，并贴出真实输出；同步按模板完善 `docs/dev/agentic/modules/<change-id>.md`（规范映射、五类 AI 应用、提示词正文与版本、AI/人工审查对比及修正案例）。严禁虚报测试通过。

请先检查目前实现的情况
```

P-03-05 完整正文

```text
继续
```

P-03-06 完整正文

```text
管理员提交任一公开机构页面并附理由即可视为确认
```

P-03-07 完整正文

```text
提交 git并继续完成
```

P-03-08 完整正文

```text
下一阶段
```

P-03-09 完整正文（回应仅兼容指定历史归档的建议）

```text
采用
```

P-03-10 完整正文

```text
下一阶段
```

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

- **B3、B4 自查与修正。** 首版项目清洗将一条含空 `program` 的 NSF 记录判为无效。对照该来源的 `fundProgramName` 后调整读取顺序，归档 40 条及两页对比均通过。另用反例发现财年可接受前导正号、日期别名冲突未复核，已收紧校验。本阶段未收到新的人工审查结论，未宣称人工签核。

- **归档兼容决定**。AI 检查发现严格套用统一信封会拒绝全部 487 条历史记录。人工批准保留稳定来源键、缺失网址及原始属性。已在固定归档入口执行，单独测试缺字段的新输入仍被拒绝。该确认不代表整模块人工签核。

- **AI 审查发现项**：OpenAPI 接受的来源作者键长度高于数据库列上限。
- **AI 测试修正**：原有统一输入错误处理将损坏 JSON 返回为 422。按 DI17 的语法错误规则单独处理并验证 400。此项由路由测试发现，尚未人工签核。
- **人工审查额外发现项（AI 漏检）**：待人工审查。
- **关键 AI→人工修正案例**：AI 起初报告长度差异并暂停。人工明确采用截断，Codex 实现字符边界截断并验证 `cargo test -p share-mod-etl`，5 项通过。2026-12-21 已在临时表验证同前缀映射冲突返回 409，旧映射保持原值。
- **DI10 人工修正**：AI 建议两层证据都引用同一机构页面。人工明确任一层提交公开机构页面并附理由即可确认。实现分别验证内层和外层单独提交页面的情形，另一层的过期记录仍会导致 409。该决定仅涉及确认方式，完整人工代码审查与签核尚未进行。
