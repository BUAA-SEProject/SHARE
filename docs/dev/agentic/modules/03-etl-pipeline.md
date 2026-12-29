# Agentic Coding 模块证据记录：`03-etl-pipeline`

- **对应任务包（已归档）**：[`openspec/changes/archive/03-etl-pipeline/`](../../../../openspec/changes/archive/03-etl-pipeline/proposal.md)；**As-Built 现行规格**：[`openspec/specs/03-etl-pipeline.md`](../../../../openspec/specs/03-etl-pipeline.md)
- **模块负责人**为范韶博，依据[项目分工表](../../../../openspec/DISPATCH.md)第 3 项。独立人工代码审查及验收签核尚无记录。
- **实现范围**见[任务清单](../../../../openspec/changes/archive/03-etl-pipeline/tasks.md)、[模块入口](../../../../backend/crates/share-mod-etl/src/lib.rs)和[验收场景](../../../../openspec/changes/archive/03-etl-pipeline/specs/delta.md)。`create_scholar` 是管理员 HTTP 操作，`process_batch` 是按任务与批号重放的内部操作。03 提供重分类、合并和拆分写入器，供 06 在治理事务中调用。

| 任务 | Git 提交 | 变更与验证重点 | 提示词编号 |
| --- | --- | --- | --- |
| H1–H6 | `534aa60` | 输入、路由、来源作者键、幂等和建人条件 | P-03-02 至 06 |
| H7–H8 | `0c0a682` | 建人提交、审计、Outbox 与 HTTP 重放 | P-03-07 |
| B1–B2 | `bc89ec0` | 历史归档、严格输入与论文 | P-03-08 至 09 |
| B3–B4 | `fe1b63b` | 项目资助与专利公告 | P-03-10 |
| B5–B6 | `9bbdf0a` | 奖项、来源键与版本 | P-03-11 至 12 |
| B7–B8 | `72b1cf4` | 成果去重、字段选值及关系 | P-03-13 至 15 |
| B9–B10 | `6a07d95` | 回执、租约与原子提交 | P-03-16 |
| B11–B12 | `e37ebd3` | 采集轮询、万条规模和首次覆盖率测量 | P-03-17 至 18 |
| T1–T2 | `42bd474` | 事务写入器与可逆的明细去重 | P-03-19 至 20 |
| V1–V2 | `4569686` | 默认及完整测试、采集单轮和全仓检查 | P-03-21 |
| V3 | `7282621` | 核对证据来源与人工决定，复测关键案例 | P-03-22 |
| P1–P2 | 本次修订 | 独立库、外键回滚、真实来源首批与复测 | P-03-23 至 29 |

## 1 规范-代码-测试映射与覆盖率（第三章① / ⑤）

下表按 T1、T2 阶段完整测试的 LLVM 行报告更新。每行统计实现列所列文件的全部可执行行，多个文件按覆盖行数与总行数合并计算。同一文件可对应多个操作，各行不可累加。各阶段记录保留当时的实测情况。

| Operation / AC 编号 | 实现文件与函数 | 自动化测试文件 | LLVM 行覆盖率（含默认忽略用例） | 状态 |
| --- | --- | --- | --- | --- |
| DI15 / `reclassify_records` | `reclassify.rs::apply_reclassification` | `reclassify_tests.rs` | 98.04% | 4 项重分类事务测试通过，06 联调待验证 |
| DI14、DI30 / AC21、AC22 | `lineage.rs` 的 `merge_sources_and_relations`、`split_sources_and_relations`，`lineage_relations.rs`、`lineage_details.rs`、`lineage_detail_history.rs` | `lineage_tests.rs`、`lineage_details_tests.rs` | 97.05% | 19 项合并拆分测试通过，正式验收 `not_executed` |
| DI17 / `create_scholar` 幂等 | `scholar_http.rs::create_idempotently` | `scholar_tests.rs` 重放、冲突、回滚释放 | 95.06% | 事务及路由重放测试通过 |
| DI10、DI30 / AC09 建人 | `scholar_store.rs::insert_scholar`、`current_source`、`display_topics` | `scholar_tests.rs` 版本、映射、发布、隔离 | 96.32% | 模块测试通过，AC09 未执行 |
| DI07–DI09 / `process_batch` 输入 | `envelope.rs` 中的 `archive`、`generated`、`upload` | `envelope_tests.rs` 全量归档、字段与坏行、混合数据集、上传边界 | 96.43% | 读取测试通过 |
| SP01、DI07–DI09 / AC08 论文 | `openalex.rs::OpenAlex`、`parse_page`、`paper.rs::clean_paper` | `openalex_tests.rs`、`paper_tests.rs`、`envelope_tests.rs` | 86.32% | 离线清洗、模拟分页与真实首批入库通过，在线连续分页待测 |
| DI05–DI09、DI30、SP01/02 / 项目 | `nsf.rs::Nsf`、`project.rs::clean_project`、`evidence.rs::save_fundings` | `nsf_tests.rs`、`project_tests.rs`、`evidence_tests.rs` | 94.50% | 归档分页、身份、年度事件、临时表重放及 NSF 真实首批入库通过 |
| DI07、DI08、DI30 / AC08 专利 | `patent.rs::clean_patent`、`evidence.rs` 中的 `save_publication`、`mark_pending_patent` | `patent_tests.rs`、`evidence_tests.rs` | 91.45% | 125 条归档清洗和临时表验证通过，AC08 未执行 |
| DI07、DI08、DI22、DI30 / AC08 奖项 | `award.rs::clean_award`、`Award::requires_version_review`、`cie.rs::archive` | `award_tests.rs`、`cie_tests.rs` | 97.10% | 287 条归档及 187 条预提取表格记录核对通过 |
| SP01、DI06、DI08、DI09、DI13 / 来源版本 | `source.rs::PreparedSource`、`source_store.rs::save` | `source_tests.rs`、`source_store_tests.rs` | 97.29% | 私有信封往返、隔离、重放及 PostgreSQL 临时表回滚通过 |
| SP02、DI11、DI13、DI22、DI30 / 成果入库 | `details.rs::project`、`matching.rs::merge`、`ingest.rs::ingest` | `details_tests.rs`、`ingest_tests.rs`、`ingest_evidence_tests.rs` | 95.55% | 四类详情、跨源冲突、换版、字段保护及保存点回滚通过 |
| SP02、DI08、DI10、DI15、DI30 / AC08、AC09 关系 | `contributor.rs::save`、`affiliations.rs::save` | `contributor_tests.rs`、`affiliations_tests.rs` | 97.01% | 强映射、拒绝保护、同名消歧、机构与分类回归通过，端到端验收未执行 |
| ADR02/03、DI08/13/15 / `process_batch` 写入与回执 | `batch.rs::process_batch`、`batch_receipt.rs`、`batch_events.rs::publish` | `batch_tests.rs`、`batch_events_tests.rs` | 95.82% | 临时表与独立库已核对归档计数、重放、复核交接及双路事件，见 P1 |
| DI09/19 / `process_batch` 进度与失败 | `batch.rs` 的 `active`、`check_progress`、`report_failure`、`audit` | `batch_fence_tests.rs`、`batch_tests.rs`、`batch_fixtures.rs` | 94.46% | 跨连接锁等待、停止、回滚、失败和审计验证通过，02、06 真实交接待联调 |
| ADR02、DI07–09、DI31 / 采集轮询 | `lib.rs::run_batch_worker_tick`、`worker.rs`、`worker_api.rs`、`worker_files.rs`、`worker_pdf.rs`、`worker_store.rs` | `worker_tests.rs`、`worker_api_tests.rs`、`worker_files_tests.rs`、`worker_pdf_tests.rs` 和 `worker_store.rs` 内联测试 | 92.29% | 读取、续跑、互斥、拒绝迟到提交、失败交接通过，实际调度待联调 |
| DI08、DI09、DI13 / AC06、AC08 | `batch.rs::process_batch`、`process_on`、`ingest.rs` | `batch_scale_tests.rs` | 95.64% | PostgreSQL 临时表规模和三类边界通过，正式验收 `not_executed` |
| DI10 / `create_scholar` 输入 | `share-mod-etl/src/scholar_input.rs` 的请求、规格和证据类型 | 同文件 `tests` | 98.70% | 字段必填、未知字段及长度边界测试通过 |
| DI10 / `create_scholar` 校验与路由 | `scholar_input.rs::CreateScholarInput::validate`、`scholar_http.rs::create_scholar` | `scholar_input.rs` 字段与证据单测、`scholar_tests.rs::http_authorization_precedes_replay_and_invalid_input_never_reserves_a_key` | 97.19% | 鉴权、CSRF 和请求错误测试通过 |
| DI10、DI17、DI19、DI30 / `create_scholar` 提交 | `scholar_http.rs::create_in_tx`、`audit`，`scholar_store.rs::CreatedScholar::response` | `scholar_tests.rs` 的 `http_*` 路由测试 | 95.74% | 创建、冲突、脱敏审计及双路投递写入测试通过 |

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

