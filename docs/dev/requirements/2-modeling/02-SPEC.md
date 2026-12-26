# 学术成果分享平台核心模块开发规范

版本 3.0，2026 年 12 月 26 日（2.2 版为 2026 年 12 月 1 日，2.1 版为 2026 年 11 月 17 日，2.0 版为 2026 年 10 月 24 日）。本规范保留 `SP01`—`SP05` 一级编号与核心确定性算法连续性，并将其全量同步至已上线生产系统 `https://share.ubaa.top` 的 **Baseline 3.0 / Architecture 2.0 / OpenAPI 3.0.0 / Schema v2.20（69 张物理表、138 项逻辑操作、71 项 AC）**。当前共同业务细则见[系统设计输入](../../design-input/00-设计输入与阅读顺序.md)，历次规则替换依据见[覆盖与决策记录](../../design-input/07-覆盖与决策记录.md)。

本规范把 [SRS 3.0](01-SRS.md) 转化为后端各业务模块 crate 与前端工作区的精确实现与校验契约，覆盖 `SP01` 采集清洗与增量、`SP02` 成果去重与可逆作者消歧、`SP03` 检索与排序、`SP04` 认领审核与双轨权限、`SP05` 多维统计与多尺度合作网络。

## 1 共同契约

所有外部 HTTP 接口接收强类型 JSON 结构（Rust 结构体统一标注 `#[serde(deny_unknown_fields)]`，OpenAPI `additionalProperties: false`），拒绝未知字段、非法枚举、越界数值和缺失必填项。对外实体标识统一采用小写 `public_id uuid`，与数据库内部 `bigint` 主键严格隔离。结构化日志记录 `request_id`、规则/策略版本、操作者或任务 UUID 及结果状态，严禁打印明文密码、API Key、Cookie、一次性令牌或身份证明材料正文。时间内部统一按 UTC ISO 8601 存储与比较，前端按 `Asia/Shanghai` 展示。

可变业务实体维护从 `1` 递增的 `version`，更新请求校验 `expected_version`（不匹配返回 `409 VERSION_CONFLICT`）。产生持久业务副作用的写操作采用 24 小时作用域 `Idempotency-Key`（同键同规范载荷返回首次已提交响应，同键不同载荷返回 `409 IDEMPOTENCY_KEY_REUSED`，并发在途同键返回 `409 OPERATION_IN_PROGRESS`）。OpenSearch 索引投影、分区统计重算、Team Atlas 星图预计算和外部邮件投递通过同事务 Outbox 异步解耦；角色变更、账号禁用与门户解绑在服务端即时生效。

## 2 SP01 采集清洗与增量

对应 `FR02`、`FR03`、`FR05`、`FR14` 与 `AT02`、`AT03`、`AT05`、`AT14`（物理落地于 `share-mod-collection`、`share-mod-etl` 与 `share-collector`）。输入为 `SourceEnvelope`（含 `source`、`fetched_at`、原始 `payload`、私有桶批次引用、许可依据、`real`/`simulated` 标记及稳定 `source_record_key`），输出为 `NormalizedRecord` 或 `QuarantineRecord`（均携带 `source_ref`、`rule_version`、`quality_status` 与结构化原因）。

### 2.1 数据清洗与确定性标题术语受控补提规则