### 2026-12-21　B5、B6 阶段记录

基线 `fe1b63b`。依据 Baseline 2.2、Architecture 1.4、SP01、DI05–09、DI13、DI22、DI30、OpenAPI 2.2.0 与 Schema v2，核对项目奖名单、来源身份和版本保留。测试输入含 2026-10-24 的 JSONL 归档和电子学会 2025 年名单的预提取表。

- **奖项。** 归档 287 条中，科技部 108 条使用官方项目编号，电子学会 169 条使用奖项体系、年度、奖种、等级与局部序号定位，另 10 条 Nobel 个人奖标记为范围外。提名、受理、公示和未知状态均不满足正式授奖条件。题名或编号发生冲突时，`requires_version_review` 返回复核标志。比对旧名单候选和建立复核案留给 B7、B9。
- **原表。** 固定的 20 页提取表中，169 条项目的来源字段与归档一致。24 条自然科学奖合并列只保留人员原文，不推断人员和完成单位关系。另 18 条个人奖在生成 JSONL 时已经排除，本次从原表独立检查。仅验证固定提取表的结构和清洗，没有解析 PDF 字节或启用未知名单。
- **身份与版本。** 按人工决定，500 字符以内的内部来源键和外部版本保留在可序列化的私有信封中。库内 320 字符上限不变，超长键及 `~etl:` 前缀键使用包含来源和范围的 SHA-256 映射。多来源文件和模拟数据也使用独立命名空间。JSONL 入口仍限制 320 字符。内容摘要按来源载荷递归排序对象键，保留数组顺序与提供方业务时间，排除外部版本、任务和采集时间等本地属性。库内规则版本取 `sp01-v1`。同键重放任一已有内容摘要都返回原记录，包含 A、B、A 的历史重放。新内容追加一行，等待成果身份核对。
- **事务与隔离。** 调用方提供私有对象引用和批次事务。按任务公开 ID 只读核对来源登记、使用依据、类型和范围，并按来源取得事务级锁。无稳定身份的记录只按完全相同的载荷去重。坏行通过文件摘要、行号与固定原因定位，文件级失败不生成已处理行。合并读取 487 条归档与 187 条表格记录，169 条重放，临时表保留 505 条来源，其中 413 条通过清洗、64 条缺申请号待关联、28 条范围外。所有行的成果关联均为空。
- **验证与边界。** `cargo test -p share-mod-etl` 实测 87 项通过、23 项忽略。加 `-- --include-ignored` 后 110 项通过，覆盖历史重放、同源跨范围隔离、来源引用和事务回滚。工作区 Clippy 和 `make check-all` 通过。未安装 `cargo-llvm-cov`，行覆盖率未测。数据库测试使用连接级临时表，未验证外键、跨连接竞争或 RustFS 上传。批次回执、租约重检、调度接线及规模验收待后续阶段完成。AC06、AC08、AC09 仍为 `not_executed`。

### 2026-12-21　B7、B8 阶段记录

基线 `9bbdf0a`。按 Baseline 2.2、Architecture 1.4、SP02、DI08、DI10、DI11、DI13、DI15、DI22、DI30、OpenAPI 2.2.0 和 Schema v2，将来源版本接入四类成果、作者与机构关系。变更限于 03 的单条处理和相关测试。

- **成果身份与状态。** 核对最近已关联的同来源稳定键、范围、类型、主标识、题名与历史状态。活跃标识冲突时保留原公开成果，新来源隔离待复核。同一名单内同题名换号触发复核。专利补充仅能补已知版本，项目拨款冲突回滚本次规范写入。无 DOI 论文取规范题名前两个字符分组，按字符二元组集合计算 Jaccard。相似度至少 0.90、同年且有共同已确认作者时创建待审候选，其余弱标识成果保留重复风险标记。
- **字段依据。** 按人工决定只读当前人工决定及其来源。自动选择调用 `record_audit_in_tx`，用系统主体和 `source_worker` 标记记录字段名、来源公开 ID、内容版本、成果前后版本及 `sp02-v1`，不记录题名、署名、网址或标识正文。相同值只补来源，不转移自动选值的归属。旧的人工题名不阻止补充明确日期。刊名最多 500 字，超过 300 字只存详情；机构名超过 240 字留在私有来源，送复核。
- **人员、机构与分类。** 仅有姓名或未经核实的 ORCID 时不建立公开身份。普通上传只延续已确认的活动映射。新映射限同码在线来源、无预览的固定归档及内部模拟数据集，长作者键、混合提供方与模拟键使用分域摘要。多机构只在唯一确认时写入署名单值机构列。历史相似度只用明确对应署名的机构，软分数仅供复核。分类按任务开始时的有效映射和明确的来源词表版本处理，记录任务映射版本；未知分类不按同名推断，不覆盖人工决定。
- **归档回归。** 以 2026-10-24 的 487 条归档在 Schema v2 连接级临时表逐条入库并重放。411 条关联至 410 项成果，其中 396 项处于已发布状态（奖项 277、论文 34、专利 56、项目 29），14 项待审（论文日期 1、项目日期 10、授权依据 3）。64 条缺申请号待关联，10 条个人奖范围外，2 条孤立专利补充隔离。逐条重放均计为重复。
- **验证与边界。** 默认模块测试 98 项通过、57 项忽略。加入 `-- --include-ignored` 后 155 项全部通过。工作区 Clippy 和 `make check-all` 通过，核对 104 份 Markdown、420 个本地链接、97 个操作、40 个 Schema 和 31 个示例。未安装 `cargo-llvm-cov`，行覆盖率未测。临时表不验证生产外键、跨连接竞争、私有对象上传或检索投影。复核载荷待 B9 调用冻结接口建案，批次回执、事件、租约及规模验收留给后续阶段。AC06、AC08、AC09、AC20、AC38 仍为 `not_executed`。

### 2026-12-21　B9、B10 阶段记录

基线 `72b1cf4`。按 Baseline 2.2、Architecture 1.4、ADR02/03、DI08/09/13/15/19、OpenAPI 3.1.0（接口版本 2.2.0）与 Schema v2，把单条处理接入内部 `process_batch`。批次由持有执行版本与租约的采集端传入，原始对象须已私有归档。内部操作不挂载 HTTP 路由。

- **回执和计数。** 按任务公开 ID 取得事务锁，按任务和批号优先查回执。首次响应和重放读取相同的持久字段，包括数据库保存时刻。已停止、已结束或已有后续批次时仍能重放。新增、更新、重复和隔离互斥，只有隔离项累加隔离原因。四类成果辅助数只统计新建，还分别统计新来源版本、学者、机构、贡献、分类、复核案与事件。任务游标缺省时存空值，响应按字符串契约返回空串。`publication_pending` 按本批保存的事件数是否大于零确定，重放不随消费进度变化。
- **写入和交接。** 同批逐条调用 `ingest`。公开成果、已确认且公开的学者按变动版本分别向搜索和统计投递。每条复核输入交给 06 的 `open_auto_case`。03 只写本模块表，02 的 `commit_batch_progress` 推进计数与游标，末批调用 `mark_task_succeeded`。审计记录系统主体、任务公开 ID、前后版本、批号、执行版本、固定原因和汇总，不记录原文、游标、私有路径或租约值。
- **停止与失败。** 批号从 1 连续增长，条数不超过任务批量及 1000。处理前检查来源、状态、执行版本与有效期，提交前锁定来源和任务并重查。进度写入后重新读取当前租约，终结清除租约后再按原有效期检查数据库时钟。处理失败先回滚，随后在新事务中复查回执和执行归属，再调用 02 的 `mark_task_failed_or_retrying` 并记录失败审计。已提交的前批保持原计数和游标。
- **实测。** PostgreSQL 临时表中以一批处理 487 条归档，新增 410、更新 1、重复 0、隔离 76。新建论文 35、专利 59、项目 39、奖项 277，含待审成果。隔离包括缺申请号 64、范围外 10、孤立补充 2。同批重投返回相同回执，各表计数不变。双连接测试通过数据库阻塞关系确认任务锁生效。第二路投递、复核、回执、成功审计、进度更新及末批终结共六处注入故障均触发全批回滚。另验证失败交接与失败审计各自出错时不留下部分状态。
- **验证范围。** `cargo test -p share-mod-etl` 默认 98 项通过、85 项忽略。加 `-- --include-ignored` 后 183 项通过，含 28 项批次回归。模块格式、工作区 Clippy 和 `make check-all` 通过，核对 104 份 Markdown、420 个本地链接、97 项操作、40 个 Schema 和 31 个示例。环境缺少 `cargo-llvm-cov`，覆盖率未测。02、06 用冻结接口测试替身模拟，另验证占位接口返回 503 且不提交批次。未验证生产外键、真实 02/06 交接、对象上传、投影消费、采集单轮和一万条规模。AC06、AC08、AC09 保持 `not_executed`。

### 2026-12-21　B11、B12 阶段记录

- **依据与边界。** 在 `6a07d95` 上按 ADR02、DI07–09、DI13、DI31 和冻结底座 §3.2 接通 `run_batch_worker_tick`。03 只读轮询已派发、来源启用且租约有效的运行中任务。每轮每来源最多一批。02 负责调度、续租、停止、重试和创建恢复任务。没有新增 HTTP 入口。
- **批次执行。** 按来源公开 UUID 取得 PostgreSQL 咨询锁，再读取执行版本、来源版本、映射、范围、批量及游标。网络和对象读写期间不持有写事务。先把信封写入私有原始桶，再通过与 `process_batch` 共用的 `process_on` 提交。提交前和失败交接前核对执行归属与输入快照。回执按任务和批号重放。对象和数据库不能联合回滚，写入中断可能留下没有数据库引用的私有对象，清理策略待集成核对。
- **来源参数。** 02 尚未提供实际派发样本。03 采用以下来源专用参数。OpenAlex 仅接受 `publication_year` 或 `from_updated_date` 之一，NSF 接受 `keyword`。OpenAlex 单页 100 条，小批续读校验整页顺序、摘要和后续游标。NSF 偏移从 1 起。限流超过 15 分钟时，失败说明和脱敏审计记录下次允许时间。未替 02 写调度列。
- **文件。** 内部数据集参数为 `dataset_name`，固定归档名为 `normalized-records.jsonl`。生成集核对清单、摘要、分项计数和范围。混合集按任务的真实或模拟范围筛选，无法核算类型或范围时拒绝。上传参数为空对象，沿同来源、同范围、同映射的恢复链核对原任务已消费预览、上传者、文件长度与摘要，不以预览样例代替全文。文本 PDF 仅支持 `cie_award` 已核对的 20 页原件及对应提取表，两份摘要均须一致。187 行中个人奖 18 行隔离，24 行合并列不生成结构化人员或机构关系。新版和未知版式须另行核验，未实现通用 PDF 抽取。
- **AC06 / AC08 模块实测。** PostgreSQL 临时表的 10 批共 10000 条模拟输入得到新增 9970、更新 10、重复 10、隔离 10。第 6 批在部分写入后注入数据库故障，已提交 5 批的计数、游标及关联记录保持不变。替换执行后重试成功，逐批重放全部输入并逐份比对回执，成果和事件没有增加。独立任务再新增 30 项，核对 10000 个不同 DOI。另验证无作者论文、缺申请号专利和合并列奖项。全部使用 02、06 冻结接口替身，临时表不保留业务数据。
- **验证结果。** `cargo test -p share-mod-etl` 默认 119 项通过、99 项忽略。加 `-- --include-ignored` 后 218 项通过、0 项失败，用时 142.85 秒。模块格式和工作区 Clippy 均通过。
- **实测环境。** 宿主默认端口无法访问本地 RustFS，首次合成写入失败。经仅在测试期间启用的本机回环转发，已在现有私有桶完成合成对象写入、读回、长度错配拒绝和清理。未修改共享服务配置。采集单轮在空队列返回 0。未做真实 02、06 联调、在线 API 抓取、08 生成器百万行性能测试或下游投影验收。覆盖率工具缺失，行覆盖率未测，AC06、AC08、AC09 保持 `not_executed`。

### 2026-12-21　T1、T2 阶段记录

基于 `e37ebd3`、Baseline 2.2、Architecture 1.4、OpenAPI 2.2.0 和 Schema v2。按 DI14、DI15、DI30 替换两个预装配的占位写入器，涉及 `reclassify_records`、`merge_achievements`、`split_achievement` 和 AC21、AC22。只使用 06 传入的事务。03 不新增 HTTP 操作。06 负责管理员鉴权、幂等键、目标版本、治理状态、人员关系、复核清单、治理审计、统计版本切换和 Outbox。

- **重分类。** 人工同意由 06 在同一事务校验指定映射 ID 及其版本。03 锁住成果、启用的目标主题及其映射，要求恰好一条有效批准映射。按同一目标体系及来源体系、版本、代码核对旧分类的映射和有效期。缺证、多解或冲突返回 409。人工确认和已结案的相关分类决定返回 `false` 供 06 复核。重放当前分类和映射版本返回 `true`，不重复写入。审计仅保留相应公开 ID 与版本摘要。
- **合并与拆分。** 锁定全部参与成果及历史来源，核对类型、范围、有效标识和分组。空组、重叠、自指或数量越界返回 422。遗漏、外来来源、目标已占用或证据冲突返回 409。事务保存点覆盖专利、资助、分类、机构、来源迁移及系统审计。调用方回滚可撤销整个操作。合并按机构与角色去重，未知机构按原名及角色区分，确认状态不一致时拒绝。已移除关系不会自动恢复。拆分按来源公开 ID 和内容版本分配机构证据，无法归属的证据留在原成果并标为待复核。合并保留被吸收成果的分类依据，按主题给保留成果去重。分类没有逐条来源外键，拆分时原分类只留作历史。
- **附属记录。** 专利按局与完整公开号、资助按财年与非空外部号核对。只有事实完全一致时才去重。同事务通过 `record_audit_in_tx` 记录来源迁移和重复明细的公开 ID、来源版本、事实摘要，不写原始正文、金额、日期或私有对象地址。后续拆分核对保留行及历史快照后，按来源恢复原公开 ID 和明细。事实、归属或版本变化返回 409。恢复依赖保留对应审计，无法补回没有历史映射的旧删除记录。
- **验证范围。** 在 PostgreSQL 17 的连接级临时表中执行 23 项定向测试，覆盖重分类 4 项、合并拆分和机构 10 项、专利及资助 9 项。复用 Schema v2 列、检查约束及索引，未复制外键。未验证 06 的 HTTP 端到端治理、生产并发批准映射或下游统计切换。AC06、AC08、AC09、AC21、AC22 仍为 `not_executed`。
- **模块验证。** `cargo fmt -p share-mod-etl -- --check`、工作区 Clippy 严格检查均通过。默认 `cargo test -p share-mod-etl` 通过 119 项，忽略 122 项。使用本地 PostgreSQL 和 RustFS 执行 `cargo llvm-cov -p share-mod-etl -- --include-ignored`，241 项全部通过，耗时 142.29 秒。LLVM 汇总、JSON 和 LCOV 的 LF/LH 一致，覆盖 6615/7021 行（94.22%），通过 80% 行覆盖率门槛。T1 覆盖 100/102 行，T2 的四个实现文件合计覆盖 626/645 行。按 LCOV DA 行号排除夹具和内联测试的辅助统计为 6178/6532（94.58%）。以上为模块级实测，未启动真实采集任务。
- **全仓检查。** `make check-all` 通过。检查 104 份 Markdown、420 个本地链接、14 份 JSON 和 6 份构件文档，未发现敏感信息或断链。契约覆盖 97 个操作、40 个 Schema 和 31 个示例。工作区默认测试通过，60 个正式验收场景均保持 `not_executed`。
- **前次对照。** 安装 `cargo-llvm-cov` 后在 `e37ebd3` 测得默认 119 项通过、99 项忽略，LLVM 行覆盖率 2911/6274（46.40%）。包含实库等默认忽略用例时，218 项全部通过，覆盖 5889/6274 行（93.86%）。本阶段新增 23 项实库测试，须带 `--include-ignored` 才会运行。