| 规则编号 | 规范化处理逻辑 | 缺失、冲突或异常时的确定性处理 |
| --- | --- | --- |
| C01 类型 | 按登记的数据源类型映射为 `paper` / `patent` / `project` / `award` 四类之一并保留原始来源类型标签 | 无法识别或属范围外（如个人荣誉奖、`reference-entry`）转入隔离并标记 `out_of_scope` |
| C02 题名 | 保留原始题名；规范题名执行 Unicode NFKC、去首尾空白与连续空白单空格折叠 | 规范化后题名为空则隔离（`field_missing`） |
| C03 年份 | 解析明确日期并记录精度（`day`/`month`/`year`）；统计年分别取论文发表年、专利已核实授权年、项目立项年、获奖年度 | 缺失置 `null`（严禁用 `01-01` 或公告年冒充）；非法日期或异常未来年份转待复核 |
| C04 DOI | 去首尾空白 → NFKC → 不区分大小写剥离 `https://doi.org/`、`http://doi.org/` 或 `doi:` 前缀 → 再去空白并转小写 | 校验 `10.` 后至少 4 位注册机构数字加 `/` 及无空白非空后缀；不合规则保留原串备查，不作强主标识 |
| C05 人名 | 保留原始显示名与署名顺序，构建 6 类规范姓名键；同一学者经多源确认映射同时具备拼音名与中文汉字名时，优先以已确认中文汉字名作主显示名 | 严禁仅凭单纯姓名相等直接认定为同一学者 |
| C06 机构 | 优先匹配来源可靠机构 ID（如 OpenAlex Institution ID）与预置 30 所高校中英文变体字典，仅记录成果发生时归属角色 | 无法确认字典映射时保留原始机构文本且 `organization_id=null`，严禁用学者当前单位回填历史成果 |
| C07 领域 | 平台主题按 `topic-v1`（含预置 OpenAlex 26 个一级学科 `OA-11`—`OA-36` 及细分节点）经 `approved` 映射落库；教育部 2022 参照体系独立维护 | 无生效映射时归入明确未分类集合（`topic_id=null`），不按名称字面跨体系混同 |
| C08 来源 | 保存来源 URL、外部稳定键、取得时间、私有桶批次引用、`payload_hash`（UTF-8 按键排序 JSON SHA-256）、使用依据与 `data_scope` | 缺少可追溯来源或使用依据一律隔离；模拟数据记录生成器版本与批次标识 |
| C09 文本 | 纯文本存储摘要、简介与理由，限制 Unicode 码点长度，前端渲染统一 HTML 转义 | 严禁在服务端或浏览器执行来源载荷中的 HTML、脚本或外部链接 |
| C10 关键词 | **来源优先（`kw-v1`）+ 缺词成果固定专业术语词典受控补提（`kw-v2`，2026-12-26 基线 3.0 修订）**：① 来源已提供非空关键词数组时，一律优先采用来源原词并执行 NFKC、大小写与空白折叠、去空去重（`kw-v1`）；② 当来源未提供关键词时，仅对**专利、科研项目、获奖**三类成果及**题名含中文字符的论文**启用固定跨学科专业术语词典（`keyword_extract.rs`，≥350 个多学科专业术语 + 37 个大小写及小数点边界敏感缩写如 `5G`/`6G`/`AI`/`GAN`/`GaN`/`LED`/`RISC-V`，采用 Aho-Corasick 左起最长匹配，命中不足 2 项时辅以受控中文技术短语词缀剥离并剔除行政与专利泛词，单成果最多补提 5 项，支持 `backfill-keywords` CLI 批量回填，记 `kw-v2`） | 纯英文缺词论文不从题名抽取，保持空数组；严禁将平台学科分类标签复制冒充关键词；严禁调用大语言模型脱离题名原文自由发散或幻觉生成关键词 |

四类成果唯一主标识：论文采用校验通过的规范 DOI（无 DOI 时仅在同源稳定 Work ID 下幂等更新）；专利采用“局别 + 规范申请号”（公开号与文献种类存入 `patent_publication_versions` 子表，仅具备已核实授权事件与授权日的专利可发布计入专利成果，缺申请号线索保留待关联）；科研项目采用“资助机构 + 批准号”（多年连续拨款存入 `project_annual_fundings` 子表，不虚增项目数）；获奖采用“奖项体系 + 年度 + 奖种 + 必要等级 + 官方/局部项目标识”（仅 `release_status` 为正式授奖的项目奖计入获奖成果）。

教育部 2022 学科目录代码中 `0812`、`0835` 为一级学科，`0854` 为专业学位类别，以字符串保留前导零并区分层级枚举。同一来源稳定键下 `payload_hash` 相同判定为 `duplicate`；哈希变化进入版本更新并严格遵守 `DI13` 字段级人工保护规则。

### 2.2 采集任务状态、规模预估与故障恢复

采集任务状态机固定为 `待执行`、`运行中`、`重试`、`成功`、`失败`、`已停止`。管理员创建 API 任务前可通过 `lookup_collection_entities` 与 `estimate_collection_scope` 预估命中总规模并持久化至 `collection_tasks.estimated_total`（离线导入任务继承 `import_previews.estimated_records`），支撑跨父子续跑任务的实时进度与 ETA 计算。

临时网络超时、5xx 或预算内 `429` 在 `retry_count < 3` 时转入 `重试`，按 `2/4/8` 秒指数退避加抖动（上游 `Retry-After` 更长时服从上游，单次上限 15 分钟）后重回 `运行中`，最多初次请求加 3 次重试。`401`/`403`、许可撤销、HTML 验证码/动态空壳页或 JSON/PDF 结构损坏直接转入 `失败`（严禁仅凭 HTTP 200 空壳标记成功）。管理员停止任务或 `share-collector` 收到 `SIGTERM` 时递增版本/释放租约，工作进程每批提交前重验任务状态与租约版本，阻断迟到写入；失败或已停止任务的续跑一律新建带 `parent_id` 的恢复任务从最后已提交游标继续。

### 2.3 幂等批次回执与同事务水位

每条已处理记录精确归入 `new`（新增）、`updated`（更新）、`duplicate`（重复）、`quarantined`（隔离）四类之一，四类计数之和恒等于已处理条数。`share-collector` 通过独立 `etl_pool(8)` 将单批规范实体、来源映射、`collection_batch_receipts`、计数、提交游标、Outbox 待发布事件及 `governance_dirty_buckets` 脏桶标记放入同一数据库事务原子提交；事务回滚则游标绝不推进。

### 2.4 规则样例

1. 题名 `"  Graph   Mining  "` 规范化为 `"Graph Mining"` 并保留原值；`" DOI:10.5555/EXAMPLE "` 规范化为 `"10.5555/example"`。
2. 无源关键词专利题名 `"一种分时顺序出光LED光源的多波长光度计"` 按 `kw-v2` 固定词典确定性提取 `["LED", "多波长光度计"]`；含小数 `"0.5G/L"` 不误命中 `"5G"`；纯行政套话 `"国家自然科学基金、面上项目、二等奖"` 提取结果为空数组 `[]`；无源关键词英文论文 `"A study of deep learning"` 保持空数组 `[]`。
3. 单批处理 10 条记录（新增 6、更新 1、重复 2、隔离 1），则已处理数为 10，隔离数 1 单列告警，绝不报告“成功入库发布 10 项成果”。

## 3 SP02 成果去重与可逆作者消歧

对应 `FR04`、`FR16` 与 `AT04`、`AT16`（物理落地于 `share-mod-etl` 与 `share-mod-governance`）。

### 3.1 成果去重判定

第一步核对成果类型与可靠主标识：同类型且可靠主标识相同、核心元数据无实质冲突时归并来源映射并更新补充空缺字段；同主标识但规范题名或类型冲突时转入 `ReviewCase`；双方持有不同可靠主标识时不自动合并。专利先定位申请实体再挂载公开版本；奖项严格校验体系、年度、奖种、等级命名空间。

第二步处理无强主标识记录：按同类型、同年份与规范题名前缀分块，提取字符二元组（Bigram）计算 Jaccard 相似度 $J = |A \cap B| / |A \cup B|$；仅当 $J \ge 0.90$、年份一致且至少共享一名已确认学者时生成高优先级复核候选（`possible_duplicate`），不静默自动吞并无主标识成果。

### 3.2 分层可逆作者消歧体系（`sp02-v3` / AI Governance v4/v5）

**2026-12-26 基线 3.0 升级（现行权威规则，对应 `DI33` 与 `ADR09`）：** 针对多源大规模真实学术数据中普遍存在的跨源署名缺失作者 ID、中英拼音混写、同名学者共现及外部源个别污染 ORCID 问题，作者消歧升级为“**Layer 0 零成本确定性规则快路径 + 语义向量/大语言模型 `N-choose-1` 受控判定 + 门户学者自决 + 全可逆决策账本**”四层协同架构：