### 2026-12-21　V1、V2 最终验证

对提交 `42bd4748afb1d8d8c7bc5899eb85e457a9447cb7` 按 DI28 / NFR09 复测模块行覆盖率、AC06、AC08、AC09 涉及的模块用例及两项事务交接。此次只更新任务与证据记录。两次覆盖率测量均使用 `cargo-llvm-cov 0.9.4`，在相同的 36 个文件上分别核对 LLVM 汇总、JSON 及 LCOV 的 LF/LH。上表 19 行均与本次完整报告一致。

| 模块验证命令 | 通过 | 失败 | 忽略 | LLVM 行覆盖率 |
| --- | ---: | ---: | ---: | ---: |
| `cargo test -p share-mod-etl` | 119 | 0 | 122 | 未采集 |
| `cargo llvm-cov -p share-mod-etl` | 119 | 0 | 122 | 2911/7021（41.46%） |
| `cargo llvm-cov -p share-mod-etl -- --include-ignored` | 241 | 0 | 0 | 6615/7021（94.22%） |

- **覆盖率。** 默认测试跳过依赖本地服务的用例，未达到 80%。完整测试耗时 140.71 秒，随后执行 `cargo llvm-cov report -p share-mod-etl --fail-under-lines 80` 通过。四类清洗文件 `paper.rs`、`patent.rs`、`project.rs`、`award.rs` 合计 1131/1178（96.01%）。`matching.rs`、`contributor.rs`、`affiliations.rs` 合计 1127/1175（95.91%）。`openalex.rs` 为 103/154（66.88%），`transport.rs` 为 68/127（53.54%）。只核验了 03 模块，DI28 要求的至少三个核心模块仍需项目级核对。
- **实库范围。** 本地 PostgreSQL 17 临时表复现第 6 批故障回滚、重试和 10 批回执重放。10×1000 条合成输入得到新增 9970、更新 10、重复 10、隔离 10。另一个任务新增 30 条后才核得 10000 个不同 DOI。临时表未复制外键，跨模块写入使用测试替身。通过临时本机回环转发验证 RustFS 私有桶合成对象的写入、读回和清理。
- **采集单轮。** 运行 `cargo run -p share-collector -- --once` 前后，符合来源启用、运行中且租约有效的任务数均为 0，完成时返回 `processed_items=0`。仅验证启动、空队列轮询和正常结束。02 的调度仍返回 0，真实派发、外部 API、06 治理及下游检索联调未验证。
- **工作区。** `cargo fmt -p share-mod-etl -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 和 `make check-all` 均通过。全仓默认测试合计 140 项通过、0 项失败、122 项忽略。检查 104 份 Markdown、420 个本地链接、14 份 JSON、8 对模型与图片及 6 份构件文档，敏感信息扫描无发现。契约检查覆盖 97 个操作、40 个 Schema、31 个示例。60 个正式验收场景均保持 `not_executed`。

### 2026-12-22　P1、P2 提交前补充验证

本轮以 `7282621` 为起点。原有临时表不复制外键，在线采集此前仅有归档或模拟响应。补充[独立库与真实来源测试](../../../../backend/crates/share-mod-etl/src/worker_preflight_tests.rs)，核对 DI07–DI09、DI13、ADR02/03 及 AC06、AC08 的相关步骤。只改动 03 测试和测试开关，未改业务实现、迁移或共享配置。

- **隔离方式**。每项测试使用本机 PostgreSQL 17 新建的独立随机库，执行原始 `0001_initial_schema.sql`，确认 78 个外键均有效。测试预置禁用账号、来源和运行中任务，03 走实际轮询、清洗、事务与回执路径。02、06 的写入接口使用测试替身。原始对象在内存中校验内容和摘要，未把在线样本写入共享对象桶。测试结束后已核对无遗留测试库。
- **P1 归档**。使用 `normalized-records.jsonl` 的 487 条原始记录，批量上限 250。首批在提交阶段把回执关联到不存在的任务，实际触发外键拒绝。来源、成果、复核、回执、事件、投递及成功审计均为 0，游标为空。另一个事务留下 1 条失败审计，状态为 `retrying`。换发租约后两批处理 250 和 237 条，新增 410、更新 1、重复 0、隔离 76。其中缺申请号的 64 条专利均未关联成果，另有 10 条超出范围、2 条缺少主记录的补充。410 项成果中已发布 396 项、待复核 14 项。两批全部重放后仍为 2 张回执、487 条来源、404 个事件和 808 条投递，任务版本、计数、审计和游标未变化。
- **P2 OpenAlex**。初测因未配置授权而拒绝请求，未生成来源、回执或游标。用户确认激活后，以 2024 年论文为过滤条件，按适配器固定页长 100 发起首页请求，仅处理前 5 条。5 条均入库并发布，1 张回执、185 个事件、370 条投递，游标与回执一致。授权只用于本次验证，未保存密钥或变更共享配置。
- **P2 NSF**。按关键词 `data` 从第 1 条取 5 条。5 条均关联新项目，产生 1 张回执，游标一致。5 个项目起始年份均晚于采集年，均触发 `project_date` 复核，未发布，事件和投递均为 0。来源入库数与公开数分别核算。
- **范围**。两源各验证首批，未继续翻页或完成全量采集。尚未验证 02 真实派发、06 治理事务、下游投影消费、生产环境和正式规模验收。AC06、AC08、AC09、AC21、AC22 保持 `not_executed`。

在 `backend/` 运行以下命令。独立库测试需本机建库权限，两个在线测试还需可用网络，OpenAlex 需由运行环境提供授权。三项单独核对，不计入默认或常规完整测试的覆盖率。

```bash
cargo test -p share-mod-etl --features preflight worker::tests::preflight::archive_ -- --ignored --nocapture
cargo test -p share-mod-etl --features preflight worker::tests::preflight::nsf_first_batch -- --ignored --nocapture
cargo test -p share-mod-etl --features preflight worker::tests::preflight::openalex_first_batch -- --ignored --nocapture
cargo clippy -p share-mod-etl --features preflight --all-targets -- -D warnings
```

默认模块测试通过 119 项、忽略 122 项，默认 LLVM 行覆盖率为 2911/7029（41.41%）。包含常规忽略用例的完整测试通过 241 项，耗时 147.31 秒，行覆盖率为 6623/7029（94.22%），通过 80% 门槛。P1、P2 的 3 项显式测试另行通过。 03 格式检查、启用补充测试的 Clippy、全工作区严格 Clippy 和 `make check-all` 均通过。全仓默认测试合计 140 项通过、122 项忽略。检查覆盖 104 份 Markdown、439 个本地链接、97 个操作、40 个 Schema 和 31 个示例，未发现敏感信息。60 个正式验收场景仍为 `not_executed`。

## 2 智能体五类任务应用实录与能力边界（第三章③）

| 任务类型 | 实际使用场景（贴出具体文件/提交） | AI 产出有效部分 | AI 局限/边界与人工接管点 |
| --- | --- | --- | --- |
| 单元测试与集成测试生成 | `worker_preflight_tests.rs`、`batch_fixtures.rs` | 用真实外键拒绝无效回执，验证提交失败、重试、重放和两源首批 | 测试替身只模拟交接，在线样本会变化 |
| 调试与缺陷修复 | `worker_preflight_tests.rs` | 修正连接释放顺序，按回执核对随采集年份变化的复核与事件数量 | 用户批准外部授权并完成激活，业务签核仍待人工执行 |
| 模块/代码生成 | `reclassify.rs`、`lineage.rs` | 实现两项冻结事务接口和系统审计 | 06 仍负责指定映射和版本校验、治理状态及投影事件 |
| 代码续写与补全 | `lineage_relations.rs`、`lineage_details.rs` | 复用来源证据格式，按归属迁移机构和附属记录 | 无法归属的机构依据留待复核 |
| 代码解释与依赖梳理 | `ClassificationTxWriter`、`MappingSpec`、Schema v2 | 发现仅有主题和版本不能唯一确定指定映射 | 人工决定只接受唯一有效候选 |
| 单元测试与集成测试生成 | `reclassify_tests.rs`、`lineage_tests.rs`、`lineage_details_tests.rs` | 先复现占位错误，再验证冲突、回滚、重放及连续合并拆分 | 单连接测试未覆盖真实 06 流程和并发批准 |
| 调试与缺陷修复 | `lineage_relations.rs`、`lineage_detail_history.rs` | 修复确认状态错误继承和去重后再拆分丢失明细 | 依赖对应审计留存和事实摘要一致 |
| 模块/代码生成 | `worker.rs`、`worker_store.rs` | 轮询已派发任务、私有归档和批次提交 | 02 管理执行租约，部署环境须能访问私有桶 |
| 代码续写与补全 | `worker_files.rs`、`worker_api.rs`、`worker_pdf.rs` | 生成集分流、页内恢复、登记 PDF 双摘要核对 | 新版 PDF 需审核对应提取规则 |
| 代码解释与依赖梳理 | `InputStamp`、`TaskFailureUpdate`、DI09、DI31 | 区分原任务与恢复任务，核对限流时间和失败交接字段 | 来源参数名称待 02 集成确认 |
| 单元测试与集成测试生成 | `batch_scale_tests.rs`、`worker_tests.rs` | 故障后逐批完整重放，核对 10000 项不同 DOI 及游标恢复 | 合成数据和临时表不证明真实生产性能 |
| 调试与缺陷修复 | `envelope.rs`、`source_tests.rs` | 复现空题名阻断整页和归档重复读取风险，修复后回归 | 新来源仍需单独验证字段和授权范围 |
| 模块/代码生成 | `batch.rs`、`batch_receipt.rs` | 按批次提交、读取原回执、失败后重查执行归属 | 02 负责实际租约管理和重试调度 |
| 代码续写与补全 | `batch_events.rs`、`ingest.rs` | 在后续来源改变同一对象前记录本次公开版本 | 04、07 消费效果待联调 |
| 代码解释与依赖梳理 | `BatchProgressUpdate`、`TaskFailureUpdate`、`Resp_BatchResult` | 区分任务版本、执行版本及批次回执，核对两个写入器归属 | 辅助计数键名和空游标表示由本模块选择，待集成核对 |
| 单元测试与集成测试生成 | `batch_fence_tests.rs`、`batch_tests.rs` | 双连接锁等待、487 条回执重放、六处故障回滚 | 第二连接只持锁，未模拟两个进程同时写生产表 |
| 调试与缺陷修复 | `batch.rs::check_progress`、`audit` | 修复进度更新后租约失效仍可提交及审计版本遗漏 | 真实任务状态流转待接入 02 后复核 |
| 模块/代码生成 | `matching.rs`、`ingest.rs` | 处理历史来源、候选、字段选值和回滚 | 实际复核决定由管理员负责 |
| 代码续写与补全 | `affiliations.rs`、`contributor.rs` | 接入四类成果的机构、分类及贡献关系 | 来源没有可靠身份时保留未消歧关系 |
| 代码解释与依赖梳理 | `field_decisions`、`record_audit_in_tx`、`type_details` | 识别人工决定归属、刊名及机构名的列宽差异 | 人工明确证据与长字段处理方式 |
| 单元测试与集成测试生成 | `ingest_evidence_tests.rs`、`ingest_tests.rs` | 覆盖四类归档重放、跨源冲突和年度拨款回滚 | 临时表不覆盖生产外键及跨进程竞争 |
| 调试与缺陷修复 | `matching.rs`、`contributor_tests.rs` | 复现日期降级、项目状态丢失、拒绝映射可能被绕过并补测 | 阈值仍待人工标注样本校准 |
| 模块/代码生成 | `award.rs`、`cie.rs` | 实现官方编号和局部序号区分、合并列保护及名单布局校验 | 新版名单及正式授奖依据须核实 |
| 代码续写与补全 | `envelope.rs`、`source.rs`、`paper.rs` | 复用严格字段解析和 arXiv 版本提取 | 历史归档的缺失网址例外保持原范围 |
| 代码解释与依赖梳理 | `SourceEnvelope` 与 `source_records` | 发现键长不同、外部版本与库内整数版本语义不同 | 人工确认私有对象和数据库的保存分工 |
| 单元测试与集成测试生成 | `source_store_tests.rs` | 验证 169 条重复、64 条待关联和 28 条范围外来源以及回滚 | 临时表与正式采集链路仍需联调 |
| 调试与缺陷修复 | `source_tests.rs`、`envelope.rs` | 反例发现内部载荷重复来源字段会被后值覆盖，改为拒绝 | 供应商原始属性继续按来源规则核对 |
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

编号从 P-03-02 到 P-03-29，共 28 条记录，P-03-28 仅保留脱敏的授权答复。P-03-01 在初始模板中为示例编号，早期记录没有可核验的原文或版本，未计入实录。P-03-04 是本模块实际收到的接手请求，版本按本表管理。[项目提示词清单](../02-提示词资产清单.md)另行管理通用模板 `PROMPT-01` 的版本。简短的继续指令沿用 P-03-04 的白名单、事务边界和逐两项确认要求，适用阶段见开头的提交表。

| 编号 | 用途 | 版本 | 使用模型/工具 | 效果评价与迭代原因 |
| --- | --- | --- | --- | --- |
| P-03-02 | 决定来源作者键的存储边界 | v1.0 | 人工决定，Codex 实施 | 对 241–300 字符的合法输入生成 240 字符的存储值 |
| P-03-03 | 继续执行下一批两个实施子项 | v1.0 | Codex | 完成字段校验与路由接入 |
| P-03-04 | 接手并核对现状 | v1.0 | Codex | 确认 H1–H4、503 保护和未实现的批处理 |
| P-03-05 | 继续到下一个两项检查点 | v1.0 | Codex | 实施 H5、H6 |
| P-03-06 | 明确 DI10 机构页面确认条件 | v1.0 | 人工决定，Codex 实施 | 两层任一有效页面均可确认 |
| P-03-07 | 提交已完成变更，继续至下一个检查点 | v1.0 | Codex | 完成 H7、H8 的事务提交、路由验证和故障回滚测试 |
| P-03-08 | 开始 B1、B2 | v1.0 | Codex | 逐行核对归档，发现与 §3.2 的差异后暂停上报 |
| P-03-09 | 确定 487 条历史归档的兼容范围 | v1.0 | 人工决定，Codex 实施 | 限定历史入口，其他入口继续严格校验 |
| P-03-10 | 继续 B3、B4 | v1.0 | Codex | 完成项目与专利适配，验证来源数量、年度拨款及公告版本重放 |
| P-03-11 | 继续 B5、B6 | v1.0 | Codex | 完成奖项名单适配和来源事务保存 |
| P-03-12 | 确认长键及外部版本的保存方式 | v1.0 | 人工决定，Codex 实施 | 支持长键与保留前缀的确定性映射，未改冻结表结构 |
| P-03-13 | 继续 B7、B8 | v1.0 | Codex | 按 SP02 核对成果身份、来源选值与关系治理 |
| P-03-14 | 确认 DI13 自动选值的溯源方式 | v1.0 | 人工决定，Codex 实施 | 只读人工决定，来源和脱敏审计记录自动依据 |
| P-03-15 | 确认刊名和机构名的长度处理 | v1.0 | 人工决定，Codex 实施 | 500 字刊名完整保存，300 字机构名不截断、不自动关联 |
| P-03-16 | 继续 B9、B10 | v1.0 | Codex | 完成内部批次事务与提交校验，复现并修正迟到提交和审计缺项 |
| P-03-17 | 继续 B11、B12 | v1.0 | Codex | 接通采集轮询，验证万条批次恢复、重放、去重和三类清洗边界 |
| P-03-18 | 暂停写入器并验证覆盖率 | v1.0 | Codex | 在 `e37ebd3` 区分默认测试与包含实库用例的覆盖率 |
| P-03-19 | 恢复 T1、T2 | v1.0 | Codex | 核对 06 交接参数，发现指定映射 ID 无法唯一还原 |
| P-03-20 | 确认 T1 保守处理 | v1.0 | 人工决定，Codex 实施 | 仅唯一有效批准映射可继续，歧义或来源证据不符拒绝 |
| P-03-21 | 最终验证 V1、V2 | v1.0 | Codex | 对同一提交复测两种覆盖率、采集单轮与全仓检查，标明实库和正式验收的边界 |
| P-03-22 | 完成 V3 证据核对 | v1.0 | Codex | 核对提交、规范与复测记录，修正 H6 决定的归因及路由测试出处 |
| P-03-23 | 确认 PR 准备情况 | v1.0 | Codex | 区分模块提交检查、跨模块联调与正式验收 |
| P-03-24 | 确认未测范围 | v1.0 | Codex | 区分临时表测试、完整迁移与外部来源实测 |
| P-03-25 | 安排验证顺序 | v1.0 | Codex | 明确可以在模块内执行的验证和依赖其他模块的工作 |
| P-03-26 | 执行 P1、P2 | v1.0 | Codex | 在独立库验证真实外键、两批归档、重放与在线小样本 |
| P-03-27 | 配置 OpenAlex | v1.0 | Codex | 依照既有接口接入临时授权，没有匿名降级 |
| P-03-28 | 授权申请 | v1.0 | Codex | 人工确认申请地址，仅用于官方激活，正文隐去个人邮箱 |
| P-03-29 | 确认激活 | v1.0 | Codex | 人工点击激活链接后，完成 OpenAlex 首批实测 |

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

P-03-11 完整正文

```text
确认 请继续
```

P-03-12 完整正文

```text
采用。长键和保留前缀键使用带命名空间的 SHA-256 摘要，私有原始对象保留完整键和外部版本，库内内容版本单独递增
```

P-03-13 完整正文

```text
下一阶段
```

P-03-14 完整正文（回应自动选值通过来源记录及同事务审计追溯的建议）

```text
采用该方案，自动处理标记为 source_worker，不伪造人工决定
```

P-03-15 完整正文

```text
刊名完整写入 type_details.venue，超长时冗余列留空。超长机构名保留完整私有原文并送复核，不截断、不猜测关联
```

P-03-16 完整正文

```text
请继续
```

P-03-17 完整正文

```text
继续
```

P-03-18 完整正文

```text
安装 cargo llvm-cov 测试并验证吧 先暂缓 T1 T2
```

P-03-19 完整正文

```text
**T1、T2 继续**
```

P-03-20 完整正文（回应由 06 核验指定映射与版本、03 核对唯一候选和旧来源的方案）

```text
采用保守方案，继续 T1、T2
```

P-03-21 完整正文

```text
确认 进入最终验证
```

P-03-22 完整正文

```text
继续
```

P-03-23 完整正文

```text
距离提交 PR 还需要哪些东西
```

P-03-24 完整正文

```text
你说的验收