1. **候选召回与传统特征评分基线**：维护 `scholar_name_keys` 六类规范姓名键（`exact`、`sorted_latin`、`pinyin`、`alias`、`canonical`、`initial`）与 `scholar_org_memberships` 机构成员索引。多维特征线性组合分 $S = 0.40N + 0.25A + 0.20C + 0.15T$（其中 $N$ 为规范姓名匹配指示，$A$ 为同期机构集合 Jaccard，$C$ 为确认共同作者集合 Jaccard，$T$ 为研究领域集合 Jaccard；缺失证据计 `0` 不重分配权重，仅同名 $S=0.40$ 绝不自动合并）继续作为候选排序与无模型环境下的优先级基准。
2. **Layer 0 零 Token 规则快路径与污染 ORCID 防护**：`share-collector` 使用独立 `ai_pool(32)` 抢占 `governance_dirty_buckets` 的 90 秒有限租约（收到 `SIGTERM` 主动释租）。在单机构块内，对唯一无冲突来源作者 ID 或经校验未被跨姓名簇污染的唯一可靠 ORCID 直接零 Token 完成确定性归并（`decided_by_kind='rule'`）；若检测到同一 ORCID 出现在完全不相容的多个独立姓名簇中，自动判定为外部源污染 ORCID 并剥离降级为普通线索；对同机构同名、共同作者高度重叠但分别携带不同 ORCID 记录的候选学者对，不再机械一刀切永久排斥，而是送入深层证据研判。
3. **语义向量与 LLM `N-choose-1` 受控判定及亚分预算护栏**：对 Layer 0 未消解的未决署名微簇（`contribution_micro_cluster`）与候选学者对（`scholar_pair`）建立 `governance_cases`（`unassessed` / `awaiting_evidence` / `needs_human_review` / `resolved`）。引擎按内容哈希懒加载成果与学者代表作语义向量（`semantic_embeddings`）计算余弦相似度，结合共同作者交集、机构、年份与样本题名组装前缀缓存友好的 `N-choose-1` 提示词。仅当全局策略 `ai_governance_policy.auto_enabled=true`、当日累计成本（`ai_usage_daily.cost_nano_cny`，以 $10^{-8}$ 元亚分精度计量）与 Token 未超预算上限、目标学者满足 `DI14` 无门户绑定冲突守卫，且模型输出置信度分别达到 `auto_link_min_confidence` 或 `auto_merge_min_confidence` 时，方可自动落库（`decided_by_kind='ai'`）；证据单薄置为 `awaiting_evidence`，灰区或高冲突置为 `needs_human_review` 交管理员裁决；预算触顶或未配置模型密钥时自动熔断外部调用，仅运行 Layer 0 规则。
4. **学者本人自决与事务级一键无损撤销（`undo_decision_tx`）**：匹配至已认领门户的微簇建议可在科研人员工作台由学者本人一键确认或拒绝（`decided_by_kind='scholar_self'`）。所有四类主体产出的归并/关联/排斥决定均同事务写入 `governance_decisions`、`governance_decision_effects`（保存完整 `before_snapshot` / `after_snapshot` 与版本号）及 `contribution_history`（归档消解前的原始署名行）。管理员可随时调用 `undo_ai_governance_decision`：事务内若检测到受影响实体存在后置冲突修改则返回 `409 UNDO_CONFLICT`，否则原子恢复被吸收学者、来源映射、原始署名与统计搜索同步事件，并按 `add_exclusion=true` 写入 `disambiguation_exclusions` 阻止再次自动归并。离线策略质量通过 `governance-eval` CLI 在只读快照上持续评测。

### 3.3 显式合并与拆分守卫

管理员显式执行的成果/学者/机构合并与拆分保留全部来源记录映射与字段级人工保护：合并建立被吸收实体 `merged` 状态与 `replacement_id` 永久指向；拆分按完整不重叠分组重建新实体并初始化新拆分学者门户为未认领（`unclaimed`），严禁删除唯一原始来源证据或扩散既有门户编辑权。

## 4 SP03 检索与排序

对应 `FR06`、`FR07`、`FR08` 与 `AT06`、`AT07`、`AT08`（物理落地于 `share-mod-search`，依托 OpenSearch 2.18 双分片瘦身索引 `share_works_v2` / `share_scholars_v2` 及别名）。

### 4.1 查询语义与多维过滤

`SearchQuery.mode` 必填（`achievement` 或 `scholar`），`q` 最长 200 字符，执行 NFKC、大小写折叠与空白标准化；切词前优先按 `C04` 识别完整规范 DOI。除精确 DOI 或完整规范题名直接命中外，常规多词查询要求所有去重词项均在题名、关键词、作者显示名或发表渠道中命中（允许跨字段组合命中）。