- 02 实际任务派发、06 治理事务及下游投影联调。
- 在线 API 采集和生产外键环境验证。

是还没有做吗
```

P-03-25 完整正文

```text
需要做吗
```

P-03-26 完整正文

```text
那你把 PR 前可以做的先做了
```

P-03-27 完整正文

```text
你帮我配置吧
```

P-03-28 完整正文（私人邮箱已脱敏）

```text
[申请邮箱已脱敏]
```

P-03-29 完整正文

```text
已点击并激活
```

## 4 AI 审查 vs 人工审查对比与 AI→人工修正案例（第三章③ / ⑤）

### 2026-12-22　P1、P2 自查与人工参与

首次独立库验证已完成入库和重放，但清理时仍有连接占用。核对无连接后清理该次测试库，再将测试改为显式关闭物理连接并复测。另发现当年与未来年份的项目公开条件不同，改为比较两批回执汇总与实际事件及复核记录，避免把本次的数量固定为长期预期。用户决定在本轮验证 OpenAlex 并完成邮件激活。这项人工操作只确认授权，未替代人工代码审查或正式验收。

### 2026-12-22　V3 证据核对

以 `4569686` 为核对版本，模块源码与 `42bd474` 一致。核对了任务包、分工表、提交、实际提示与测试断言。第 1 节将路由鉴权和 CSRF 的依据补正为 `scholar_tests.rs` 中的 HTTP 测试。H6 的问题是契约缺少独立的身份确认标志，现按 P-03-06 的原答复记录确认条件。

本次再次运行第 1 节的两种覆盖率命令。默认 119 项通过、122 项忽略，行覆盖率 41.46%。完整测试 241 项通过，耗时 140.78 秒，行覆盖率 6615/7021（94.22%）。复核 19 行规范映射和 64 个 Rust 文件，五类 AI 应用均有具体实现或测试依据。严格 Clippy 与 `make check-all` 通过，438 个本地链接均有效。模块测试与项目正式验收分开记录，AC06、AC08、AC09、AC21、AC22 仍为 `not_executed`。

**AI 审查**覆盖契约、列宽、写表权限与异常分支，并用测试复现风险。**人工决定**涉及兼容范围、身份确认方式和治理边界的决策。以下六组由人工选择处理方式，Codex 实施并复测。现有记录未提供独立人工代码审查发现的额外问题，无法统计 AI 漏检率。

| 任务与人工答复 | AI 发现的问题及依据 | 人工决定与落地 | 本次复测 |
| --- | --- | --- | --- |
| H2，P-03-02 | `ScholarSpec` 允许 300 字符，库内作者键仅容纳 240 字符 | [输入处理](../../../../backend/crates/share-mod-etl/src/scholar_input.rs)按字符取前 240 个，幂等摘要保留原值 | 2 项。字符边界正确，截断后同键冲突返回 409，已有映射保持不变 |
| H6、H8，P-03-06 | DI10 要求管理员确认身份，契约只有两层证据，缺少独立确认标志 | [学者写入](../../../../backend/crates/share-mod-etl/src/scholar_store.rs)接受任一层的公开机构页面及理由，两层均校验来源版本 | [3 项](../../../../backend/crates/share-mod-etl/src/scholar_tests.rs)。两层可分别支持发布，过期来源返回 409，撤权后无法重放 |
| B1，P-03-09 | 固定归档与新输入所需的六字段格式不完全一致 | [信封解析](../../../../backend/crates/share-mod-etl/src/envelope.rs)只对指定归档保留历史兼容逻辑 | [2 项](../../../../backend/crates/share-mod-etl/src/envelope_tests.rs)。487 条均可读取，65 条缺网址，新输入缺字段仍拒绝 |
| B6，P-03-12 | 来源键允许 500 字符，数据库上限 320，外部版本没有独立列 | [来源处理](../../../../backend/crates/share-mod-etl/src/source.rs)对长键及保留前缀键计算带命名空间的摘要，私有对象保留全键和外部版本，库内按内容递增 | [键与信封 2 项](../../../../backend/crates/share-mod-etl/src/source_tests.rs)、[版本回滚 1 项](../../../../backend/crates/share-mod-etl/src/source_store_tests.rs)。500 字符往返一致，仅外部版本变化不新增内容版本 |
| B7、B8，P-03-14、15 | DI13 要求逐字段追溯，人工决定由 06 写入。长刊名和长机构名可能超列宽 | [成果入库](../../../../backend/crates/share-mod-etl/src/ingest.rs)以 `source_worker` 审计自动选值，保留人工决定。完整刊名写入类型详情，超长机构名保留原文并送复核 | [3 项](../../../../backend/crates/share-mod-etl/src/ingest_tests.rs)。500 字刊名可读，300 字机构名不推断关联，人工标题受保护，审计不含标题或 DOI 正文 |
| T1，P-03-20 | 冻结接口没有指定映射 ID，多条批准映射可能指向同一主题 | 06 负责核验指定映射和版本。[03 写入器](../../../../backend/crates/share-mod-etl/src/reclassify.rs)只处理唯一有效且旧来源匹配的候选 | [3 项](../../../../backend/crates/share-mod-etl/src/reclassify_tests.rs)。歧义返回 409 且不改数据，人工决定受保护，重放不重复写入 |

在 `backend/` 运行以下命令。上述 16 项与 [T2 的两项自查回归](../../../../backend/crates/share-mod-etl/src/lineage_details_tests.rs)合计 18 项通过、0 项失败、0 项忽略，另有 223 项未选中。T2 验证去重后拆分能复原明细公开 ID 和来源，保留事实或来源版本变化时拒绝恢复。

```bash
cargo test -p share-mod-etl -- --include-ignored \
  author_key_is_truncated author_mapping_requires either_evidence_list \
  rejects_stale_missing http_authorization_precedes archived_rows_keep \
  strict_input_requires_all roundtrips_500_character source_keys_are_stable \
  versions_preserve_metadata audit_is_redacted overlong_affiliation \
  manual_title_is_frozen refuses_ambiguous_retired manual_decisions_skip \
  reclassifies_only_matching split_after_merging_duplicate split_rejects_changed_retained