过滤严格先于评分排序：不同维度取交集（`AND`），同一维度多值取并集（`OR`）；未知年份不命中任何数值年份区间，父级学科自动包含全部后代子学科并去重。空查询进入浏览模式，成果按统计年降序（`NULLS LAST`）、小写 UUID 升序排列。

### 4.2 确定性分级与字段加权 BM25 排序

成果相关性排序先按命中等级分层：精确规范 DOI 命中为 **等级 3**，完整规范题名全等为 **等级 2**，其余满足全部词项命中的记录为 **等级 1**。等级 1 内部采用 OpenSearch 字段加权 BM25 评分（字段权重 `title^5`、`keywords^3`、`author_names^2`、`venue^1`），利用逆文档频率（IDF）区分高信息量专业术语与通用词；同分决胜键固定为 `statistical_year DESC NULLS LAST, public_id ASC`（时间排序模式为 `statistical_year DESC NULLS LAST, score DESC, public_id ASC`）。不引入外部引用次数加权，避免跨学科与新近发表偏差。

### 4.3 滚动 PIT 快照分页与逐页权威可见性核对

`page_size` 默认 20，上限 50。分页采用 OpenSearch Point-in-Time（配合 `SHARE_SEARCH_PIT_CACHE_SECS` 滚动 PIT 池高并发复用）加 `search_after` 签名游标，快照有效期 10 分钟（损坏游标 `400`、参数变更携旧游标 `409`、超时过期 `410`）。

每次向客户端返回检索结果页、学者代表作或门户成果页前，服务端统一向 PostgreSQL 权威库批量核对本页实体的当前 `publication_status`：已被下架（`hidden`）的对象当场剔除且不跨页补位，响应标注 `visibility_adjusted=true` 与 `removed_in_page` 计数，确保 60 秒异步投影窗口内零下架泄露且不连坐作废全站正常快照（`DI21`）。详情接口对 `hidden` 对象统一返回不含内部信息的通用 `404`。

### 4.4 学者检索

学者模式仅匹配公开姓名、已确认别名和可靠 ORCID：完整可靠 ORCID 精确命中为 **等级 4**，规范显示名全等为 **等级 3**，完整别名全等为 **等级 2**，单一姓名或别名内全部词项命中为 **等级 1**；同级按学者小写 UUID 升序。附加的机构、年份、领域或成果类型筛选在学者已确认（`confirmed`）关联的已发布成果集合上联合求交（机构严格取该成果发生时的署名机构，界面标明“成果署名机构”）。不同学者 UUID 始终独立分行返回。

## 5 SP04 认领审核与双轨权限

对应 `FR01`、`FR09`、`FR10`、`FR11`、`FR15`、`FR16` 及 `AT01`、`AT09`、`AT10`、`AT11`、`AT15`、`AT16`（物理落地于 `share-mod-auth`、`share-mod-claim`、`share-mod-governance` 与 `share-mod-ops`）。认领与争议 12 条规范路由契约见[认领认证接口与规模验收](04-认领认证接口与规模验收.md)。

注册创建 `pending` 账号，经 30 分钟一次性激活令牌验证后转为 `active`；同账号最多 5 个并发服务端 Cookie 会话（空闲 30 分钟 / 绝对 12 小时过期），非只读请求强制核验内存态回传的 `X-CSRF-Token`。**管理员角色治理采用双轨机制（`DI01`）**：首任管理员引导与应急恢复通过 `set-admin-role` CLI 执行，日常多管理员协作通过后台 `POST /api/v1/admin/accounts/{account_id}/role`（`set_account_role`）执行；双轨共享 `lock_admin_guard` 数据库串行守卫，强制拦截自我角色修改（防自降权）与剥夺/禁用末位有效管理员，变更提交同事务吊销目标账号全部活动会话并追加审计。

### 5.1 三渠道控制权验证与非自审人工决定

1. **机构邮箱验证码挑战**：域名经 IDNA 规范化后精确匹配 `organization_email_domains` 已登记有效域名（子域须单独登记，不作后缀模糊放行）；发送 6 位随机验证码，5 分钟有效、最多 5 次错误尝试、重发间隔 $\ge 60$ 秒（每账号 5 次/小时、每 IP 20 次/小时），数据库仅存绑定账号、申请与 `evidence_version` 的 HMAC 摘要，验证成功一次性消费。
2. **ORCID 官方授权码换码**：使用 `/authenticate` scope 跳转官方授权页，`state` 至少 128 位随机熵、10 分钟有效并存摘要绑定发起账号与 `evidence_version`；回调先以短事务原子 CAS 抢占 `unused -> exchanging`，**在数据库事务外**请求 `/oauth/token` 换取认证 `orcid`，返回后重验申请未撤回且版本未变再以短事务落盘控制摘要与 `consumed` 状态（严禁跨外部 HTTP 持有数据库锁，换码超时不盲目重放同一 `code`）。
3. **管理员公开渠道替代核实**：无上述渠道时由非本人管理员通过 `record_manual_proof` 登记公开核实方式、来源 URL、24 小时内的 `checked_at` 与备注，服务端写入 `verifier_id`。

三种渠道均只生成 7 天有效的 `ControlProof`，绝不自动批准门户归属；首次认领必须由非申请人管理员核对公开学术关联材料（含多门户认领的 `multi_portal_reason`）后显式调用 `decide_claim` 裁决。

### 5.2 认领状态机与双版本守卫

`claim_status`（`已提交` / `验证中` / `待补充` / `待审核` / `已通过` / `已驳回` / `已撤回`）与 `control_status`（`unverified` / `verified` / `expired` / `failed` / `manual_verified`）独立存储。控制证明 7 天倒计时不因排队待审而暂停，`claim_maintenance` 周期协程与读取/批准实时守卫一致将证明过期的 `待审核` 申请退回 `待补充`（置 `expired`）。任何关联材料或控制渠道补正同事务使 `evidence_version + 1`、`version + 1`、清除旧证明并重置 `unverified`。

| 当前状态 | 触发事件与前置守卫 | 目标状态 | 同事务原子动作与边界 |
| --- | --- | --- | --- |
| 已提交 | 申请人发起邮箱挑战或 ORCID 验证 | 验证中 | `version + 1`，绑定当前 `evidence_version` |
| 已提交 / 验证中 / 待补充 | 管理员完成人工控制核实且材料齐全、双版本匹配 | 待审核 | 写入 7 天 `manual_verified` 证明，`version + 1` |
| 验证中 | 邮箱或 ORCID 验证成功且当前版本材料齐全 | 待审核 | 写入 7 天 `verified` 证明摘要，不自动批准归属 |
| 验证中 | 验证失败、材料缺项或挑战失效 | 待补充 | 明确缺项原因与重验入口 |
| 待补充 / 待审核 | 申请人提交补正材料且 `expected_version` 匹配 | 验证中 | `version + 1`、`evidence_version + 1`、`control_status=unverified`，废止旧证明 |
| 已提交 / 验证中 / 待审核 | 管理员要求补充材料，或待审核证明满 7 天到期 | 待补充 | 到期置 `control_status=expired`，记录理由 |
| 待审核 | 非申请人管理员批准，证明未过期、双版本匹配且门户无 `active` 绑定 | 已通过 | 唯一 `active` 绑定、审批决定、审计与通知 Outbox 单事务提交 |
| 已提交 / 验证中 / 待补充 / 待审核 | 非申请人管理员明确驳回并填写理由 | 已驳回 | 保存驳回理由与审计，进入终态 |
| 待审核 | 批准事务发现门户已被另一并发批准占用 | 待审核 | 返回 `409 PORTAL_ALREADY_CLAIMED`，记冲突标记与失败尝试审计，不自动驳回 |
| 任一未决状态 | 申请人本人撤回且版本匹配 | 已撤回 | 与审批竞争时先提交事务生效，迟到回调全部作废 |

### 5.3 并发绑定保护、归属争议、主动解绑与隐私隐藏