```

### 实施期间的自查与修正

- **T1、T2 自查与修正。** 旧映射缺批准时间时初版仍然允许重分类，补齐有效期检查后拒绝。机构确认状态混合时，初版会将待复核证据一同确认，改为冲突回滚。两条相同专利或资助来源合并再拆分，初版只剩一条明细。补充脱敏去重映射后能恢复各自的公开 ID、来源和事实，三项连续治理反例均已通过。

- **B11、B12 自查与修正。** API 适配器保留空题名供隔离，内部信封却提前拒绝，导致整页无法入批。先用 OpenAlex 与 NSF 合成记录复现错误，再将内部适配与外部上传分开校验。回归确认空题名可作为无效论文或项目往返私有信封，上传仍拒绝该行。另将固定归档的两次读取合并，直接解析已校验摘要的字节。人工仅确认继续本阶段，尚无新增人工代码审查或签核。

- **B9、B10 自查与修正。** 初版仅按锁定时读到的截止时间判断能否提交。测试在写入进度时让租约立即过期，复现应拒绝的批次仍能提交。增加写入后的任务行复查，验证返回 409 且整批回滚。另以对象版本 41、不同执行版本复现审计遗漏，修正为读取交接前后的实际版本和固定原因。两项反例均已回归通过。本阶段未收到新的人工评审结论，未作人工签核。

- **B7、B8 人工决定及修正。** AI 核对发现 06 独占人工决定写入，且来源刊名、机构名的合法长度超过冗余列或关系表上限。人工确认自动选值须标为 `source_worker`，明确长刊名和机构名的保存方式。测试验证自动审计不含标题和 DOI 正文、人工刊名与题名独立受保护、300 字机构名留在私有信封且没有推断机构。人工确认仅限上述处理规则，尚无人工代码签核。
- **跨版本反例。** AI 初版将较低精度的异年观测与旧日期组合，还可能把分次收到的项目起止日期逆序保存、把已知项目状态改为未知。反例测试复现后，前两种情况改为保留旧版并送复核，缺失状态保留原值。作者处理另补测待审成果转公开时重查拒绝映射。
- **B5、B6 人工决定及修正。** AI 核对发现内部来源键上限 500 字符，库内仅 320 字符，且来源外部版本缺少同名列。人工确认采用带命名空间的摘要映射并保留原始信封。测试验证 500 个汉字的键和外部版本可往返，验证同前缀长键、伪装成映射结果的外部键、真实和模拟来源互不覆盖。此次确认限于映射方案，尚未完成人工代码签核。
- **重放反例。** 首次内部重放测试接受了两个同名 `source` 字段，导致后值覆盖前值。复用 JSONL 的唯一字段检查后，重复键、身份不符和被篡改的内容摘要均被拒绝。

- **B3、B4 自查与修正。** 首版项目清洗将一条含空 `program` 的 NSF 记录判为无效。对照该来源的 `fundProgramName` 后调整读取顺序，归档 40 条及两页对比均通过。另用反例发现财年可接受前导正号、日期别名冲突未复核，已收紧校验。本阶段未收到新的人工审查结论，未宣称人工签核。

- **归档兼容决定**。AI 检查发现严格套用统一信封会拒绝全部 487 条历史记录。人工批准保留稳定来源键、缺失网址及原始属性。已在固定归档入口执行，单独测试缺字段的新输入仍被拒绝。该确认不代表整模块人工签核。

- **H8 路由回归。** 路由测试发现损坏的 JSON 收到 422。按 DI17 单独处理语法错误，复测返回 400。
- **H6 来源校验。** 旧版来源仍能按公开 ID 命中，补查同来源同键的更新记录后，任一层引用过期版本均返回 409。管理员对页面归属的核验仍需人工完成。

## 2026-12-24 · Plan B v3 M0

论文入库曾将可信来源的 ORCID 标为已验证，多机构署名又会因单一机构外键为空而丢失已确认的机构编号。本次变更涉及 DI08、DI10、DI32 和 AC09。

- `paper.rs` 统一 ORCID 格式。`contributor.rs` 按数据范围检查标识占用，只复用姓名相容、未被排除的候选或已发布学者。署名保留来源、未验证标记和全部已确认机构编号。
- `source.rs` 和 `worker_store.rs` 读取采集器信封及普通 JSONL。`backfill-s3-signals` 合并两端的署名证据。单人多标识、多人共用标识和已有占用均跳过学者回填。机构关系根据已确认署名重建，同一学者在同一机构的同一成果只计一次。
- 限定检查覆盖 ETL 全目标 Clippy、论文清洗和署名单元测试。19 项通过，10 项依赖 PostgreSQL 的测试跳过。尚未连接 PostgreSQL、S3 或 OpenSearch 验证回填和撤销，AC09 保持 `not_executed`。

## 2026-12-25 · 批量入库与投递

多作者论文曾逐条查询机构、分类和学者映射，并为每个事件分别写入两个消费队列。此次调整涉及 DI04、DI06、DI08、DI10、AC06 和 AC08。

- 四类成果共用 `batch.rs` 的回执重放与提交检查。`worker.rs` 最多并发归档 16 条记录，按输入顺序交给入库流程。`batch_context.rs` 只在批次内共享来源信息、已确认机构和任务开始时生效的分类映射。
- `ingest.rs` 在记录保存点内完成弱匹配和关系写入。`contributor_identities.rs` 按署名顺序处理来源键、ORCID 和排除记录。已公开学者新增署名时仍推进版本，同一学者在同一篇论文中出现多次时按顺序投递版本。
- `batch_events.rs` 逐次核对成果版本、学者版本和认领状态，再由 `share-storage` 在一条 SQL 中写入事件与消费队列。批次结束后统一唤醒涉及的成果，再写回执。
- 单元测试覆盖归档并发与顺序、重复事件合并、映射冲突和版本顺序。PostgreSQL 回滚与重放、RustFS 归档及两组吞吐基准待主机验证，AC06、AC08 保持 `not_executed`。

## 2026-12-26 · 标题术语与回填（DI08、DI22、AC08）

专利、项目和获奖记录常缺少关键词。`details.rs` 调用 `keyword_extract.rs`，先按最长匹配提取专业术语，再从标题中提取技术短语。中文论文只在来源关键词为空时补提。标题只有资助类别或奖励等级时允许空结果。单元测试使用 487 条归档和海淀获奖目录中的题名。

在宿主机应用迁移 0020 后，从 `backend/` 运行 `cargo run -p share-mod-etl --bin backfill-keywords -- --dry-run`，查看每类首批样本的预计覆盖率和前 40 个词。正式回填使用 `--rebuild-stats` 替换 `--dry-run`，默认按每批 2000 条补齐专利、项目、获奖记录的空关键词，并展示各类前 25 个词。`--force` 会重算已有关键词。统计重建后还需从 PostgreSQL 刷新 OpenSearch 成果文档，核对热词下钻结果。实际覆盖率和回填吞吐量待宿主机验证。

## 2026-12-24 至 2026-12-26 基线 3.0 演进与实测收口（DI33 / ADR09 / ADR13）

- **真实演进提交（`main`）**：
  - **AI 自主可逆消歧治理引擎 v4/v5（Plan B v3）**：`75dee5a`、`57066ef`、`6cf65b7`、`95c28a2`、`fe88bec`、`002658e`、`9630ff5`、`645737b`、`8302248`、`0ceb2c0`、`011d241`、`f6861cf`、`21d9daf`、`56fad09`、`e3d6e40`、`1c5cc20`、`317c797`、`cc8fa49`、`3150add`、`d57249e`、`212be54`。完成迁移 `0005`–`0009`（16 张治理与合著支撑表）、90s 脏桶租约与 `SIGTERM` 优雅释租、`etl_pool(8)` + `ai_pool(32)` 双连接池、Layer 0 零 Token 规则快路径、前缀缓存 `N-choose-1` Prompt、亚分精度日预算护栏、429 冷却保次数、污染 ORCID 自动回退、中英双语确认汉字名优先提升、事务级一键 `undo` 及门户疑似成果建议。
  - **多源适配与吞吐优化**：`5b223af`（OpenAlex Awards / The Lens Patents / AI 获奖公告抽取）、`33fb4fe`（16 路并发 S3 归档与批量预加载）、`c13932e`（AI 治理总览 SWR 缓存）、`fdae130`（`keyword_extract.rs` 缺词标题术语受控补提）。
- **新增纳管 HTTP 路由（OpenAPI 3.0.0）**：在原有 `create_scholar`、AI 候选/抽取与 3 条只读历史查询（`GET /admin/ai/runs*`）基础上，纳管 9 条 AI 治理 v5 核心接口（`GET /admin/ai/governance/overview`、`PUT /admin/ai/governance/policy`、`POST /admin/ai/governance/sweep`、`GET /admin/ai/governance/cases`、`POST /admin/ai/governance/cases/{case_id}/decide`、`GET /admin/ai/governance/decisions`、`POST /admin/ai/governance/decisions/{decision_id}/undo`、`GET /portal/suggested-contributions`、`POST /portal/suggested-contributions/{case_id}/respond`），清退已移除的 3 条旧 AI 批跑写路由。
- **4 个模块 CLI 二进制**：`batch-disambiguate`、`backfill-s3-signals`、`governance-eval`（40-block 只读离线评测）、`backfill-keywords`。
- **2026-12-26 隔离库实测结果（`05-real-test-and-coverage.txt` / `05b-per-crate-coverage.txt`）**：
  - `cargo test --workspace` 中 `share-mod-etl` 默认测试 **216 passed / 0 failed / 141 ignored**（141 项依赖独立库/重型 LLM 或外部夹具的测试默认 `#[ignore]`）。
  - `cargo llvm-cov` 默认测试全 crate 行覆盖率 **38.99%**（8,942 / 22,933 行，因 `ai/*` 大量新增代码及 141 项 DB 测试未在默认集执行）；但核心解析/清洗模块默认行覆盖率极高：`normalize.rs` **100.00%**、`paper.rs` **98.47%**、`worker_pdf.rs` **98.11%**、`scholar_input.rs` **97.83%**、`project.rs` **96.98%**、`registration.rs` **95.06%**、`nsf.rs` **93.62%**、`patent.rs` **92.17%**、`source.rs` **89.83%**。
  - `share-collector --once` 隔离库冒烟通过（退出码 0）。