单门户 `active` 绑定由数据库部分唯一索引硬兜底；100 路并发批准同一未绑定门户严格保证 1 路 `200` 成功建绑、99 路 `409` 留待审核且完整记录 100 条尝试审计。已绑定门户的异议通过 `OwnershipDispute` 裁决（`dismiss` 或 `revoke`），所有者本人退出通过 `release_binding`（记 `released`），本人不愿公开门户通过 `PrivacyRequest(hide_portal)`（学者转 `hidden`、绑定转 `revoked` 记 `privacy_hidden`）；所有绑定撤销均不篡改历史 `已通过` 认领单，也不把编辑权直接转授任何第三方。

## 6 SP05 多维统计与多尺度合作网络

对应 `FR12`、`FR13` 与 `AT12`、`AT13`（物理落地于 `share-mod-stats` 与前端 `StatsView.vue`、`HomePortalSection.vue`、`CoauthorView.vue`）。

### 6.1 分区预聚合计数、双模首页概览与多维关键词趋势洞察

统计投影基于 8 张 PostgreSQL 预聚合汇总表（`stat_summary_meta`、`stat_yearly_totals`、`stat_org_yearly`、`stat_topic_yearly`、`stat_keyword_yearly`、`stat_keyword_org_yearly`、`stat_keyword_topic_yearly`、`stat_keyword_dimension_totals`）运行：普通入库事件按 `STATS_COALESCE_MS`（默认 30 秒）窗口合并分区增量刷新，下架紧缩事件（`priority=1`）立即抢占刷新并在就绪前对受影响读请求返回 `503 VIEW_REBUILDING`，就绪版本配合进程内版本化无锁 `Bytes` 缓存提供高吞吐响应。

1. **机构全计数排名与学科并集分布（`get_statistics`）**：机构按 `DI22` 类型绑定角色（专利区分默认 `rightsholder` 与可选 `applicant`）执行全计数，多机构成果各确认机构计 `1`、全站按成果 UUID 去重计 `1`，并列采用 `1, 1, 3` 竞赛名次并固定 Top-N（`1..=50`）；学科父节点对全部后代关联成果去重求并集，不同分类体系严格分开统计。
2. **双模式发现首页聚合概览（`get_public_home_overview`，`DI35`）**：在 `real` 公开范围内单请求聚合全库四类成果/学者/学科/机构/团队总量、Top-8 一级学科占比、Top-8 机构榜、Top-8 上升前沿热词、6 位活跃代表学者、6 项跨类近期成果与 Team Atlas 星图摘要，缓存强绑定最高优先级下架可见性换代号，实现下架零延迟换代。
3. **多维清洗关键词趋势洞察（`get_keyword_insights`，`DI35`）**：融合 `kw-v1` 来源原词与 `kw-v2` 固定术语词典受控补提词，按单成果类型、可选年份区间、学科集合与机构集合（自动递归汇聚已合并历史机构）查询；经 `keyword_hygiene` 剔除停用噪声词并归并同义词形变体，输出主词 `keyword`、规范标签 `display_label`、等价检索词组 `query_terms`、`[start..=end]` 连续补零年度序列 `series`、同比增速 `yoy_growth` 及五态趋势标签 `trend_tag`（`emerging`/`surging`/`rising`/`steady`/`cooling`）；`growth` 排序采用平滑比 `(latest + 5) / (prev + 5)` 与动态最小样本门槛 `clamp(total / 1500, 3, 80)`；覆盖率分母严格取自包含无词成果的 `stat_keyword_dimension_totals`。

### 6.2 多尺度合作网络：团队聚合超图（Team Atlas）与确定性最短路径

论文合著网络仅以已发布论文的 `confirmed` 学者为节点、同篇论文共同署名为无向边、筛选范围内不同合著论文篇数为边权（超百人巨型合著论文通过 `coauthor_large_paper_authors` 隔离保护）。平台按“宏观星图—中观团队/个人子图—微观路径与论文证据”三级多尺度架构实现（`DI23`、`DI34`、`ADR10`）：

1. **宏观团队聚合超图（`get_collaboration_teams`）**：`team_atlas_worker` 周期离线预计算全库及大校多粒度星图存入 `coauthor_team_atlas`（直读标记 `source="atlas"`），自定义年份/学科切片走服务端实时快速聚类与二维大陆布局（标记 `source="realtime"`），支持 `coarse` / `standard` / `fine` 三档粒度、`max_teams`（`1..=3500`）与 `q` 检索补齐，返回团队超级节点、最大生成森林（MSF）骨干边 + Top-K 强跨团边与规模分桶直方图；前端由 Graphology WebWorker 离线程布局与 Sigma.js v3 WebGL 画布渲染。
2. **中观下钻与个人局部图（`get_collaboration_team_detail`、`get_scholar_collaboration`、`get_collaboration_overview`）**：支持按团队 ID 下钻最多 200 名内部学者子图（标注领衔学者 `is_leader` 与跨团桥梁 `bridge_teams`），或以任一学者为中心获取不受全图规模门槛阻断的 1.5 跳诱导子图。
3. **微观确定性最短路径与边证据核验（`get_shortest_path` / `find_collaboration_path`、`find_direct_collaboration_path`、`get_collaboration_team_edge_evidence`、`get_edge_evidence`）**：全局过滤子图在 `<= 5,000` 节点、`<= 200,000` 边边界内（超限返回 `422 RANGE_TOO_LARGE`）执行按学者小写 UUID 升序遍历的无权 BFS 最短路径计算（单次画布最多展示 200 节点，路径超 200 节点时置 `graph_omitted=true` 返回完整节点序列）；侧栏实时寻路另支持 `max_hops`（`1..=6`）的轻量直连多跳查询 `path-direct`。跨团边与学者边的论文证据分页读取在每次返回前均向权威库核对 `published` 状态，即时剔除已下架论文。

### 6.3 规则样例

论文 P1 确认作者 A、B，论文 P2 确认作者 B、C，均已发布且满足过滤，则 A—B、B—C 边权各为 1，A 到 C 最短路径确定为 `A -> B -> C`（2 跳）；P1 新增第二条重复来源记录不累加边权；若 P2 被管理员下架转 `hidden`，边证据核对与视图重建立即移除 B—C 边，再次查询 A 到 C 返回 `found=false`。

## 7 开发验证、覆盖率与工程纪律

所有模块修改须同步通过 `cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`validate_design_input.py`、`check_repo_integrity.py` 及前端 `openapi-typescript` 零漂移类型检查与构建。外部论文题名、公开网页文本和上传文件内容一律视作不可信数据，绝不能改变系统权限或提示词安全指令。

覆盖率报告与验收记录严格遵循实事求是原则：如实记录核心清洗、检索排序、团队聚类与关键词洞察算法文件的 `llvm-cov` 高覆盖率实测值及全工作区整体覆盖率，区分已完成自动化回归验证的模块场景、线上 `https://share.ubaa.top` 9.3 万条真实数据运行实证，以及待独立 `16 vCPU / 32 GB` 基准环境执行的 100 万条 CR02 数据集 30 分钟稳态压测归档包（详见[规模验收规范](04-认领认证接口与规模验收.md)第 5—8 节）。

## 8 现行设计输入优先适用索引

`SP01` 多源准入、26 学科与 30 高校字典、四层数据集、`kw-v2` 标题术语补提、离线预览与 `estimated_total` 任务进度按 `DI05`—`DI09`、`DI31` 执行；`SP02` 字段级人工保护、合并拆分与 AI 自主可逆消歧账本按 `DI10`、`DI13`—`DI15`、`DI33` 执行；`SP03` 输入边界、加权 BM25、滚动 PIT 快照与逐页权威可见性核对按 `DI11`、`DI20`—`DI21` 执行；`SP04` 双轨管理员角色治理、Cookie+CSRF、24h 幂等、认领三渠道双版本、个人信息异议、主动解绑与异步通知死信按 `DI01`—`DI04`、`DI12`、`DI17`—`DI19`、`DI32` 执行；`SP05` 机构角色排名、团队超图 Team Atlas、双模首页概览与多维关键词趋势洞察按 `DI22`—`DI23`、`DI34`—`DI35` 执行；生产混合部署、停 worker 幂等增量迁移与后台周期自洁按 `DI24`—`DI29`、`DI36` 执行。

完整机器契约见 [operations.json](../../design-input/contracts/operations.json)、[fields.json](../../design-input/contracts/fields.json)、[responses.json](../../design-input/contracts/responses.json) 与统一接口定义 [openapi.json](../../contracts/openapi.json)。