## 2026-12-26 · 学者中文名全栈规范化、免费三源自动富化与专利合著解锁（DI08 / DI10 / DI33）

- **背景与四处缺口关闭**：针对线上纯中文名学者占比偏低与 4 处核心缺口，本轮在不引入任何收费 API、不让 LLM 凭拼音臆造汉字的前提下，完成从入库到后台常驻增量富化的全栈闭环（迁移 [`0021_scholar_name_enrichment.sql`](../../../../infra/postgres/migrations/0021_scholar_name_enrichment.sql) 扩展 `governance_decisions.decision_kind` 纳入 `'enrich_name'` 并新增断点表 `scholar_external_enrich_state`）。
- **核心改动**：
  - **姓名规范化与入库清洗**（[`name_key.rs`](../../../../backend/crates/share-mod-etl/src/ai/name_key.rs)、[`contributor_identities.rs`](../../../../backend/crates/share-mod-etl/src/contributor_identities.rs)、[`apply.rs`](../../../../backend/crates/share-mod-etl/src/ai/apply.rs)）：引入纯 Rust `zhconv 0.4` 做繁简统一；补齐单字汉字姓氏判序修复倒序带空格汉字（`大博 关`→`关大博`）、双语混排缩写提取（`X. C. 小聪 Ai 艾`→`艾小聪`）、连字符双字名护栏与单连续汉字块防误轮转；`parse_name` 统一折叠 `lv`/`lyu`→`lu`、`nv`→`nu` 同时保留简体汉字 `names_hard_conflict`；新学者入库与 AI 关联/合并同步自动提升简体中文主名并保留干净别名。
  - **专利跨语种 1-hop 合著证据解锁**（[`identity_engine.rs`](../../../../backend/crates/share-mod-etl/src/ai/identity_engine.rs)、[`runner.rs`](../../../../backend/crates/share-mod-etl/src/ai/runner.rs)）：在待判署名侧记录 `ai_confirmed`（`status='confirmed' AND decision_source='ai'`），严格只与候选学者可信合作网（`source`/`human`/`scholar_self`）求交，双层规则：`ai_confirmed >= 2 && sim >= 0.45`（按单条署名独立满足）触发 0-LLM 自动归属，`ai_confirmed == 1` 透传 `linked_coauthors` 给 LLM 并选择性失效 `llm_sig`。
  - **存量回填、专利重入队与免费三源自动富化**（[`han_backfill.rs`](../../../../backend/crates/share-mod-etl/src/ai/han_backfill.rs)、[`external_enrich.rs`](../../../../backend/crates/share-mod-etl/src/ai/external_enrich.rs)、[`batch.rs`](../../../../backend/crates/share-mod-etl/src/ai/batch.rs)、[`share-collector/src/main.rs`](../../../../backend/apps/share-collector/src/main.rs)）：新增 `batch-disambiguate --backfill-han-names`、`--requeue-patent-cases`、`--enrich-external-names`（OpenAlex `/authors` + Wikidata SPARQL + ORCID `/person`，含缩写展开全名、409 停用归类、160ms 限速与 429 熔断退避）；并将 `run_external_name_enrichment_tick` 接入 `share-collector` 常驻低频协程（`s.id DESC` 新入库学者优先、`pg_try_advisory_lock` 防重入、`SIGTERM` 优雅停机，`--once` 隔离冒烟零外网访问）。
- **多模型协同与验证**：主控（Neon）编排 Codex CLI（`gpt-6.3-astra`）实现 `name_key`/`contributor_identities`/`apply`/`identity_engine`/`runner` 及独立只读复核，并行子智能体（Carbon / Helium）完成搜索拼音、撤销、回填/三源富化与前端双语展示。本机验证：`cargo clippy --workspace --all-targets -- -D warnings` 0 告警，`share-mod-etl` 默认单元测试 **241 passed / 0 failed**，`share-collector` **1 passed / 0 failed**，迁移 `0021` 2 次幂等通过。线上实测（`share.ubaa.top`）：已提交可撤销 `enrich_name` 决策 **16,246 条**（OpenAlex 9,154 + 存量回填 3,589 + ORCID 628 中文提升与 2,631 缩写展开 + Wikidata 244），全库纯中文名学者增至 **42,552 人**（海淀五校 `>=10` 篇核心学者纯中文名占比达 **55.79%**），专利重入队 **4,167 个脏桶**，常驻自动增量协程实测首轮完成 406 人扫描并正确触发 429 熔断冷却；线上 `ai_governance_policy.auto_enabled` 尊重管理员 23:31 手动暂停未强行改动。
