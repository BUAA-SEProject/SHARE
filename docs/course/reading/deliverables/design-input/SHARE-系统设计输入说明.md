# SHARE-系统设计输入说明

归档阅读版。原件内容按实际顺序提取，历史表述保留；当前项目规则见[文档入口](<../../../../README.md>)。

[原始文件](<../../../deliverables/design-input/SHARE-系统设计输入说明.docx>)

SHARE 系统设计输入

版本 3.0，2026 年 12 月 26 日（2.2 版为 2026 年 12 月 1 日，2.1 版为 2026 年 11 月 17 日，2.0 版为 2026 年 10 月 24 日；本轮面向已上线生产系统 https://share.ubaa.top 完成全量基线收敛，原地消除三处旧业务禁令冲突并新增 DI33—DI36，详见替换条款表）。本文与本目录的规则、数据字典、结构化契约及验收场景共同构成 Baseline 3.0 统一设计输入，与 Architecture 2.0（ADR01—ADR13）、OpenAPI 3.0.0（OpenAPI 3.1.0 规范，138 项逻辑操作 = 135 项 HTTP 接口 + 3 项 internal_only 操作）及 Schema v2.20（0001—0020 共 20 份 SQL 迁移、69 张物理基表）严格对齐。

1 三个阶段与现行基线的关系

需求调研说明用户要完成哪些任务、数据能从哪里取得，以及证据能够支持哪些判断。需求建模把任务转化为角色、用例、规则和状态。需求分析进一步解释业务对象及对象之间的协作。系统架构与工程实现根据这些结果落地模块、持久化模式、接口契约与生产部署方案。

前期材料保留 FR01—FR16、BR01—BR10、UC01—UC12、SP01—SP05、AT01—AT16 及 NFR01—NFR10 一级编号连续性。设计输入规则统一采用 DI01—DI36（共 36 条），具体可执行验收场景统一采用 AC01—AC71（共 71 项），不重排历史一级编号。本目录明确外部可观察行为边界，SRS 说明需求范围和验收目标，SPEC 规定核心清洗、消歧、检索、认领和统计计算规则。发现历史阶段快照与现行系统表述差异时，一律按覆盖与决策记录第 7 节替换条款表定位现行优先适用条款，不用“自行理解”解决。

2 当前文件

| 阅读顺序 | 文件 | 设计与维护时需要得到的答案 |
| --- | --- | --- |
| 1 | 业务范围与账号权限 | 哪些功能必须实现、谁可操作、身份如何建立与失效、双轨管理员角色治理（DI01—DI04）。 |
| 2 | 数据字典与来源接入 | 69 张物理表对应的逻辑实体、多源供给（OpenAlex / Awards / The Lens / 公开文件）、26 学科与 30 高校字典、四层数据集与缺词术语受控补提（DI05—DI09）。 |
| 3 | 发布与治理规则 | 补录、纠错、合并、拆分、下架如何改变数据与权限；个人信息异议与主动解绑（DI32）；AI 自主可逆消歧治理与门户疑似成果建议（DI33）。 |
| 4 | 交互与业务操作 | 双模式公开发现首页、4 大管理工作台、3-Tab AI 治理台、138 项逻辑操作与 8 个模块 CLI、幂等与通知审计（DI16—DI19）。 |
| 5 | 检索统计与合作网络 | 加权 BM25 排序、滚动 PIT 快照、逐页可见性核对、统计口径、团队聚合超图星图（DI34）与双模首页概览及多维关键词趋势洞察（DI35）。 |
| 6 | 运行与验收 | 配置降级、容量性能、备份恢复、健康探针，以及生产混合部署、停 worker 幂等增量迁移、压测套件与周期自洁（DI24—DI29、DI36）。 |
| 7 | 结构化数据与操作载荷 | 请求与响应的严格 JSON Schema、分支守卫、AI 治理与多尺度合作图谱载荷约定（DI30—DI31）。 |
| 8 | 覆盖与决策记录 | 16 项功能需求与 10 项非功能需求追踪、历轮评审决定，以及 2026-12-26 基线 3.0 替换条款表。 |
| 9 | 实现路线图 | 10 个规范业务模块的职责边界、核心事务不变量、已落地五波次演进记录与测试验证边界。 |
| 10 | 需求审查与关闭条件 | 已关闭材料与实现事项清单、代码落地核验状态，以及百万稳态压测归档与外部生产凭据边界。 |

机器可检查契约位于同目录结构化文件：operations.json、fields.json、responses.json、states.json、payload-schemas.json 与 acceptance.json，并经自动化脚本派生统一接口契约 openapi.json 与模块路由映射 operation-routing.json。

3 范围与完成判据

平台现行基线已完整覆盖多源采集、清洗、确定性标题术语受控补提、分层规则与 AI 自主可逆消歧、多体系分类映射、双模式公开发现与分面检索、四类成果详情、学者门户认领与审核治理、多维统计与热词趋势洞察、多尺度合作团队超图与最短路径证据解释、个人信息异议以及全链路审计。成果商业交易、收费全文下载、专利权转让、站内私信社交、个性化推荐信息流、未经验证的未来热点预测和复杂网络中心度打分不进入本期范围。

关键词处理严格区分“来源明确提供优先 + 无源关键词成果基于固定专业术语词典的确定性标题受控补提（kw-v2）”与“禁止大语言模型脱离题名原文自由幻觉生成关键词”。本期标志性创新与工程深化能力包括：① 多尺度合作网络（离线/实时团队聚合超图 Team Atlas + Sigma.js v3 WebGL 渲染 + 最短路径与跨团论文证据三级下钻）；② AI 自主可逆消歧治理体系（v4/v5，Layer 0 零成本快路径 + 向量/LLM 判定 + 亚分日预算护栏 + 门户疑似成果建议 + 事务级 undo）；③ 双模式发现首页概览与多维关键词趋势洞察。

外部第三方 API Key（OpenAlex、The Lens、大模型与向量网关）、SMTP 发信服务和 ORCID 官方客户端凭据属于运行环境条件。文档与代码严格规定配置注入方式、缺失时的优雅降级行为（通过 /api/v1/capabilities 与 /api/v1/health 显式暴露）以及隔离验证路径。

4 数据规模证据与协作责任

初始数据源选型依据10 月 24 日实际测试（487 条多源原始记录，含待关联与隔离线索）。现行系统按四层数据集管理并严格区分 data_scope：487 条内置真实归档种子集、1 万条课程演示闭环集、线上生产站 https://share.ubaa.top 实载的约 9.3 万条高校多源真实学术成果集，以及 100 万条 CR02 容量压测基准集。

项目协作坚持双模型独立评审与人工终审责任制：第 1 组使用 GPT，第 2 组使用 DeepSeek；模型负责方案起草、规范比对与独立复核，人工团队负责代码核对、阈值校准、架构取舍与生产验证。文档校验、Schema 正反例和局部压测不冒充未执行的正式归档验收。

业务范围与账号权限

DI01 角色与责任

访客可以查看已公开的成果、双模式发现首页、学者门户、多维统计、关键词趋势洞察和合作网络（含团队超图与合作路径），并可按 DI32 免登录提交或凭一次性撤回令牌撤回个人信息异议。注册并完成邮箱激活后的科研人员可以提交本人门户认领申请、发起已绑定门户的归属争议以及查阅站内通知。科研人员取得有效门户绑定（OwnershipBinding.status = active）后，可以立即修改本人公开简介、展示领域与代表成果排序，确认或拒绝门户疑似成果归属建议（DI33），提交待审成果补录与信息更正，或主动解除本人绑定（DI32）。管理员负责数据源、采集与导入任务、统一审批、AI 消歧策略与案件裁决、学科分类与机构主数据治理、账号状态与角色治理、邮件死信重发及审计日志查询。管理员公开读取能力与访客相同；管理员身份不自动获得任意学者门户的本人编辑权限。

管理员不能审核自己的认领、补录或更正，不能处理涉及自己的绑定争议或个人信息异议。涉及人员包括申请人、异议发起人、当前绑定所有者和争议发起人。没有符合回避条件的其他有效管理员时，条目保持待审核，后台明确提示需要另一名管理员处理，严禁系统自动通过。演示环境与生产环境（https://share.ubaa.top）均至少配置两名独立有效管理员账号。

普通注册接口严禁自授管理员角色（新注册账号一律为普通科研人员角色）。管理员角色治理采用“命令行首任引导/应急恢复 + 后台管理接口日常治理”双轨机制（2026-12-26 基线 3.0 更新，替代早期仅限命令行的单轨限制）：

1. 内部命令行引导与应急恢复：部署维护者通过模块 01-auth-sessions 的受限 CLI set-admin-role（对应契约 internal_only 操作 set_admin_role）授予或收回管理员角色，必须显式指定已存在目标账号 UUID、操作者身份标识、目标角色、变更理由与幂等键。

2. 后台用户管理接口治理：已登录的有效管理员可通过用户管理工作台调用 POST /api/v1/admin/accounts/{account_id}/role（set_account_role）授予或收回其他有效账号的管理员角色，请求必须携带 expected_version、理由、X-CSRF-Token 与 Idempotency-Key。

3. 统一安全守卫与会话吊销：双轨操作共享数据库串行守卫（lock_admin_guard）——严禁管理员修改自身角色（防自降权），严禁收回或禁用系统中最后一名 active 状态的管理员（末位有效管理员保护，违者返回 409 并记录失败审计），严禁无实际角色变化的重复写操作（NO_ROLE_CHANGE）。角色变更一旦提交成功，同事务递增账号 version、立即撤销目标账号全部活动会话，并写入不可篡改审计记录（AC34、AC62）。

DI02 注册与登录

注册输入用户名、密码、邮箱与可选显示名。用户名为 3—32 位 ASCII 字母、数字或下划线，首位为字母，忽略大小写判断唯一。邮箱最长 254 字符，去首尾空白，域名小写及 IDNA 规范化，整个地址按大小写不敏感判断唯一；不删除点号或加号后缀。显示名另存，允许中文，长度 1—80 字符（未提供时默认取用户名）。

密码允许 12—128 个 Unicode 字符，不去首尾空格、不自动截断，禁止与用户名相同。应用仅保存专用密码哈希，严禁保存或日志打印明文密码。

注册创建 pending 账号并发送一次性邮箱激活链接。链接有效 30 分钟，服务端只存令牌摘要。激活后账号变为 active。未激活账号不能登录，页面提供重发激活邮件入口；用户名和邮箱暂留 24 小时，到期且没有有效会话或业务关联对象时，由后台周期自洁协程（housekeeping_worker）或内部维护命令 expire-pending-accounts（契约 internal_only 操作 expire_pending_accounts）清理 pending 账号、释放用户名与邮箱并失效旧激活令牌。注册和重发每 IP 每小时最多 20 次、每邮箱每小时最多 5 次，重发至少间隔 60 秒。SMTP 未配置或维护模式开启时，注册返回 503 CHANNEL_UNAVAILABLE，不创建半完成账号。此规则替代 AT01 中“注册后直接登录”的早期简写。

登录统一以用户名和密码进行，成功建立 PostgreSQL 服务端会话。密码错误、账号不存在均返回相同提示“账号或密码错误”；未激活和已禁用账号在密码核验成功后给出对应状态提示。账号连续 5 次密码错误暂停该账号登录 15 分钟，每 IP 每分钟最多 20 次登录请求。成功登录清除失败计数，计数持久化存储并在服务重启后继续有效。

会话空闲 30 分钟或绝对存活 12 小时后失效；同一账号最多保持 5 个并发有效会话，第 6 个成功登录时自动撤销最早建立的会话。退出登录（logout）只撤销当前会话。修改密码、完成密码重置、变更账号角色和禁用账号均在同事务内撤销目标账号全部活动会话。每次敏感读写操作均实时核查数据库当前账号状态与角色权限，不信任前端或过期的会话缓存角色。

浏览器会话凭据通过 HttpOnly 同源 Cookie 承载，不进入 URL 或可被前端脚本持久读取的 localStorage；前端将服务端响应头 X-CSRF-Token 仅保存在模块内存变量中，并在所有非 GET/HEAD/OPTIONS 写请求中回传校验。

DI03 密码重置与账号禁用

忘记密码提交邮箱后统一返回“若账号可恢复，将发送邮件”，不公开邮箱是否已注册。已激活（active）账号可取得 15 分钟内一次有效的重置链接；同邮箱发送频率限制与激活邮件相同。重置确认成功后同事务撤销该账号所有旧令牌和全部会话，账号 UUID 身份及既有学者门户绑定保持不变。disabled 禁用账号不能通过密码重置自动恢复，必须先由管理员解除禁用。

管理员通过后台用户管理接口 POST /api/v1/admin/accounts/{account_id}/status（set_account_status）禁用或恢复账号时，必须提交目标账号 expected_version、目标状态和理由。严禁禁用自己或系统中最后一名有效管理员（与 DI01 角色收回共享同一串行守卫）。禁用立即阻止登录、废止现有会话并阻断门户编辑及补录送审，但保留已发布的公开成果、学者门户和历史申请记录。原 active 门户绑定暂时保留，公开与管理界面提示维护者账号已停用；其他申请人可通过 OwnershipDispute 归属争议流程申请撤销该绑定，不因原维护者账号停用而自动获得门户权限。管理员将该账号恢复为 active 后，用户重新登录即可恢复使用仍处于 active 状态的门户绑定。

本期不提供账号物理删除（到期无关联 pending 账号自动清理除外）、用户名变更或绑定邮箱更换。管理员角色调整遵循 DI01 的命令行引导与后台接口双轨机制，账号状态启停通过后台完成。注册激活邮箱仅证明账号联系邮箱可用，不代替门户认领所需的已核验机构邮箱域名挑战或 ORCID 控制权证明。

DI04 权限判断与防止信息泄露

读取公开对象前必须检查 publication_status 与 data_scope 相容性。私有认领申请、补录单、更正单、个人信息异议详情和站内通知只允许提交者本人及具备审核职责且满足回避条件的管理员读取。对无权读取的私有对象或已下架（hidden）的公开对象统一返回不含内部标题与原因的通用 404，防止通过状态码差异枚举对象是否存在。已登录但缺少对应管理员或门户所有者角色功能权限时返回 403。未登录发起受保护请求返回 401。

门户所有者执行门户编辑（edit_portal）、疑似成果确认/拒绝（respond_suggested_contribution）、主动解绑（release_binding）或发起补录时，服务端每次请求均须同时验证：当前账号 active、目标学者门户未下架、对应 OwnershipBinding 为 active 且绑定账号与会话账号严格一致；绑定被撤销后任何旧会话均立即失去编辑权限。管理员读取审核材料或作出裁决前先执行利益冲突回避检查。

机构邮箱域名字典（organization_email_domains）只能由管理员根据公开官方依据登记与核验。界面展示“机构邮箱已验证”仅代表申请人通过了该机构登记域名的邮箱挑战，不能推导或宣称为平台已接入高校统一身份认证（SSO）。人工替代控制核实（record_manual_proof）只记录核实渠道、公开联系依据 URL、核实时间与当前管理员身份；系统严禁接收、存储或回显身份证件、私人通信截图或生物识别照片。

结构化字段约束与补充守卫见 DI30—DI31。

数据字典与来源接入

DI05 共用字段约定

平台对外实体标识统一使用服务端生成的不可复用小写 UUID（数据库物理层采用内部 bigint 主键关联与对外唯一 public_id uuid 分离设计，外部接口一律只暴露小写 public_id）。外部数据源标识始终作为字符串独立保存，不与平台 UUID 混用。时间戳统一使用带时区的 ISO 8601 格式，存储与比较采用 UTC，前端界面按 Asia/Shanghai 展示。仅有年份的来源记录保存 year 与 precision=year，不伪造月日（不用 01-01 冒充未知月日）。日期比较不得直接使用未规范化的字符串字典序。

可修改业务对象具有从 1 开始递增的整数 version，每次成功改变业务状态或内容时加 1；24 小时内同幂等键同载荷重复重放、只读查询和无实质变化的提交不递增版本。写请求缺少必需版本返回 422，版本不匹配返回 409 VERSION_CONFLICT。所有外部 HTTP JSON 请求结构体一律启用严格未知字段拒绝（Rust #[serde(deny_unknown_fields)] / OpenAPI additionalProperties: false），用户提交的未声明字段直接返回 422，严禁静默忽略或自动落盘为扩展属性。自由说明文字按纯文本保存并在展示层转义，不执行嵌入的 HTML 或脚本。

字符串长度按 Unicode 码点计数：题名 1..=500、姓名 1..=200、公开简介 0..=2000、审批与治理理由 1..=1000、单个关键词 1..=100 且每项成果最多 50 个关键词、公开来源 URL 最长 2048。未单独声明上限的 ID 数组最多 100 项，校验通过后去重排序。空字符串不得代替未知日期、未知 DOI 或未知申请号；公开响应中缺失标量统一返回 null，缺失集合统一返回空数组 []。

DI06 业务实体与物理模式映射（Schema v2.20 / 69 张基表）

数据库物理模式基线为 Schema v2.20（infra/postgres/migrations/0001—0020，共 20 份 SQL 迁移、69 张物理基表、247 个索引）。其中 0001_initial_schema.sql 为不可重复执行的冻结初始 45 张核心基表 DDL，0002—0020 为可重放的幂等增量迁移，构建可逆 AI 消歧账本、采集规模预估、离线合作团队超图星图、多维关键词预聚合以及 Wave 0—3 高并发性能索引与自洁结构。下表给出全部核心逻辑实体及其对应的物理基表与业务约束：

| 逻辑实体（对应物理表） | 必要字段与可空信息 | 关系和业务限制 |
| --- | --- | --- |
| Account（accounts、sessions、auth_tokens） | public_id、用户名、规范小写用户名、显示名、规范邮箱、is_admin、状态、版本、创建时间；密码哈希与一次性令牌摘要受限保存 | 科研人员或管理员；pending/active/disabled；邮箱与用户名大小写不敏感唯一；同账号最多 5 个并发有效会话。 |
| Scholar（scholars、scholar_source_mappings、scholar_name_keys、scholar_org_memberships） | public_id、显示姓名、别名数组、orcid（按 data_scope 局部唯一）、公开简介、展示主题与排序、发布状态、data_scope、版本 | candidate/published/hidden/merged/rejected；维护 6 类姓名检索与消歧键（exact/sorted_latin/pinyin/alias/canonical/initial）及来源作者映射 origin_scholar_id。 |
| Achievement（achievements、achievement_field_owners） | public_id、type、规范与原始题名、统计年及日期精度、渠道/摘要/关键词数组、发布状态、data_scope（real/simulated）、版本、时间戳 | type 固定为 paper/patent/project/award 四类互斥；pending_review/published/hidden/merged/split/rejected；至少关联一条可追溯 SourceRecord。 |
| Paper / Patent / Project / Award（achievements.type_details、patent_publication_versions、project_annual_fundings） | 论文 article/conference-paper/preprint 与可空 DOI；专利局别、申请号、专利类型与授权事件及多公开版本子表；项目资助方、批准号、起止期与年度资助子表；获奖体系、年度、奖种、等级、官方/局部标识与发布状态 | 预印本不自动与同名期刊论文合并；专利缺申请号只存 SourceRecord，多公开版本不虚增专利成果数；项目年度资助不虚增项目数；仅正式授奖且项目型奖项计入获奖统计。 |
| Contribution（contributions、contribution_history） | 成果 ID、角色、原始署名、规范姓名键 canonical_name_key、来源作者键、署名顺序、学者 ID 可空、署名时机构 ID 可空、confirmed/unresolved/rejected、decision_source（source/human/ai/scholar_self）、版本 | 每条归属单一成果；未确认人员仅展示原始署名，不计入学者的门户成果或合作边；合并消解前的原始署名行完整归档至 contribution_history 供无损撤销。 |
| Organization & AchievementOrganization（organizations、organization_source_mappings、organization_relations、organization_email_domains、achievement_organizations） | public_id、规范名、别名、国家/地区、来源机构映射、上下级关系、已核验学术邮箱域名、合并指向 merged_into_id、版本 | 同名不盲目自动合并；成果机构角色与成果类型严格绑定，只记录成果发生时的来源机构依据，严禁用学者当前单位反推历史成果机构。 |
| Topic & Classification（topics、classification_mappings、achievement_classifications、reclassification_tasks） | public_id、system、system_version、字符串 code（保留前导零）、名称、层级、父节点、active、映射审批状态与重分类任务进度 | 同体系同版本 code 唯一且父关系无环；只用 approved 映射产出公开分类，未映射项归入明确未分类集合；存量重分类由异步任务受控执行。 |
| DataSource & Import（data_sources、stored_import_files、import_previews） | public_id、source_code、取得方式、允许类型、入口与允许主机清单、使用依据、credential_ref 凭据引用、访问预算、映射版本、计划、enabled/disabled/blocked | 新建来源默认 disabled，仅保存密钥环境变量引用；离线上传文件保存 SHA-256 与私有桶引用，预览绑定上传人、文件哈希与映射版本且 30 分钟单次消费有效。 |
| CollectionTask & SourceRecord（collection_tasks、collection_batch_receipts、source_records） | 任务源 ID、父任务 ID、范围、批大小、状态、游标、estimated_total（预估总规模，迁移 0010）、四类处理计数、隔离原因聚合、辅助实体计数、租约版本；来源记录稳定键、payload_hash、原始桶引用、quality_status | 任务状态固定为 待执行/运行中/重试/成功/失败/已停止；estimated_total 支撑跨续跑任务的进度百分比与 ETA 估算；每批回执同事务防重。 |
| Claim & Ownership（claim_applications、claim_email_challenges、orcid_oauth_states、control_proofs、ownership_bindings、ownership_disputes） | 申请人、目标学者、claim_status（7 态）、control_status（5 态）、version、evidence_version、关联材料、multi_portal_reason；7 天控制证明摘要；唯一 active 绑定与 revoked 原因（dispute/released/privacy_hidden）；争议工单 | 同账号同学者最多一份未决认领；每门户最多一个 active 绑定；控制挑战与 OAuth state 仅存摘要；撤销绑定不回写历史已通过申请，也不直接转移门户所有权。 |
| Submission / Correction / FieldDecision / ReviewCase / PrivacyRequest（submissions、corrections、field_decisions、review_cases、privacy_requests） | 补录与更正单（6 态）、字段级人工/来源裁决（FieldDecision）、人工复核工单（S1/S2/S3 与结构化提案/决定载荷）、个人信息异议单（hide_portal/correct_profile/other 及匿名撤回令牌摘要） | 字段级人工值只保护对应字段；PrivacyRequest 支持免登提交、回避审核与决定 30 天后正文最小化清理。 |
| AI Governance Ledger（governance_dirty_buckets、governance_cases、governance_case_members、governance_decisions、governance_decision_effects、disambiguation_exclusions、ai_governance_policy、ai_usage_daily、ai_governance_runs、ai_governance_items、semantic_embeddings） | 脏桶（机构+姓名键、分层优先级、90s 租约、重试与错误信息）；消歧案件（微簇/学者对、4 态）；可逆决策流水与变更前后快照；排斥对；全局策略与 cost_nano_cny 亚分日账单；系统运行批次与语义向量缓存 | 共 11 张治理专表（迁移 0005—0009），支撑 rule/ai/human/scholar_self 四类决策溯源、日预算护栏及一键事务级 undo（详见 DI33）。 |
| Coauthor & Team Atlas（coauthor_edge_evidences、coauthor_large_paper_authors、coauthor_team_atlas、coauthor_teams、coauthor_team_members） | 合著论文边证据、超百人大型论文作者隔离索引、离线团队超图星图快照（atlas_key、graph_version、visibility_ver、total_teams、total_edges、JSONB 载荷）、团队卡片与成员核心度 | 共 5 张合著与超图专表（迁移 0004、0005、0012、0016、0020），支撑毫秒级星图直读、实时三档聚类与三级证据下钻（详见 DI34）。 |
| Stat Summaries（stat_summary_meta、stat_yearly_totals、stat_org_yearly、stat_topic_yearly、stat_keyword_yearly、stat_keyword_org_yearly、stat_keyword_topic_yearly、stat_keyword_dimension_totals） | 统计分代元数据与重建状态、年度总量、机构年度分类计数、学科年度计数、全局/按机构/按学科关键词年度频次，以及含无词成果的独立维度覆盖率分母 | 共 8 张预聚合统计表（迁移 0001、0015、0020），支撑分区增量重建、下架抢占刷新、双模式首页概览与多维热词趋势洞察（详见 DI35）。 |
| Outbox / Audit / Idempotency / Notification（outbox_events、outbox_consumer_deliveries、notifications、notification_delivery_attempts、idempotency_records、audit_logs） | 同事务事件总线（含 priority=1 可见性紧缩高优队列）与多消费者投递状态、站内通知与 5 次退避邮件投递尝试（含 dead 死信）、24 小时幂等键记录、不可变操作审计日志 | 构成跨进程最终一致性、死信可观测重发与全写操作防重放底座。 |

人员贡献角色枚举：论文 author；专利 inventor、individual_applicant、individual_rightsholder；项目 principal_investigator、participant；获奖 recipient。成果机构角色枚举：论文 affiliation；专利 applicant、rightsholder；项目 host、implementer；获奖 completing_organization。资助机构（funder）和颁奖机构（issuer）保存为独立属性，除非另有明确依托或完成关系证据，不参与成果所属机构排名计数。

DI07 已选来源、预置字典与四层数据集体系

前期 10 个候选源实测见完整记录。在此基础上，Baseline 3.0 将早期候选验证源与生产主力多源供给整合如下，所有来源配置、映射版本和原始载荷哈希均随任务持久保留，遇认证失效或结构变化一律停留在明确失败/待复核状态，严禁静默替换来源：

1. 现行生产主力数据源（bootstrap_haidian.sh 与线上生产站启用）

| source_code | 来源名称与取得方式 | 覆盖类型与字段映射 | 访问预算与运行约束 |
| --- | --- | --- | --- |
| openalex | OpenAlex 学术论文库（API：https://api.openalex.org/works） | paper：Work ID、规范 DOI、authorships 作者 ID 与 ORCID、发表时署名机构（OpenAlex Institution ID）、primary_topic/field 自动映射至 26 个一级学科、源 keywords[] | 凭据引用 env:OPENALEX_API_KEY；默认预算 60 次/分、10,000 次/日；支持按机构/学科/年份范围通过 estimate_collection_scope 预估规模并写入 estimated_total。 |
| openalex_awards | OpenAlex 科研项目库（API：https://api.openalex.org/awards） | project：资助机构、批准号（项目唯一键）、项目题名、负责人与参与学者、依托机构及立项年份/资助金额 | 凭据引用 env:OPENALEX_API_KEY；CC0 公开科研资助元数据，与论文共享作者/机构稳定映射体系。 |
| lens_patents | The Lens 专利数据库（API：https://api.lens.org/patent/search） | patent：专利局别、规范申请号、公开/授权文献版本序列（patent_publication_versions）、已核实授权日期、发明人与申请人/权利人机构变体映射 | 凭据引用 env:LENS_API_KEY；遵守学术非商业速率预算（默认 9 次/分、1,000 次/日）；缺授权事件或申请号的线索不计入已发布专利成果。 |
| haidian_public_files | 官方公开文件导入源（File：受控 JSONL / 文本型 PDF） | award、paper、patent、project：承载经管理员上传预览确认（upload_import_file → preview_import）的官方公开科技奖励公报与高校公开名录 | 必须逐文件完成 SHA-256 绑定预览与单次消费；配套管理台 AI 获奖公报结构化抽取辅助接口（POST /api/v1/admin/ai/extract-awards），AI 抽取结果仅生成待核对预览候选，必须经管理员确认后方可入队入库。 |

2. 前期验证与扩展适配器源

| 来源 | 身份与字段映射 | 接入定位与运行策略 |
| --- | --- | --- |
| Crossref / arXiv / Europe PMC | DOI 或 arXiv 去版本 entry ID、Europe PMC source+id；原始署名与发表/更新日期分别保存 | 已验证 API 适配器，默认 disabled，按需由管理员启用；arXiv 预印本保留独立成果实体。 |
| 大连化物所专利 / 南大与安工程项目 / 科技部与电子学会授奖目录 | 申请号+公开版本、NSFC+批准号、奖项体系+年度+奖种+等级+编号 | 已归档于 487 条真实种子包（real-seed-487-v1），验证多公开版本归并、合并单元格防混拆及个人奖 out_of_scope 隔离。 |
| 南京水科院缺申请号专利线索（64 条） | 仅保留原题名、公告号和页面定位 | 固定作为缺主标识隔离与待关联复核验收样本，不自动发布、不计入有效专利数。 |
| 美国 NSF Awards / NIH / Nobel | NSF 归 project；NIH 按 core_project_num 归项目并保留年度资助子表；Nobel 个人奖标记范围外 | NSF 用于真实连通种子扩展；Nobel 个人奖不进入项目型 award。 |

DBLP 在线检索 API、NSFC 门户验证码页、CNIPA 检索页、Sci-Hub 均不设为自动供数源；正式采集一律直连允许主机清单，不配置用于规避访问限制的代理。

3. 预置学科体系与高校机构字典规模

1. 26 个一级学科与分类字典：平台 topic-v1 除兼容早期计算机科学细分主题（软件工程、人工智能、网络与信息安全、数据管理）及教育部 2022 学科参照目录外，完整预置 OpenAlex 26 个一级学科（OA-11 农业与生物科学 至 OA-36 健康科学） 及其 approved 自动分类映射，确保全学科高校成果入库即获准确一级领域归属。

2. 30 所重点高校与科研机构主数据：预置北京航空航天大学、清华大学、北京大学、北京理工大学、北京邮电大学、中国科学院、中国科学院大学、浙江大学、上海交通大学、复旦大学、中国科学技术大学、哈尔滨工业大学、南京大学、北京师范大学、中国人民大学、西安交通大学、华中科技大学、西北工业大学、北京交通大学、中国农业大学、北京科技大学、北京工业大学、南开大学、天津大学、中山大学、武汉大学、鹏城实验室、东南大学、新加坡国立大学、南洋理工大学共 30 所机构的中英文规范名、别名数组、OpenAlex 机构 ID、The Lens 中英文机构名变体及核心高校已核验邮箱域名（如 buaa.edu.cn、tsinghua.edu.cn、pku.edu.cn、bit.edu.cn、bupt.edu.cn）。

4. 四层数据集管理口径（严格区分 data_scope）

1. 第 1 层：487 条真实归档种子集（real-seed-487-v1）：封装 10 月 24 日多源实测原始样本（含有效四类记录、64 条缺申请号隔离线索与 18 条范围外个人奖），用于清洗边界与隔离对账回归。

2. 第 2 层：1 万条课程演示闭环集（demo-supplement-10000-v1）：由 gen-dataset 与 enqueue-dataset 将真实连通种子与确定性模拟数据组合至 ≥10,000 条规范成果（显式标注 real / simulated），由 scripts/bootstrap_demo.sh 一键完成本地端到端闭环。

3. 第 3 层：约 9.3 万条真实多源生产数据集（https://share.ubaa.top）：线上生产环境通过上述四大主力源实际采集、清洗并经 AI 可逆消歧治理的高校真实四类学术成果（全部 data_scope='real'）；前端公开站默认锁定 data_scope='real'，确保公众检索、机构排名、热词洞察与团队超图 100% 反映真实学术数据。

4. 第 4 层：100 万条 CR02 容量压测基准集：由 cargo run -p share-mod-ops --bin gen-dataset -- --generate-cr02 独立确定性生成（论文 950,000、专利 30,000、项目 15,000、获奖 5,000，全部标记 simulated），配套 --generate-cr02-queries 冻结的 1,000 条查询集，专用于隔离性能与恢复验收。

DI08 来源字段、标题术语受控补提与缺失处理

无作者的合法来源论文仍可发布成果详情，作者显示未知，不生成虚构学者。仅有姓名字符串的原始署名初始保存为 unresolved；平台学者实体必须具备来源内稳定人员 ID、无污染可靠 ORCID、经 DI33 分层规则/AI 可逆消歧确认的多维证据，或管理员依据公开材料作出的独立确认。当同一学者经多源确认映射同时包含拉丁拼音姓名与中文汉字姓名时，ETL 自动将已确认的中文汉字姓名提升为主显示名，并将拉丁拼音写法保留在 aliases 与 scholar_name_keys 中，提升中文门户与合作网络可读性。只有 confirmed 关联且已发布的成果才计入学者门户与合作网络。

缺词成果确定性标题术语受控补提（kw-v2，2026-12-26 基线 3.0 修订）：

1. 来源优先原则：凡来源记录已明确提供非空关键词数组者，一律优先采用来源原词并按 kw-v1（NFKC、大小写与空白折叠、去空去重）规范化保存。

2. 受控词典补提范围与确定性算法：针对天然缺少源关键词字段的专利、科研项目、获奖三类成果，以及来源未提供关键词且题名含中文字符的论文（纯英文缺词论文不从题名抽取，保持空数组），ETL 入库管线（keyword_extract.rs）与存量批量回填工具（cargo run -p share-mod-etl --bin backfill-keywords）启用 kw-v2 确定性标题术语补提：基于内置固定跨学科专业术语词典（≥350 个多学科核心术语 + 37 个大小写及小数点边界敏感的专业缩写词表，如区分 5G 与 0.5g、区分 AI/GAN/GaN/LED 完整词边界），采用 Aho-Corasick 左起最长匹配，并在命中不足 2 项时对中文标题做受控技术短语词缀剥离（剔除“一种/基于/面向/关键技术研发与应用/装置/存储介质/面上项目/二等奖”等行政与专利套话），每项成果最多补提 5 个去重术语。

3. 红线约束：严禁将平台学科分类（Topic）直接复制冒充关键词；严禁调用大语言模型脱离题名原文自由发散或幻觉生成关键词。

缺专利申请号的 64 条水科院名单记录只作待关联来源，重复公告号不增加规范成果数量。中国专利申请号校验接受 X/x 校验位并规范为大写；严禁将公开号猜测转换为申请号。授权公告号缺文献种类代码时交管理员核对。电子学会个人奖 18 项标记 out_of_scope；自然科学奖合并单元格保留原文，严禁将人员括号单位混拆为项目完成单位。获奖主标识缺官方编号时允许以奖种、等级和局部序号作来源定位（identifier_type=local），名单换版变化须复核，公示/提名与正式授奖通过 release_status 严格区分。

每条已处理来源记录严格归入 new / updated / duplicate / quarantined 四类之一（合法但范围外记录计入 quarantined 并标 out_of_scope）。每批四类计数之和严格等于已处理条数，同时返回辅助实体计数与按原因聚合的隔离计数；未成功下载的记录不计入已处理数。

DI09 任务、规模预估、上传与采集安全

任务批次大小 1..=1000，默认 100。每个数据源同一时刻最多运行一个活动任务（运行中 或 重试）；同一时刻触发的计划任务合并为一个 待执行 任务。来源处于 disabled 或 blocked 时拒绝新建任务；禁用运行中来源时同步请求停止其活动任务，已提交批次保留，后续恢复以带 parent_id 的新任务从最后已提交游标继续。管理员创建 API 采集任务前可通过 GET /api/v1/admin/collection/lookup 检索机构/学科外部实体标识，并通过 POST /api/v1/admin/collection/estimate 预估命中规模；任务运行期间持久化 estimated_total（迁移 0010，文件导入任务自动继承 import_previews.estimated_records），在恢复续跑时沿父子任务链保持分母稳定，支撑管理台实时展示进度百分比、吞吐速率与预计剩余时间（ETA），并可通过 GET /api/v1/admin/collection-tasks/{task_id}/records 分页核查单任务产出的明细记录与隔离原因。

暂时性网络超时、5xx 错误在 retry_count < 3 时按 2/4/8 秒指数退避加随机抖动重试（最多初次尝试 + 3 次重试）；429 优先服从上游更长的 Retry-After（单次等待上限 15 分钟，超限转失败并记录下次允许窗口）。401/403、HTML 验证码/外壳页及结构解析错误立即转 失败。share-collector 使用独立采集连接池 etl_pool(8)，每批将“规范数据 + 来源映射 + 批次回执 + 计数与游标 + Outbox 待办 + AI 消歧脏桶标记”放入同一数据库事务原子提交，并在提交前校验任务状态与租约执行版本；进程重启或收到 SIGTERM 停止信号时安全阻断旧租约迟到写入。

离线文件导入仅支持 UTF-8 JSONL（单行 ≤1 MiB、单文件 ≤20 MiB、最多 10,000 条）和文本型 PDF（≤20 MiB、≤200 页；扫描图片型 PDF 明确拒绝并提示先提供文本版，不猜测 OCR）。管理员上传文件字节至私有桶（share-raw-sources）后生成 30 分钟单次有效预览（展示前 20 行样本并完成全文件校验），确认来源、类型与映射版本后方可创建正式任务。

所有出网采集请求严格限制在数据源预先登记的 allowed_hosts HTTPS 域名与路径白名单内，拒绝本地、回环、链路本地、私网段与云元数据地址；重定向最多 3 次且逐跳重验解析地址（防 SSRF）。用户补录与认领提交的公开 URL 仅作文本保存供人工核验，不由服务端自动抓取。上传文件使用随机对象键存储，不解压执行压缩包、宏或脚本。规模验收的一次 10,000 条受控输入拆分为 10 个 1,000 条事务批次执行，完整重放须验证 10,000 条零重复入库。

结构化载荷定义与补充守卫见 DI30—DI31。

成果发布与数据治理

DI10 学者与门户的建立

来源记录中的人员具备可靠来源内作者 ID 或经校验无污染的 ORCID 时，可建立学者实体或延续既有来源映射。单纯姓名字符串相等不构成同人归并依据。当学者至少拥有一条关联至 published 成果的 confirmed 署名贡献，或由管理员依据公开机构主页独立确认建立（create_scholar）后，学者状态进入 published 并可公开检索与访问门户；尚无已发布成果但经管理员人工确认建立的学者门户允许公开，其成果列表展示为空状态。

仅有原始姓名、姓名尾部带未解释编号或人员与单位混写在同一单元格时，初始保留为 unresolved 署名引用，不直接凭裸姓名盲目新建公开门户。未决署名与同名学者候选的归并治理由 AI 自主可逆消歧引擎（DI33）与管理员复核协同完成：符合 DI33 分层确定性规则或高置信度向量/LLM 判定的署名与学者对可自动完成关联或合并并写入可逆决策账本；证据不足（awaiting_evidence）或存在疑难冲突（needs_human_review）的案件保留待处理，由增量证据触发重评或交管理员裁决。所有关联与合并均完整保留原始署名文本、来源依据、决策主体（rule/ai/human/scholar_self）与历史快照。自动规则与 AI 引擎不得越过人工显式拒绝、已撤销并加锁排斥（disambiguation_exclusions）或人工冻结的映射。

学者发布状态固定为 candidate / published / hidden / merged / rejected。candidate 仅后台可见，published 可公开访问，hidden 阻断所有公开读取并返回通用 404，merged 返回指向唯一保留学者 replacement_id 的公开更正说明，rejected 为拒绝终态。隐藏或合并不物理删除来源映射与历史审批记录；后台将 hidden 恢复为 published 时重新校验公开依据与绑定状态。

DI11 成果发布状态

成果发布状态固定为 pending_review / published / hidden / merged / split / rejected。规范成果尚未建立前的残缺或范围外数据保存在 SourceRecord 中标记隔离原因，不为每条坏行创建空壳 Achievement。门户所有者编辑中的补录草稿保存在 Submission 表中，审批通过前不属于公开 Achievement。

| 当前对象或状态 | 事件与守卫条件 | 结果与下游联动 |
| --- | --- | --- |
| 合格自动来源记录 | 题名、类型、可追溯来源依据、稳定主标识齐全，无主标识冲突与人工冻结冲突 | 创建或更新 published 成果，同事务写入检索、统计与合作网络 Outbox 待办。 |
| 合格但需复核的记录 | 同主标识核心字段冲突或疑似无强标识重复 | 建立 ReviewCase；已有公开成果保持原公开版本，新候选置为 pending_review。 |
| Submission submitted | 非提交人管理员批准，目标绑定仍 active 且发布必需身份字段齐全 | 建立或关联 published 成果，补录单转 approved；幂等保护确保只执行一次。 |
| pending_review | 管理员调用 reject_candidate 拒绝并写明理由 | 转 rejected 终态；保留原始来源记录与审计，相同来源版本重拉不再自动公开。 |
| published | 管理员调用 set_publication(published=false) 下架并写明理由 | 转 hidden，同事务写入 priority=1 高优可见性紧缩事件（推进 takedown_ver），立即阻断详情、检索、首页概览、门户列表、统计与合作网络暴露。 |
| hidden | 管理员复核原始依据后调用 set_publication(published=true) 恢复 | 转 published，同事务触发检索索引与统计/合作图增量更新。 |
| published 或 hidden | 管理员完成成果合并（merge_achievements）或拆分（split_achievement） | 被吸收成果转 merged，被拆分原成果转 split；保留永久替代指向说明，严禁重复计数。 |

published 详情请求返回 200；hidden 与 rejected 对公众统一返回通用 404 且不暴露题名或治理原因。merged 详情在替代对象公开时返回 200 更正说明及唯一 replacement_id；split 详情返回 200 更正说明及公开的 replacement_ids 数组，系统不替用户擅自单选其一（若替代对象均非公开则对公众返回 404）。后台管理员可通过 get_admin_entity_context 查询完整血缘与历史版本。

DI12 补录、个人编辑与更正

有效门户所有者可以通过 PATCH /api/v1/scholars/{scholar_id}/portal（edit_portal）立即修改本人公开简介（0..=2000 字符）、展示领域（必须取自当前 active 的平台 Topic）和代表成果展示排序（最多 200 个已确认关联至本人的 published 成果 UUID；未列入的本人已确认公开成果按统计年降序、UUID 升序自动接续在后）。门户展示层修改不改变成果规范元数据、共同作者署名关系或认领申请的 evidence_version。

成果补录（Submission）至少提交成果类型、题名、一条公开来源 HTTPS URL 及来源说明，并按成果类型提供发布必需身份信息：论文无 DOI 时须提供可唯一定位的公开详情页 URL；专利必须提供国家/地区局别、规范申请号与已核实授权依据；项目必须提供资助机构与批准号；获奖必须提供奖项体系、年度、奖种及正式授奖名单定位标识。非提交人管理员核对批准后，将其登记为 manual_public 可追溯来源，提交者手填字符串在未经审核前不得自动充当全局可靠主标识。

Submission 与 Correction 状态机统一为 draft / submitted / needs_changes / approved / rejected / withdrawn。提交者本人可编辑 draft 或 needs_changes 单据，送审后转 submitted 并冻结单据内容；非提交人管理员在 submitted 状态下作出 approve / reject / request_changes（退回补充转 needs_changes）决定，均须校验单据 expected_version 并填写理由。提交者可在 draft / submitted / needs_changes 任一未决态撤回（转 withdrawn 终态；与管理员审批并发竞争时仅先提交事务生效）。approved、rejected、withdrawn 均为不可逆终态，再次申请须新建单据。

普通说明字段更正（Correction）使用 DI30 规定的 FieldPatch 白名单字段补丁（明确 target_type、target_id、target_version、field_name、current_value、建议值与公开证据），拒绝整对象任意 JSON 覆盖。涉及主标识、机构归属、学科分类和人员署名关联的结构性异议通过 POST /api/v1/governance-issues（submit_governance_issue）提交结构化 GovernanceProposal 并进入 ReviewCase 复核队列；请求移除本人误归属署名在管理员复核批准前保留原展示，普通用户严禁从共享成果中直接删改其他合作者署名。

管理员批准补录或更正事务提交前，必须重验提交者账号与门户 active 绑定依然有效且目标实体 version 未发生变化：若门户绑定在送审后已被撤销或解绑，严禁批准旧授权单据（只能驳回或退回补充）；若目标实体版本已推进则返回 409 VERSION_CONFLICT，要求基于最新实体版本重新核对。

DI13 字段级来源与人工决定

每个受控规范字段通过 FieldDecision（及 achievement_field_owners）记录当前生效值、裁决来源（source 或 manual）、来源记录引用、决定人账号与版本号。管理员设定的人工确认值（set_manual_override）仅精确保护该单一字段免受后续自动采集覆盖，同一实体的其余未冻结字段仍正常接收增量更新（例如人工修正题名不会冻结该成果的作者关联或机构关联）。

同一来源稳定键出现新 payload_hash 内容版本时，先校验主标识与成果类型是否一致：主标识变更、可靠标识冲突、经 SPEC 规范化后的题名不等或成果类型改变均转入 ReviewCase 待人工复核；仅标点、大小写或连续空白差异且规范化题名相等时允许自动平滑更新。增量记录缺少日期时不得清空已有明确日期；增量记录新增的明确字段可补齐原空值字段。

跨数据源同一字段均非空且值一致时合并来源依据；值不一致时保留当前已生效值并生成字段冲突复核项，不按抓取先后时间武断推定权威性。管理员解决冲突时可选择某一有据来源值或写入带公开证据的人工值；清除人工覆盖（clear_manual_override）必须显式指定重新采纳的 source_record_id 及版本，防止清除后随机回退到不确定值。更正已被采纳的可靠 DOI 或 ORCID 前必须说明旧标识失效依据并保留历史记录；两个均被认定为真实有效的不同可靠主标识不得通过强制合并绕过冲突守卫。

DI14 成果合并、拆分与学者治理

成果合并（merge_achievements）输入保留成果 UUID、被吸收成果 UUID 集合、全部涉及实体的 expected_versions、冲突字段选值方案 field_choices 与合并理由。合并双方成果 type 与 data_scope（real / simulated）必须完全一致（严禁真实成果与模拟数据相互合并）。前置守卫全部通过后，单事务原子迁移来源记录映射、人员署名与机构分类关联并去重，保留成果 version + 1，被吸收成果置为 merged 并记录 replacement_id；任一前置条件不满足则整批回滚。多来源归并后的同一成果在检索与统计中只计 1 次。

成果拆分（split_achievement）输入原成果 UUID 与 expected_version、覆盖原成果全部关联 SourceRecord 的完整不重叠分组方案、每组字段选值与拆分理由。每条来源记录必须恰好分入一个新组（严禁遗漏、重复分配或构造无来源记录的空分组）。事务提交后每组生成新公开 UUID 成果并按各组来源证据重建人员与机构关系（无明确分组依据的历史关系转为待复核），原成果置为 split 并永久指向全部新成果 UUID。

管理员显式学者合并（merge_scholars）及 DI33 自动/裁决学者合并均须严格满足门户权限隔离守卫：被吸收学者不得存在 active 门户绑定，且合并双方均不得存在未决认领申请或 open 状态的归属争议；违反守卫一律返回 409（AI 自动治理跳过该对或转人工待办），严禁因学者合并静默撤回他人未决申请或把另一账号的权限扩散至新门户。保留学者原有的 active 绑定继续有效；来源作者映射（保留 origin_scholar_id）与已确认署名贡献在同事务内归并并留存各自证据。

学者拆分（split_scholar）由管理员提交来源作者映射与成果署名贡献的完整不重叠分组，并显式指定继承原学者 UUID 的分组。原学者 UUID 保留原有 active 绑定（若存在），所有新拆分生成的学者 UUID 一律初始化为未认领（unclaimed），原门户所有者不自动获得新拆分门户的编辑权。存在未决认领申请或未决归属争议时拒绝拆分；涉事管理员必须回避。所有合并、拆分与隐藏操作均同事务推进可见性事件，按 DI21 触发检索核对及受影响统计与合作超图的增量重建。

DI15 分类版本与待复核队列

平台主题体系 topic-v1 在兼容初始计算机科学层级节点（计算机科学根节点及其软件工程、人工智能、网络与信息安全、数据管理子节点，以及“其他领域”根节点）的基础上，于生产初始化字典中完整纳管 OpenAlex 26 个一级学科（OA-11 至 OA-36） 作为标准一级主题节点；无法映射的记录统一归入明确的“未分类”集合（topic_id = null），不把“未分类”伪造为真实学科节点。教育部 2022 学科目录条目作为独立参照体系维护，区分一级学科与专业学位类别，保留代码前导零。

跨体系分类映射（classification_mappings）状态固定为 draft / approved / retired。只有 draft 可编辑；管理员批准（approve_classification_mapping）新映射时，同源体系、同源版本、同源代码指向同一目标体系版本的旧 approved 映射在同一事务内自动退役为 retired。新映射批准后仅对后续新入库或更新批次生效；存量成果保持原分类快照不变，直至管理员显式发起重分类任务（reclassify_records）。重分类期间继续对外提供旧统计版本，任务完成后切换版本并保留审计；曾被管理员人工确认冻结的成果分类不受批量重分类覆盖，单独列入复核提示。已 retired 的映射禁止被新采集任务选用，但历史分类依据永久可查。

传统数据质量与治理复核队列（review_cases）支持按问题类型与严重度过滤：case_type 限定为 field_missing、identity_unknown、identifier_conflict、possible_duplicate、classification_unmapped、source_format_changed、governance；严重度采用 S1 / S2 / S3，默认按严重度、创建时间、ID 排序。管理员调用 resolve_review_case 作出 link / create / retain_separate / correct / quarantine / out_of_scope 决定时，必须提交理由、expected_version 与匹配的 ReviewDecisionPayload；对象尚未满足公开发布必要条件时严禁借“结案”绕过发布守卫。

结构化载荷定义与补充条件见 DI30—DI31。

DI32 个人信息异议、主动解除绑定与多门户认领

本条补齐自然人公开学术信息合规处理与门户权限退出闭环（依据《个人信息保护法》第 13、27、44—47 条）。

个人信息异议（PrivacyRequest）。 任何未登录访客或已登录用户均可针对指定学者门户调用 POST /api/v1/privacy-requests（submit_privacy_request）提交异议，异议类型限定为 hide_portal（要求隐藏本人公开门户）、correct_profile（姓名、别名、简介等公开个人资料有误）或 other。请求必须提供有效联系方式与身份核实依据（核实渠道复用 DI18 的机构邮箱、ORCID 或管理员公开渠道人工核验；代理人代提须附授权说明，严禁上传身份证件、人脸照片或私人通信记录）。单据状态固定为 submitted / approved / rejected / withdrawn。处理管理员必须回避异议发起人及目标门户当前绑定所有者；项目服务目标为 15 个工作日，超期后台提醒、不自动批准：

- 批准 hide_portal：目标学者同事务转为 hidden，按 DI21 立即从学者检索、公开门户、首页推荐、人员统计维度和合作网络（含团队超图成员）中移除；其曾参与的公开成果本身不下架，成果详情仅保留来源原始署名文本、不再提供该学者门户链接且不再生成涉及该学者的公开合作边；若该门户原有 active 绑定，同事务置为 revoked 且原因记为 privacy_hidden。

- 批准 correct_profile：管理员决定请求必须携带结构化 patch（复用 DI30 FieldPatch 白名单，严禁靠解析自由文本 reason 改库），按 DI13 写入字段级人工值并保留来源原值。

- 查阅、撤回与最小化留存：已登录发起人及符合回避条件的管理员可通过 GET /api/v1/privacy-requests/{privacy_request_id} 查阅详情（涉事管理员返回 403），后台列表由 list_admin_privacy_requests 与统一审批收件箱 list_admin_inbox 承载；submitted 状态下已登录发起人凭会话、匿名访客凭一次性 withdraw_token 可调用 withdraw_privacy_request 撤回；全部决定写入审计日志，异议证明材料正文按 DI26 在结案 30 天后清除，仅保留最小化结论摘要。

主动解除绑定（release_binding）。 拥有 active 绑定的门户所有者可随时调用 POST /api/v1/scholars/{scholar_id}/binding/release 主动解除本人门户绑定。绑定状态同事务转为 revoked（原因记为 released），编辑权限立即收回且不转移给任何第三方，公开学者门户与已发布成果继续保留。解绑后本人或他人若需再次管理该门户，均须新建认领申请并重新通过控制权验证与非本人管理员审批。

多门户认领（multi_portal_reason）。 同一账号允许经独立审批绑定多个学者门户，但在该账号已拥有有效绑定或未决申请的前提下为第二个及后续门户发起 create_claim 时，必须在请求字段 multi_portal_reason 中说明同一自然人对应多个独立学者实体的合理依据（Resp_ClaimApplication 向审核管理员完整回显该字段，AC57）。审核管理员须先核查是否属于应合并的重复学者实体：确属重复实体时退回补充并改走学者合并流程，不批准重复门户绑定；确属因历史更名或跨语种独立公开档案无法合并的不同身份时方可批准。

DI33 AI 自主可逆消歧治理与门户疑似成果建议

本条于 2026-12-26（基线 3.0）正式确立，规范大规模多源真实数据下的跨源署名关联、同名学者消歧、预算护栏、学者本人协同确认及全可逆决策账本（AI Governance v4/v5，对应物理迁移 0005—0009 与架构决策 ADR09）。

1. 脏桶增量聚合、90 秒租约与优雅释租：

   - ETL 批次提交或存量回填（batch-disambiguate --backfill / backfill-s3-signals）在产生未确认署名或潜在同名学者线索时，按 (COALESCE(organization_id, 0), canonical_name_key) 写入或递增 governance_dirty_buckets.evidence_version，并按线索紧迫度赋予 priority_tier 分层优先级。

   - share-collector 使用与采集池物理隔离的独立数据库连接池 ai_pool(32) 并发拉取待处理脏桶，每次抢占 90 秒有限租约（lease_owner、lease_until）；守护进程收到 SIGTERM 停止信号时主动清空所持未决租约，确保滚动发布零死锁。单桶连续异常达 5 次标记为失败桶（failed_buckets）并在总览面板显式暴露 last_error；管理员调用 POST /api/v1/admin/ai/governance/sweep（trigger_ai_governance_sweep，返回 202 Accepted）可安全重置脏桶并立即唤醒全库治理巡检。

2. 分层规则快路径（Layer 0）与语义向量 / LLM N-choose-1 协同裁决：

   - Layer 0 零 Token 确定性快路径：基于 scholar_name_keys 六类规范姓名键（exact、sorted_latin、pinyin、alias、canonical、initial）与 scholar_org_memberships 机构归属圈定同机构同名块；对无冲突的单机构唯一可靠 ORCID 或稳定来源作者 ID 直接零成本归并（decided_by_kind='rule'）；自动检测跨完全不同姓名簇的“污染 ORCID”并回退为普通线索；对同机构同名、共同作者高度重叠但分别携带不同 ORCID 记号的学者对不作机械一刀切永久排斥，转入深层证据核验。

   - 语义向量与大语言模型受控判定：对无法由 Layer 0 直接消解的未决署名微簇（contribution_micro_cluster）和候选学者对（scholar_pair）构建或更新 governance_cases（状态机为 unassessed / awaiting_evidence / needs_human_review / resolved）。引擎按内容哈希懒加载成果与学者代表作语义向量（semantic_embeddings）计算余弦相似度，提取共同作者交集、机构关系、发表年份与代表作题名，构造前缀缓存友好的结构化 N-choose-1 判定提示词（兼容 AI_THINKING_MODE 多模型网关）。当 auto_enabled=true 且模型返回置信度达到 auto_link_min_confidence（署名关联）或 auto_merge_min_confidence（学者合并，且满足 DI14 无冲突门户绑定守卫）时，自动应用决策（decided_by_kind='ai'）并将案件置为 resolved；若候选双方均缺机构/合著/向量支撑则置为 awaiting_evidence 等待后续入库自动重评；若存在实质证据冲突或置信度处于灰区则置为 needs_human_review，由管理员在后台通过 GET /api/v1/admin/ai/governance/cases 审阅并调用 POST /api/v1/admin/ai/governance/cases/{case_id}/decide 作出 link、merge、keep_separate 或 defer 裁决（decided_by_kind='human'）。

3. 亚分精度日预算护栏与上游限流保护：

   - 全局单行策略表 ai_governance_policy 持久维护 auto_enabled、auto_link_min_confidence（0..=1）、auto_merge_min_confidence（0..=1）、daily_token_limit（$\ge 0$）、daily_cost_limit_fen（$\ge 0$）与 max_concurrency（1..=48），管理员通过 GET /api/v1/admin/ai/governance/overview 与 PUT /api/v1/admin/ai/governance/policy 实时查看和调整策略。

   - 每日用量表 ai_usage_daily 采用 cost_nano_cny（$10^{-8}$ 元，即百万分之一分亚分精度） 精确累加每次模型调用的 Prompt/Completion Token 成本，展示层折算为分与保留四位小数的元，彻底消除按单次请求向上取整为 1 分钱造成的预算虚高耗尽。当日累计 Token 或金额触及策略上限，或运行环境未配置模型密钥时，系统自动熔断外部模型请求、仅继续执行零成本 Layer 0 确定性规则，绝不产生失控账单；遇到模型网关 429 限流时进入自适应冷却退避，不累加脏桶失败尝试次数。系统每日自动运行进度继续记入 ai_governance_runs（policy_version='v5'、trigger_source='system'），保留只读历史查询接口 /admin/ai/runs*，废止早期手工创建/取消/重试批跑写接口。

4. 全可逆决策账本与一键事务级 undo（undo_decision_tx）：

   - 任何由 rule、ai、human 或 scholar_self 产出的 link_contributions、merge_scholar、keep_separate、exclude 决定，均在业务落库的同一数据库事务内写入 governance_decisions 主账本（记录模型名、策略版本、Token 消耗、置信度、自然语言/规则依据 rationale 与摘要载荷），在 governance_decision_effects 逐对象保存变更前快照 before_snapshot、变更后快照 after_snapshot 与 after_version，并将合并中消解的冗余署名原始行完整迁入 contribution_history。

   - 管理员通过 GET /api/v1/admin/ai/governance/decisions（默认按 confidence_asc 升序排列，优先审查低置信边界自动决策）检视全量决策流水，并可对任一未撤销决定调用 POST /api/v1/admin/ai/governance/decisions/{decision_id}/undo（undo_ai_governance_decision）。撤销事务严格校验所有受影响学者、署名与来源映射自该决定以来是否发生过更高版本的冲突修改：若检测到后续并发修改无法安全逆转，立即中止回滚并返回 409 UNDO_CONFLICT 及具体冲突列表；若校验通过，则在同一事务内精确还原被吸收学者状态、来源作者映射、原始署名行与关联计数，写入 decision_kind='undo' 新决定并回填原决定的 undone_by_decision_id，同时按 add_exclusion=true 写入 disambiguation_exclusions 排斥锁（阻止引擎日后重复错误归并），并投递 OpenSearch 与统计/超图同步 Outbox 事件（AC64）。

5. 门户疑似成果建议与学者本人自决闭环：

   - 当未决署名微簇案件的候选目标匹配到已拥有 active 门户绑定的科研人员时，登录科研人员在个人工作台首页可通过 GET /api/v1/portal/suggested-contributions（list_suggested_contributions）查看最多 100 条推荐归属本人的疑似成果微簇（含题名、成果类型、年份与共同作者）。

   - 该门户所有者本人调用 POST /api/v1/portal/suggested-contributions/{case_id}/respond（respond_suggested_contribution）提交 confirm 或 reject：服务端实时核验调用者对该候选学者的有效门户绑定唯一匹配后，confirm 同事务将微簇内署名确认为本人贡献（记 decision_source='scholar_self'、decided_by_kind='scholar_self'），reject 同事务写入 disambiguation_exclusions 排斥记录并解除向该门户的重复推荐；两类操作同样全量记入 governance_decisions 可逆账本（AC65）。

交互与业务操作

DI16 页面架构与完成条件

前端工程（frontend/，Vue 3.5 + TypeScript + Vite 6 + Tailwind CSS v4 + Pinia + Reka UI + ECharts 5.6 + Sigma.js v3 WebGL）划分为 公开站（09-web-public，5 个路由） 与 科研人员及治理工作台（10-web-console，11 个普通控制台路由 + 6 个活跃管理台路由 + 11 条兼容重定向）。各核心视图展示与失败边界如下：

| 视图与路由 | 展示能力与核心操作 | 空状态与异常降级处理 |
| --- | --- | --- |
| 双模式公开发现首页（/） | 空查询导览模式（HomePortalSection，调用 get_public_home_overview）展示全库四类成果/学者/学科/机构/团队核心指标、Top-8 一级学科占比、Top-8 机构产出榜、上升前沿热词 SVG Sparkline、6 位活跃代表学者、6 项近期跨类成果及团队星图入口；分面检索模式在输入检索词或选定类型/年份/学科/机构筛选时无缝切换至 search_achievements / search_scholars 结果流与侧滑抽屉。公开站默认锁定 data_scope=real。 | 无匹配结果时引导一键清除筛选条件；参数变更自动从首页重开快照；游标过期（410）提示并自动重新发起首屏检索。 |
| 成果详情（/works/:id） | 按论文、专利、项目、获奖四类渲染专属元数据、原始署名列表、已确认学者门户跳转、机构角色关系、可追溯来源链接、日期精度与更新时间（get_achievement）。 | 未知标量明确显示“未知/暂无记录”；hidden 返回通用 404；merged/split 展示公开更正说明与替代成果入口。 |
| 学者门户详情（/scholars/:id） | 展示显示姓名、别名、公开简介、研究领域、未认领/已认领状态标识、分类型成果检索（list_scholar_achievements）及个人 1.5 跳合作网络预览（get_scholar_collaboration）。 | 无已发布成果时展示清晰空状态；仅当前 active 绑定所有者可见编辑快捷入口，所有写操作仍经服务端重验权。 |
| 统计分析与热词洞察（/stats） | ECharts 按需渲染机构分类排名与一级学科分布（get_statistics）；内嵌 多维清洗热词趋势洞察面板（KeywordInsightsPanel，调用 get_keyword_insights），支持按总量/最新年/平滑增速排序、SVG 迷你趋势线及点击等价词组直达成果检索。 | 明确标注统计截止时间、未知年份与未知机构数量；下架引发分片重建（503 VIEW_REBUILDING）时展示重建提示，不渲染陈旧脏快照。 |
| 多尺度合作网络工作台（/coauthor） | Sigma.js v3 WebGL 全屏画布 + Graphology WebWorker 离线程布局：默认加载 合作团队聚合超图（get_collaboration_teams，支持三档粒度、骨干网 MSF/弦图切换与实时渲染微调），支持点击团队下钻内部学者子图（get_collaboration_team_detail）、点击跨团边/学者边打开合著论文证据抽屉（get_collaboration_team_edge_evidence / get_edge_evidence）、切换个人 1.5 跳 Ego 视角以及查询任意两位学者直连/最短合作路径（find_direct_collaboration_path / get_shortest_path）。 | WebWorker 异常自动平滑降级为主线程布局；WebGL 不可用给出浏览器硬件加速提示；无连通路径与无数据分别给出明确原因说明。 |
| 统一认证与会话入口（/console/login 等） | 单页多模式承载登录、注册、重发激活、邮箱激活、找回密码请求与确认、已登录修改密码。 | 严格区分待激活、账号禁用、429 限流冷却与 503 邮件渠道未就绪；找回密码不泄露邮箱是否已注册。 |
| 科研人员个人工作台（/console、claims、portal、submissions） | 工作台首页聚合本人已认领门户、未决申请与未读通知，并内嵌 AI 疑似成果归属建议卡片（list_suggested_contributions / respond_suggested_contribution，支持本人一键确认或拒绝）；子页承载门户认领发起与多门户理由说明、邮箱挑战/ORCID/人工证明补正与撤回、本人门户简介/领域/排序维护与主动解绑（release_binding）、补录与更正编辑器、站内通知以及支持免登提交与凭令牌撤回的 个人信息异议页（privacy）。 | 已终结单据只读；7 天控制证明过期显式要求重新验证；补录/更正送审后明确标示待审核，不暗示已公开。 |
| 管理后台：运行总览与用户管理（/console/admin/overview、users） | 运行总览（get_admin_overview）汇总待审批队列与最近采集任务态势；用户管理支持账号检索（list_accounts）、状态启停（set_account_status）与双轨管理员角色授予/收回（set_account_role）。 | 自降权、自禁用或剥夺末位有效管理员均被服务端 409 拦截并显式提示原因。 |
| 管理后台：4 大核心治理工作台（collection、inbox、ai-governance、catalog） | ① 采集与导入台（collection 3-Tab：任务创建/实体联想 lookup_collection_entities/规模预估 estimate_collection_scope/基于 estimated_total 的进度与明细回溯、数据源启停、离线上传预检与 AI 获奖公报抽取 ai_extract_awards）；<br>② 统一审批台（inbox：单收件箱 list_admin_inbox 聚合认领、补录、更正、隐私异议、归属争议 5 类工单，抽屉内完成回避校验与裁决）；<br>③ AI 自动治理台（ai-governance 3-Tab：覆盖率与亚分预算/策略编辑/一键全库 Sweep、待人工裁决微簇与学者对案件 decide_ai_governance_case、全量可逆决策流水与一键撤销 undo_ai_governance_decision）；<br>④ 机构与运维目录台（catalog 4-Tab：机构字典维护、高级实体治理含上下文检索/机构合并/学者拆分/人工字段覆盖、审计日志查询、邮件死信重发）。原 10 条旧管理子路由保留无损兼容重定向。 | 未配置第三方密钥时禁用或置灰对应入口；自审、版本冲突（409）与撤销后置冲突（UNDO_CONFLICT）保留原单据并展示冲突明细；普通科研人员访问 /console/admin/* 自动拦截跳回个人首页。 |

所有异步任务与审批操作均返回可追踪 UUID；每次写请求提交期间前端禁用重复点击，并由服务端幂等键兜底防重。在途筛选切换统一通过 AbortController 取消过期请求，防止慢响应覆盖新视图。

DI17 通用操作约定、138 项逻辑操作与 8 个模块 CLI

结构化契约 operations.json、模块路由表 operation-routing.json 与统一接口契约 openapi.json（OpenAPI 3.1.0，info.version: "3.0.0"）保持 138 项逻辑操作（135 项 HTTP 接口 + 3 项 internal_only 内部契约操作） 的 100% 一一双射。全部 HTTP 路径统一挂载于 /api/v1 前缀下，保留认领与争议附录的全部 12 条规范路径。

1. 138 项逻辑操作按模块分布全表

| 规范模块 ID | 操作数 | 包含的逻辑操作 ID（internal_only 已标注，其余均为 /api/v1 HTTP 接口） |
| --- | --- | --- |
| 01-auth-sessions | 15 | register、activate_account、resend_activation、login、get_session、logout、change_password、request_password_reset、confirm_password_reset、get_capabilities、list_accounts、set_account_status、set_account_role；internal_only：set_admin_role、expire_pending_accounts |
| 02-collection-control | 12 | list_sources、get_source、save_source、set_source_status、upload_import_file、preview_import、list_collection_tasks、create_collection_task、get_collection_task、get_collection_task_records、stop_collection_task、resume_collection_task |
| 03-etl-pipeline | 19 | create_scholar、lookup_collection_entities、estimate_collection_scope、ai_extract_awards、ai_list_scholar_candidates、ai_disambiguate_scholars、ai_dismiss_candidate、list_ai_governance_runs、get_ai_governance_run、list_ai_governance_run_items、get_ai_governance_overview、update_ai_governance_policy、trigger_ai_governance_sweep、list_ai_governance_cases、decide_ai_governance_case、list_ai_governance_decisions、undo_ai_governance_decision、list_suggested_contributions、respond_suggested_contribution（注：早期 3 条手工批跑写操作 create/cancel/retry_ai_governance_run 已随 v5 自治架构清退） |
| 04-search-projection | 5 | search_achievements、search_scholars、get_achievement、get_scholar、list_scholar_achievements |
| 05-portal-claim | 20 | edit_portal、get_scholar_portal、get_scholar_binding_status、release_binding、create_claim、list_claims、get_claim、request_email_challenge、verify_email_challenge、start_orcid、complete_orcid、record_manual_proof、supplement_claim、withdraw_claim、decide_claim、create_ownership_dispute、list_disputes、get_dispute、withdraw_ownership_dispute、decide_ownership_dispute |
| 06-governance-taxonomy | 44 | list_topics、save_topic、list_mappings、save_classification_mapping、approve_classification_mapping、retire_classification_mapping、reclassify_records、get_reclassification_task、search_organizations、get_admin_organization、save_organization、merge_organizations、list_review_cases、get_review_case、resolve_review_case、submit_governance_issue、link_contributor、batch_link_contributions、set_contribution_status、set_publication、reject_candidate、merge_achievements、split_achievement、merge_scholars、split_scholar、set_manual_override、clear_manual_override、get_admin_entity_context、get_correction_target、save_submission、submit_submission、withdraw_submission、decide_submission、save_correction、submit_correction、withdraw_correction、decide_correction、list_submissions_and_corrections、get_submission_or_correction、submit_privacy_request、get_privacy_request、list_admin_privacy_requests、withdraw_privacy_request、decide_privacy_request |
| 07-stats-coauthor | 13 | get_public_home_overview、get_statistics、get_keyword_insights、get_collaboration_overview、get_collaboration_teams、get_collaboration_team_detail、get_collaboration_team_edge_evidence、get_scholar_collaboration、get_collaboration_graph、get_shortest_path、find_collaboration_path、find_direct_collaboration_path、get_edge_evidence |
| 08-audit-ops | 10 | get_health、get_admin_overview、list_admin_inbox、list_notifications、read_notification、list_dead_letters、retry_dead_letter、query_audit、get_audit_log；internal_only：generate_benchmark_dataset |

2. 8 个后端模块 CLI 二进制工具矩阵

除 HTTP 服务守护进程外，各后端业务 crate 提供 8 个受控运维与批处理 CLI 二进制（绝不暴露为公网匿名 HTTP 入口）：

1. set-admin-role（share-mod-auth）：首任管理员引导与应急角色授予/回收（对应 set_admin_role）。

2. expire-pending-accounts（share-mod-auth）：清理超 24 小时无业务关联的未激活账号（对应 expire_pending_accounts）。

3. enqueue-dataset（share-mod-collection）：将离线种子集或模拟基准集批量入队采集任务调度器。

4. batch-disambiguate（share-mod-etl）：在线补齐治理脏桶索引或审计/修复存量学者归并与姓名键（默认预演，--apply 落库）。

5. backfill-s3-signals（share-mod-etl）：从本地原始归档提取深层消歧信号并幂等回填目标库。

6. governance-eval（share-mod-etl）：基于只读快照离线评测 AI 消歧准确率与语义向量 A/B 收益。

7. backfill-keywords（share-mod-etl）：按 kw-v2 确定性专业术语词典分批为存量缺词成果补提标题关键词并可选触发统计重建。

8. gen-dataset（share-mod-ops）：校验 487 真实种子归档，确定性生成 1 万条演示闭环集、100 万条 CR02 容量基准集与 1,000 条冻结查询集（对应 generate_benchmark_dataset）。

3. 请求鉴权、幂等、错误码与分页规范

所有读请求均执行实时对象可见性与角色权限校验。受保护写请求处理顺序固定为：会话身份、实时账号状态与角色权限 + X-CSRF-Token 核验 → 请求 JSON 结构与 deny_unknown_fields 校验 → Idempotency-Key 幂等记录查询 → 目标实体当前状态与 expected_version 检查 → 业务守卫 → 单事务原子提交（业务表 + 审计 + Outbox） → 返回结果。幂等键查询仅先于状态与版本检查，绝不能绕过已吊销的会话或已解除的门户绑定（撤权后的旧同键重放一律返回 401/403）。

产生或变更持久业务单据的核心写操作要求 Idempotency-Key（16—128 位可见 ASCII 字符），作用域为“操作者 + 操作 ID + 目标实体 ID（新建为空）”。24 小时内同键同规范请求体返回首次已提交响应，不重复写审计或发通知；同键不同载荷返回 409 IDEMPOTENCY_KEY_REUSED；并发同键仅首个请求执行，其余等待最多 5 秒后返回 409 OPERATION_IN_PROGRESS。管理员幂等策略配置更新（如 PUT /api/v1/admin/ai/governance/policy）与自带天然业务幂等/状态锁的轻量触发器（如 sweep）亦强制会话管理员鉴权与 CSRF 校验。密码、激活令牌、验证码等秘密字段仅存服务端密钥摘要，并在前端消费 URL 回调参数后立即从地址栏剥离。

HTTP 状态码与统一错误信封规范：业务字段校验失败统一返回 422；损坏 JSON、非法游标或格式错误查询参数返回 400；未登录返回 401；无角色权限或违反利益回避返回 403；私有对象不可见或公开对象已 hidden 返回通用 404；版本、状态、唯一绑定、幂等或可逆撤销后置冲突返回 409（其中 AI 决策撤销冲突返回含 conflicts 明细的 UNDO_CONFLICT）；过期令牌、过期挑战与过期快照/游标返回 410；上传超限返回 413；触发速率限制返回带 Retry-After 的 429；必需外部通道未配置、核心数据库不可达或统计/超图分片因下架正在重建返回 503（按实际可重试性标注 retryable）。错误响应统一包含 code、message、request_id、retryable 及脱敏 details。

常规业务列表默认每页 20 项（允许 1..=50），采用基于 (created_at DESC, id ASC) 的稳定游标；审计日志按发生时间降序、ID 升序分页，单次时间跨度上限 366 天；AI 治理案件与决策流水分页支持 limit（默认 20，服务端截断至 1..=100）与 offset；公开检索与边证据分页遵循 DI21 快照游标规范。

DI18 认领材料与版本

创建门户认领申请（create_claim）必填 scholar_id、control_channel（email / orcid / manual）及 1..=5 条公开学术关联材料（每条包含 kind：institution_page/achievement/other_public、HTTPS URL 及 1..=1000 字关联说明，不接收私人文件上传；账号认领第二个及后续门户时按 DI32 另须填写 multi_portal_reason）。email 渠道须匹配机构登记邮箱域名，orcid 渠道通过官方 OAuth 授权换码取得认证 ORCID，manual 渠道由非本人管理员核查公开联系方式后登记。

缺少必填材料返回 422 且不落库；目标门户已存在 active 绑定时返回 409 PORTAL_ALREADY_CLAIMED 并提示归属争议入口；同账号同门户已有未决申请时返回 409 及既有申请 ID。新建申请初始化 version=1、evidence_version=1、claim_status=已提交、control_status=unverified。启动验证转 验证中（version + 1）；取得 7 天有效控制证明且材料齐全时原子转入 待审核（version + 1）；管理员人工替代核实（record_manual_proof）允许在材料齐全且双版本匹配时从 已提交、验证中 或 待补充 原子转入 待审核（详见 DI31），严禁跨过独立归属审批直接置为 已通过。

任何申请生命周期变更、控制状态变更、材料补正、撤回或人工裁决均使 version + 1（单事务多项变更仅加 1）；仅当控制渠道或公开关联材料发生实质修改时才递增 evidence_version 并同事务将 control_status 重置为 unverified、废止旧挑战与旧证明。控制证明在服务端 UTC now >= expires_at（7 天有效期）时立即失效；share-projector 内置的 claim_maintenance 协程与读取/批准时的实时守卫按完全一致的条件将证明已过期的 待审核 申请原子退回 待补充（control_status=expired）。管理员审批仅针对 待审核 申请：批准（approve）必须重验控制证明未过期、双版本匹配、目标门户无 active 绑定且非自审；驳回（reject）或退回补充（request_supplement）须提供理由与匹配的 expected_version。

DI19 通知与审计

创建认领、补录或更正单时同事务生成提交者确认站内通知；进入待审时纳入统一审批待办收件箱；退回补充、批准、驳回、撤回、绑定撤销、个人信息异议结案及账号状态变更均向相关当事人发送站内通知（绑定争议撤销同时通知原绑定所有者与争议发起人）。通知摘要严禁包含证明材料原文、密码或一次性令牌。

站内通知（notifications）与业务状态变更在同一数据库事务内落盘，按 (account_id, event_id) 唯一去重。外部邮件作为异步补充投递渠道由 share-projector 消费处理，业务写接口绝不同步阻塞等待外部 SMTP 响应（防止慢邮件拖垮 API 连接池）。邮件投递状态机为 pending / sending / sent / dead，首次发送失败后按 1 分钟、5 分钟、30 分钟、2 小时、12 小时 退避重试共 5 次，耗尽后转为 dead 死信并在管理台死信列表告警。管理员调用 POST /api/v1/admin/delivery-dead-letters/{delivery_attempt_id}/retry（retry_dead_letter）仅针对当前最新 dead 尝试新建一次邮件投递，不重复生成站内通知或重放业务副作用；目标账号已 disabled 时停止外发邮件。

认领审核服务目标为 1 个工作日（周一至周五 09:00—18:00），控制证明到期前 24 小时提醒一次；服务超时仅告警提醒，绝不自动审批或延长 7 天证明硬有效期。

审计日志（audit_logs）完整记录全部成功写操作及具有安全/并发意义的失败尝试（如门户绑定竞争冲突、末位管理员剥夺拒绝、版本冲突、越权管理请求），保存操作者 ID 与角色、操作 ID、目标实体 UUID、前后版本、原因、request_id 与时间戳；登录失败按来源 IP 与结果聚合脱敏记录。审计表仅允许追加写入与管理员只读查询（query_audit、get_audit_log），不提供任何业务修改或删除接口。

结构化载荷定义与补充守卫见 DI30—DI31。

检索统计与合作网络

DI20 检索输入与结果

公开检索查询模式 mode 必填，限定为 achievement（成果检索与门户内成果检索）或 scholar（学者检索）。查询词 q 最长 200 字符，可省略或为空字符串；空查询（及清理标点空白后无有效词项的查询）进入确定性浏览模式。成果类型限定 paper / patent / project / award 四类（最多传 4 项）；年份闭区间允许 1000 至服务端当前年份加 1，且 year_from <= year_to（查询语法允许当前年加 1 不代表放松 SPEC 对未来异常年份来源记录的入库复核守卫）。每个机构过滤或学科过滤数组最多 20 个 UUID，同一过滤维度内取并集（OR）、不同过滤维度间取交集（AND）。任何未知请求字段、非法枚举、不匹配 mode 或越界数值统一返回 422，严禁静默忽略。

数据范围 data_scope 默认 real，接口层支持显式指定 simulated 或 mixed（线上生产公开站前端默认锁定 data_scope=real，确保公众视图纯粹展示真实学术成果）。data_scope 同时写入快照凭据、进程内缓存键以及详情、门户、统计、热词洞察与合作网络的响应信封；凡包含模拟数据的视图必须显式返回 real_count 与 simulated_count 构成并禁止冠以“真实机构排名”标题；按 UUID 读取公开详情时同样校验 data_scope 相容性。

成果检索排序遵循 SPEC 第 4 节现行确定性分级与加权 BM25 规则：精确规范 DOI 命中置顶（等级 3，切词前优先按 C04 识别完整 DOI），完整规范题名相等次之（等级 2），其余满足全部词项的记录采用 OpenSearch 字段加权 BM25 评分（等级 1，权重 title^5、keywords^3、author_names^2、venue^1）；同分决胜序固定为统计年降序（未知年份始终排最后且不命中任何数值年份区间）、平台小写 UUID 升序。学者检索只匹配公开姓名、已确认别名和可靠 ORCID（完整可靠 ORCID 等级 4 > 规范姓名全等 3 > 完整别名全等 2 > 同字段词项全命中 1，同级按学者小写 UUID 升序）；每条学者结果附带当前筛选范围内最多 2 项已确认代表成果（按统计年降序、UUID 升序选取）。

成果机构过滤支持可选参数 organization_role：未传时按各成果类型采用 DI22 默认机构角色（论文 affiliation、专利 rightsholder、项目 host、获奖 completing_organization）；显式传入 organization_role 时必须且只能同时指定唯一相容的成果类型，否则返回 422。学者的机构过滤始终限定在学者已确认关联成果发生时的署名机构关系上，来源缺少“人员—发表时机构”对应证据时不将成果整体机构笛卡尔积摊派给所有作者，界面显式区分“成果机构”与“成果署名机构”。

检索页响应固定包含 results（或类型化分页 items）、total、page_size、snapshot_id、expires_at、next_cursor、applied_filters、sort_explanation、data_scope、real_count、simulated_count、data_version、generated_at、cutoff_at、visibility_adjusted、removed_in_page。total 定义为首次查询时刻检索索引的命中总数；已下架对象通过 DI21 逐页权威库核对确保零泄露。公开响应绝不返回认领证明材料或内部复核备注。

DI21 快照、滚动 PIT 池与公开状态变化

检索分页快照保持 10 分钟内结果顺序稳定，普通增量采集入库或常规字段更新不打乱已建立快照的后续翻页。后端采用 OpenSearch 时间点读视图（Point-in-Time，辅以 SHARE_SEARCH_PIT_CACHE_SECS 短窗口滚动 PIT 池复用以支撑高并发）结合 search_after 实现，保证同一快照游标翻页无重无漏、重放同一有效游标返回相同页。next_cursor 是绑定查询模式、归一化筛选参数摘要、PIT 上下文与排序断点位置的不透明服务端签名凭据；修改筛选条件后携带旧游标返回 409 QUERY_CHANGED，损坏游标返回 400 INVALID_CURSOR，超过生命周期返回 410 CURSOR_EXPIRED。

当公开成果或学者发生下架（hidden）、个人信息异议隐藏门户（hide_portal）或合并拆分时，采用可见性换代分离（takedown_ver / priority=1 高优事件）与按受影响对象精准失效机制，绝不粗暴作废全站无关检索快照：

1. 检索与门户列表逐页权威核对：每次返回成果检索页、学者检索页（含代表作）、学者门户成果列表及合作边论文证据页之前，服务端均向 PostgreSQL 权威库批量核对本页实体的实时 publication_status；若发现本页含刚被下架或不可公开的对象，当场从本页剔除且不跨页补位，同时置 visibility_adjusted=true 并回填 removed_in_page 剔除条数，被剔除对象的题名、来源与治理原因零泄露。

2. 新查询零滞后保护：在 OpenSearch 异步投影消费完下架事件前的短暂窗口（目标 ≤60 秒）内，新发起的检索同样执行上述权威库逐页核对，既保证已下架对象零暴露，又无需对全站正常检索返回 503。

3. 首页概览、统计、热词洞察与合作超图的可见性抢占刷新：下架事务提交时同步写入 priority=1 高优 Outbox 事件，使公开首页概览的可见性代数立即换代失效；share-projector 统计投影协程检测到未决 priority=1 事件时立即抢占 STATS_COALESCE_MS 普通合并等待窗执行分区增量重建，重建完成前请求受影响的统计、热词洞察或合作超图视图返回 503 VIEW_REBUILDING，目标 60 秒内恢复干净新版本。

门户绑定撤销（revoke / release）或维护者账号停用（disabled）仅收回门户编辑写权限，不改变学者与成果的公开可见状态，因此不触发上述可见性紧缩失效。数据源许可被撤销时，管理员须先禁用数据源，再通过治理操作显式下架受影响成果；单纯停用采集源不静默物理删除已发布历史成果。

DI22 统计口径

统计分析（POST /api/v1/statistics/query，get_statistics）严格限定在当前 data_scope 下 publication_status='published' 的规范成果集合内。四类成果统计年分别取：论文发表年、专利已核实授权年、项目立项年、获奖年度。统计年缺失的已发布成果计入不限年份范围的总量并单列于 unknown_year_count，在指定数值年份区间查询时予以排除；未来异常年、公示/提名未正式授奖记录、缺授权核实事件的专利线索、隔离记录和待审草稿一律不进入统计计数。

| 成果类型 | 机构统计默认采用的关系角色 | 关系缺失或特殊角色的处理规则 |
| --- | --- | --- |
| 论文（paper） | 发表时来源明确列出的署名机构（affiliation） | 计入 unknown_organization_count，严禁用学者当前任职单位回填历史论文机构。 |
| 专利（patent） | 授权时已核实的机构权利人（rightsholder）；支持显式切换为机构申请人（applicant）独立视图 | 严禁混加申请人与权利人；默认权利人缺失时计入未知机构，前端明确展示当前统计角色。 |
| 项目（project） | 来源明确列出的项目依托单位（host） | 不用项目负责人个人单位推断依托单位；资助机构（funder）不计入成果所属机构。 |
| 获奖（award） | 官方授奖名录中明确列出的项目完成单位（completing_organization） | 完成人姓名括号内的个人单位仅作人员消歧线索，严禁自动折算为项目完成单位。 |

机构排名遵循全计数（Full Counting）原则：多机构合作同一项成果时每个确认机构各计 1，全站总量按规范成果 UUID 去重计 1（界面须注明各机构分项之和可能大于全站去重总量）。未关联至规范机构字典的原始机构字符串不参与命名机构排行，统一计入 unknown_organization_count（不虚构名为“未知”的机构实体）。机构排行按 count 降序、机构小写 UUID 升序排列，并列采用 1, 1, 3 标准竞赛名次（rank），默认返回 Top-20（允许 1..=50），严格截断至请求条数并返回 has_more。

学科领域分布在同一分类体系版本（默认 topic / topic-v1，覆盖预置 26 个一级学科及子主题）内计算，父节点计数取其自身与全部后代主题关联成果的去重并集；教育部 2022 参照体系与平台 topic-v1 分别独立统计展示，不跨体系混算；无分类成果单列于未分类项（topic_id=null）。

关键词年度趋势默认统计 paper，支持单次切换任一其他成果类型（每次查询必须指定单一成果类型，不拼凑跨四类混合大杂烩热词榜）。关键词数据源遵循 DI08 现行规则（2026-12-26 基线 3.0 更新）：优先采用来源明确提供的原始关键词数组（kw-v1），并对无源关键词的专利、科研项目、获奖及无词中文论文纳入基于固定专业术语词典确定性受控补提的标题术语（kw-v2）；严禁拿学科分类名称充当关键词，同一成果内相同规范词只计 1 次。单年度排行按含该词成果数降序、规范词 Unicode 码点升序排列，默认 Top-20（允许 1..=50）并返回竞赛名次 rank。关键词覆盖率 keyword_coverage 严格以当前过滤范围内含无词成果的全部已发布成果数为分母（分母为 0 时返回 null）。所有统计响应均携带完整范围与版本信封，未结束自然年显式标注统计截止时间，不输出未经实证的未来年度预测值。

DI23 合作网络与路径查询

合作网络节点限定为拥有已发布论文 confirmed 署名关系的公开学者，同一篇已发布论文的任意两位不同确认作者之间建立无向合著边（剔除自环；同一论文的多条来源记录不重复累加边权；超过百名作者的超大型合著论文通过 coauthor_large_paper_authors 隔离保护，避免组合爆炸拖垮在线构图）。边权定义为当前筛选范围内两人共同署名的不同已发布论文篇数，每条边均可回溯具体论文证据。专利共同发明、项目共同参与和奖项共同完成不混入论文合著网络。

子图过滤先按论文发表年份区间、学科领域和 data_scope 选定入选论文集与合著边；当指定机构过滤时，仅保留在入选论文集中至少有一篇论文具备该机构发表时署名证据的学者节点，并取这些节点间的诱导子图。

平台同时提供三类学者级路径与局部图接口，与 DI34 团队超图协同工作：

1. 确定性全局过滤子图与最短路径（POST /api/v1/collaboration/graph、POST /api/v1/collaboration/shortest-path 及共享同一处理器的兼容路由 POST /api/v1/collaboration/path）：完整过滤子图硬上限为 5,000 个学者节点、200,000 条合著边，超限返回 422 RANGE_TOO_LARGE 提示收窄筛选条件，绝不静默截断后谎称全局最短路径。最短路径在完整过滤子图上按无权广度优先搜索（BFS，跳数最少）计算，邻接表按学者小写 UUID 升序遍历以保证多条等长最短路径选择完全确定；起止相同返回 0 跳；端点不在当前过滤子图内返回 ENDPOINT_OUTSIDE_SCOPE；图内不连通返回 200 且 found=false。前端单次展示子图上限 200 个节点（优先保留路径节点，再按完整子图度数降序、UUID 升序补齐，置 display_truncated 标志）；若最短路径本身超过 200 个节点，则置 graph_omitted=true、display_graph=null，改为返回完整有序节点序列与逐跳边摘要。注：请求体中的快照令牌 data_version 按十进制正整数字符串校验（快照有效期 12 分钟），响应中的 data_version 为整数、snapshot_id 为对应字符串。

2. 轻量多跳直连路径查询（POST /api/v1/collaboration/path-direct，find_direct_collaboration_path）：面向合作网络工作台侧栏实时寻路，支持传入 from_scholar_id、to_scholar_id、可选 year_from/year_to/topic_id/org_id 以及最大跳数 max_hops（默认 4，合法范围 1..=6），直接返回 found、hops、有序学者节点详情 path_nodes、逐跳论文证据摘要 path_edges 与未连通原因（如 no_path_within_max_hops）。

3. 学者 1.5 跳局部子图与代表性聚类总览（GET /api/v1/collaboration/scholars/{scholar_id}、GET /api/v1/collaboration/overview）：学者个人局部图以目标学者为中心返回 1.5 跳诱导子图（同时包含“中心—合作者”边与“合作者—合作者”横向边）及标准快照信封，不受全图 5,000 节点门槛阻断；总览接口在可选筛选下返回代表性合作簇骨架（selection="representative_clusters"）。每条学者合著边的论文证据统一通过 GET /api/v1/collaboration/edges/{source_scholar_id}/{target_scholar_id}/evidence 按 1..=50（默认 20）分页读取，读取时按 DI21 逐篇核对公开状态并自动剔除证据已全部下架的失效边。

DI34 合作团队聚合超图星图与多尺度交互

本条于 2026-12-26（基线 3.0）正式确立，解决数万名真实学者与十万级合著边在全库及高校全局视角下的宏观结构发现、高性能渲染与可验证证据下钻问题（对应迁移 0012、0016、0020 与架构决策 ADR10）。

1. 离线预计算团队星图（Team Atlas）与实时三档聚类双引擎：

   - share-projector 内置 team_atlas_worker 周期协程（默认间隔 TEAM_ATLAS_INTERVAL_SECS=900 秒），基于已发布真实论文合著图离线构建全库及高频万人大校的合作团队聚合星图，持久化于 coauthor_team_atlas（保存 atlas_key、graph_version、visibility_ver、eligible_scholars、total_teams、total_edges 及预布局 JSONB 载荷）、coauthor_teams 与 coauthor_team_members，并在 share-api 进程内配合可见性版本一致的无锁 Bytes 缓存提供毫秒级响应。

   - GET /api/v1/collaboration/teams（get_collaboration_teams）接受可选 org_id、topic_id、year_from、year_to、三档聚类粒度 granularity（coarse 宏观大团 / standard 标准团队 / fine 精细课题组，默认 standard）、最大返回团队数 max_teams（1..=3500，默认 2000）以及团队/核心学者检索词 q（最长 100 字符）。当请求为无年份与学科附加筛选的全库或已预计算机构切片时，直读离线星图（响应标注 source="atlas"）；其余带自定义年份/学科组合的切片走服务端实时快速社区聚类与二维大陆布局管线（响应标注 source="realtime"）。响应统一包含团队超级节点列表（含预计算二维坐标、成员规模、领衔学者、主导机构与主导学科）、保留全局连通性的最大生成森林（MSF）骨干边与 Top-6 强跨团合作边、团队规模分桶直方图 size_histogram、检索命中团队 ID 集合 matched_team_ids（自动补齐命中团队防止被 Top-K 截断）以及完整 DI21 快照信封。

2. “团队超图 → 团队成员子图 → 跨团/学者边论文证据”三级可验证下钻：

   - 团队内部学者子图下钻：GET /api/v1/collaboration/teams/{team_id}（get_collaboration_team_detail）绑定超图快照 data_version，返回该团队概要卡片、核心领衔学者标记（is_leader）、团队内部学者节点与内部合著边（节点上限 limit 允许 10..=200，默认 120，超出时置 truncated=true）、对外合作最紧密的桥梁团队引用 bridge_teams，并现场签发学者级快照凭据以无缝衔接学者边论文证据接口 get_edge_evidence。

   - 跨团队合著边论文证据下钻：GET /api/v1/collaboration/team-edges/{source_team_id}/{target_team_id}/evidence（get_collaboration_team_edge_evidence）绑定超图 data_version，按游标分页（page_size 1..=50，默认 20）返回连接两个合作团队的去重共同署名论文页（复用标准 AchievementPage 结构）。服务端在每次返回前逐页核对论文 published 状态及双方团队公开作者存在性，如遇下架立即剔除并标注 visibility_adjusted 与 removed_in_page（AC67—AC69）。

   - 异常与可见性守卫：非法粒度或越界参数返回 400；未知团队或不存在的跨团边返回 404；超图快照过期返回 410；当下架高优可见性事件尚未完成新星图/统计投影重建时严格返回 503 VIEW_REBUILDING。

3. 前端 Sigma.js v3 WebGL 画布与 WebWorker 离线程管线：

   - 前端合作网络工作台采用 graphology + sigma v3 WebGL（含 @sigma/node-border 自定义节点描边程序）渲染数千节点与连边；个人 Ego 图与团队详情子图的 Louvain 社区划分、ForceAtlas2 力导向迭代及 Noverlap 防重叠排布统一放入独立 ES Module WebWorker（graph-layout.worker.ts，调用前剥离 Vue 响应式 Proxy 包装以支持零拷贝结构化克隆，环境异常时自动降级为主线程同步布局）。

   - 画布支持按机构或学科着色、最小团队规模/最小边权/最大显示团队数滑块过滤、仅看 MSF 骨干网或弦图模式、桥梁节点高亮、零碰撞网格标签密度控制以及基于非响应式坐标缓存的 O(deg) 零闪烁悬停高亮。

DI35 双模式发现首页概览与多维关键词趋势洞察

本条于 2026-12-26（基线 3.0）正式确立，规范公开发现首页空查询导览聚合契约与统计页多维清洗热词趋势洞察口径（对应迁移 0020 与架构决策 ADR13）。

1. 双模式发现首页聚合概览（GET /api/v1/public/home-overview，get_public_home_overview）：

   - 专为公开站首页空查询导览模式提供单请求聚合读视图，严格限定在 data_scope='real' 且 publication_status='published' 的真实公开数据范围内，并发组装 7 个板块：① totals（全库公开成果总数、论文/专利/项目/获奖分项数、统计年份上下界、公开学者总数、活跃一级学科数、活跃机构数、合作团队星图总团队数与跨团总边数）；② top_topics（成果量 Top-8 一级学科及占全站成果比例 share）；③ top_organizations（成果量 Top-8 活跃机构及竞赛名次，排除单纯专利 applicant 口径避免虚高）；④ rising_keywords（按平滑增速选出的 Top-8 前沿上升热词及逐年计数序列）；⑤ featured_scholars（近期公开论文活跃度最高、具备确认机构代表作的 6 位公开学者，优先展示具备中文姓名或别名的学者并附带实时 claimed/unclaimed 状态）；⑥ recent_achievements（兼顾论文、专利、项目、获奖四类均衡抽样的 6 项近期代表成果）；⑦ collaboration_snapshot（匹配当前可见性版本的全库 Team Atlas 团队星图摘要与 Top-6 样本团队）。

   - 可见性即时换代缓存：接口内置 30 秒 TTL 与单飞（Single-flight）后台异步刷新的进程内读写锁缓存，但每次请求均先以极轻量查询核对当前最高优先级可见性紧缩代数（priority=1 下架事件最大水位）：一旦任何成果或学者被下架隐藏，可见性代数立即推进，旧缓存瞬时失效并按最新可见状态重新构建，确保下架对象在首页零残留。

2. 多维关键词趋势洞察（POST /api/v1/statistics/keyword-insights，get_keyword_insights）：

   - 依托 stat_keyword_yearly（全局）、stat_keyword_org_yearly（机构×年度×词）、stat_keyword_topic_yearly（学科×年度×词）与独立分母汇总表 stat_keyword_dimension_totals（迁移 0020），支持按单一成果类型 type（默认 paper）、年份闭区间 year_from/year_to、topic_ids（0..=20 项，自动向下展开子领域）、organization_ids（0..=20 项，自动沿 merged_into_id 递归汇聚已合并历史机构）、data_scope、排序方式 sort_by（total 区间总频次 / latest 最新年度频次 / growth 平滑增速分 (latest + 5) / (prev + 5)）以及 top_n（1..=50，默认 20）进行多维交叉洞察。当 sort_by="growth" 时，服务端按区间总成果量施加动态最新年最小样本门槛 clamp(total_achievements / 1500, 3, 80)，过滤偶发低频长尾词造成的虚假暴涨。

3. 词形清洗归并、连续年度补零与五态趋势标签：

   - 词形归并与检索联动：聚合读取时经 keyword_hygiene 自动剔除无学术区分度的泛化停用噪声词，并将大小写差异、英文单复数、连字符变体与中英文标准缩写归并为统一规范词键；每个洞察条目同时输出频次最高的原始主词 keyword、规范展示标签 display_label 以及按频次降序排列的全部等价原始词数组 query_terms（前端点击热词卡片时可携带等价词精准跳转至分面检索）。

   - 连续年度补零与同比趋势分类：对选定时间窗 [start_year..=end_year] 内的所有自然年生成无断点的连续 series（当年无命中显式补 count=0, share=0.0，支撑前端 SparklineSvg 准确绘制趋势曲线）。对比最新年 latest_count 与上一年 prev_count 计算同比增速 yoy_growth 并赋予五态趋势标签 trend_tag：上年为 0 且当年 > 0 标为 emerging（新兴）；同比增速 $\ge 35\%$ 标为 surging（激增）；$10\% \le$ 增速 $< 35\%$ 标为 rising（上升）；增速 $\le -15\%$ 标为 cooling（回落）；其余标为 steady（平稳）。

   - 独立覆盖率分母与下架一致性：机构或学科过滤下的 total_achievements 与 keyword_coverage 严格取自包含无关键词成果的 stat_keyword_dimension_totals（严禁用各热词频次之和倒推分母）；当存在未消费的 priority=1 下架紧缩事件或统计分代处于 rebuilding 状态时，接口统一返回 503 VIEW_REBUILDING（AC70）。

运行配置与验收

DI24 上线配置及缺失降级行为

| 配置域 | 必须注入的核心参数 | 缺失、未就绪或失效时的确定性行为 |
| --- | --- | --- |
| 应用与权威持久层 | PUBLIC_BASE_URL（生产为 https://share.ubaa.top）、PostgreSQL 连接参数与连接池/语句超时（DB_MAX_CONNECTIONS、DB_STATEMENT_TIMEOUT_MS）、RustFS/S3 私有桶（share-raw-sources、share-claim-proofs）、OpenSearch 地址与索引名、应用会话密钥 | 数据库不可达时公开就绪探针 GET /api/v1/health 返回 503 DATABASE_UNAVAILABLE（retryable=true），写请求拒绝执行；全局请求超 API_REQUEST_TIMEOUT_SECS（默认 60 秒）统一返回 503 REQUEST_TIMEOUT。 |
| 邮件渠道（SMTP / Mailpit） | SMTP 主机、端口、TLS 开关、发件人身份、密钥引用（SMTP_PASSWORD / SMTP_SECRET_REF）与公开回调基址 | /api/v1/capabilities 与 /api/v1/health 中 registration=false、claim_email=false；调用注册、重发激活、找回密码或机构邮箱挑战返回 503 CHANNEL_UNAVAILABLE；已登录账号的站内通知与人工核实认领照常可用。 |
| ORCID 官方认证 | ORCID_CLIENT_ID、密钥引用、预登记 HTTPS ORCID_REDIRECT_URI、生产/沙箱环境标识 | 能力探针标记 claim_orcid=false，前端认领页自动隐藏 ORCID 按钮并引导机构邮箱或人工核实；直接请求 ORCID 启动接口返回 503。 |
| 外部学术数据源（OpenAlex / The Lens） | OPENALEX_API_KEY（OpenAlex 论文与科研项目库）、LENS_API_KEY（The Lens 专利库）秘密引用及已登记允许主机清单 | 对应凭据缺失或空白时该数据源无法启动在线扩量任务，离线公开文件导入（haidian_public_files）与内置归档种子导入不受影响。 |
| AI 消歧与语义向量模型 | AI_API_URL/AI_API_KEY/AI_API_MODEL（兼容 LLM_* 回退别名）、AI_THINKING_MODE、AI_GOVERNANCE_MAX_TOKENS 及 EMBEDDING_API_URL/EMBEDDING_API_KEY/EMBEDDING_MODEL | GET /api/v1/admin/ai/governance/overview 如实返回 llm.configured=false 或 embedding.configured=false；share-collector 自动跳过外部模型调用，仅运行零成本 Layer 0 确定性规则消歧，不阻塞常规 ETL 入库与人工案件裁决。 |
| 出网安全与代理禁令 | 每个数据源预登记的 allowed_hosts HTTPS 域名白名单 | 正式环境一律直连目标 API，严禁配置或自动切换规避网络访问限制的代理；遇连接阻断或验证码页保留真实失败错误码，无法直连的数据源保持 disabled。 |
| 初始管理员与维护模式 | 至少两名独立 active 管理员账号、set-admin-role 引导审计、MAINTENANCE_MODE 开关 | 仅一名管理员时自审回避守卫照常拦截并提示需第二名管理员；开启维护模式时能力探针返回 maintenance=true 并关闭新注册与新认领验证通道。 |
| 隔离压测与模拟环境 | 独立数据库（如 share_wave3_bench / SHARE_DISPOSABLE_TEST_DB）、模拟数据源与本地 Mailpit/ORCID 测试替身 | 与生产真实账号及 data_scope='real' 门户严格物理或逻辑隔离，测试替身严禁在生产入口签发控制权证明。 |

所有敏感凭据一律通过宿主机 systemd 环境文件或部署平台机密变量注入，数据库 data_sources.credential_ref 仅保存如 env:OPENALEX_API_KEY 的符号引用。应用日志、错误响应、前端构建产物与 Git 版本库严禁出现任何明文密钥、口令、Cookie 或私钥。

DI25 容量与性能目标

既有 NFR01、NFR02 和认领规模验收规范继续有效：最终容量基准集不少于 100 万条清洗去重、可展示且可检索的规范成果实体（论文 950,000、专利 30,000、科研项目 15,000、获奖 5,000，由 gen-dataset --generate-cr02 确定性生成并显式标记 simulated），与线上生产站约 9.3 万条真实多源学术成果（real）分别独立统计报告，严禁混称“百万真实采集”。

在应用与数据服务合计 16 vCPU、32 GB 内存、SSD 与独立压测客户端的计划基准环境中，采用冻结的 1,000 条查询集，经 5 分钟冷缓存诊断、10 分钟预热和 5 分钟升压后，在 200 VU 连续 30 分钟稳态（无思考时间、每 VU 最多 1 个在途请求，检索/详情/门户/预计算统计按 60% / 20% / 10% / 10% 混合）下满足：P95 分别 $\le 2 / 1 / 1 / 3$ 秒，P99 分别 $\le 5 / 2 / 2 / 5$ 秒，总体与逐类失败率 $< 1\%$，有效吞吐 $\ge 100\text{ RPS}$（10 秒客户端超时计入失败并在全请求延迟分布中按 10 秒下限单列截尾）。

500 VU 过载探索与 120 秒恢复窗口、单门户 100 路认领并发批准（1 成功 + 99 个 409 + 1 有效绑定 + 100 条尝试审计 + 同键零副作用重放）以及 10,000 条输入分 10 批 1,000 条事务重放与断点恢复，均须在同一权限、幂等与可见性核对守卫全开的前提下执行，严禁为刷高只读吞吐而关闭鉴权或逐页下架核对。

DI26 数据保留与备份恢复

原始来源记录（source_records 与私有桶归档）、规范实体版本、来源映射、可逆消歧决策账本（governance_decisions / governance_decision_effects / contribution_history）与操作审计日志（audit_logs）至少保留 365 天。超出保留期的历史归档清理须经管理员显式执行维护任务并留存审计，后台周期自洁绝不静默删除来源依据或审计历史。

认领申请、归属争议与个人信息异议提交的身份核实材料正文在结案或撤回 30 天后清除，仅保留最小化审核结论、校验摘要、时间戳与处理人标识；未决申请超过 90 天进入后台提醒，不自动删除仍在审材料。邮箱验证码、账号激活令牌、密码重置令牌及 ORCID OAuth state 在一次性消费或到期后立即失效，其哈希摘要最多保留 24 小时用于防重放审计。

生产与持久环境每日执行一次完整数据库压缩备份并校验完整性（scripts/deploy/backup_db.sh 执行 pg_dump | gzip 及 gzip -t 校验后原子落盘，支持滚动保留策略；目标 RPO 24 小时、RTO 4 小时）。OpenSearch 检索索引、分区统计汇总表与 Team Atlas 超图星图均可由 PostgreSQL 权威库确定性全量重建。正式大版本迁移前须在隔离库执行恢复演练，核对规范成果 UUID 集合、分类计数、active 门户绑定唯一性、未决工单及采集游标水位；若备份时间点之后发生过密码重置、账号禁用或门户绑定撤销，恢复上线前必须重放安全撤销审计或强制清空全部活动会话并冻结门户编辑待核对，严禁使已撤销的旧权限因回滚备份而复活。

DI27 运维可观察性与服务失败处理

公开健康就绪探针 GET /api/v1/health（get_health）实时向 PostgreSQL 权威库执行 SELECT 1 探活并返回数据库状态及当前 5 项功能通道就绪布尔开关（registration、claim_email、claim_orcid、claim_manual、maintenance）。管理后台运行总览、采集台、AI 治理台与目录运维台完整暴露：各数据源最近成功时间、采集任务四类计数/隔离原因/预估总进度、统一待审批队列积压数、AI 消歧四类成果署名覆盖率/脏桶与失败桶数/当日亚分模型账单、邮件投递死信数以及带 request_id 串联的全量审计日志。

计划采集任务超过应执行时刻 24 小时未完成或同一数据源连续 3 次任务失败时，标记来源 stale 时效告警；前端界面如实展示快照生成时间与数据覆盖范围，绝不将滞后快照包装成“实时外部同步结果”。上游外部 API、模型网关或邮件服务器故障时，公开读服务继续基于最近已发布权威数据与快照正常响应，绝不伪造写入或外部采集成功。

DI28 验收组织与工程证据

系统验收按四层推进：① 数据清洗、标题术语补提与去重消歧规则样例；② 138 项逻辑操作的契约、状态守卫、利益回避与权限测试；③ 并发锁竞争、事务级可逆 undo、进程重启释租、游标断点恢复与慢依赖防雪崩测试；④ 生产真实多源联调冒烟与百万级容量压测归档。acceptance.json 统一管理 AC01—AC71 共 71 项具体验收场景（衔接 AT01—AT16），每项场景据实标记验证状态（如 not_executed、module_verified、integrated_verified、prod_verified；凡非 not_executed 状态必须附带真实可核查的测试源码或运行记录 evidence_ref，严禁把规范预期结果直接抄作实测通过）。

核心清洗消歧（share-mod-etl）、检索排序与投影（share-mod-search）、统计洞察与团队聚类（share-mod-stats）模块配备高密度单元与集成回归测试，覆盖率报告必须与实际 Git 提交对应并如实披露核心算法文件与外围传输/CLI 包装层的真实覆盖分布。Agentic Coding 交付物完整留存规范-代码映射表、五类代码智能体应用记录、原始提示词及 AI 产出经人工审查修正的真实案例（汇总于 Agentic 资产目录）。

DI29 架构实现与环境边界

在严格满足本目录 DI01—DI36 可观察业务规则、错误码、状态机与容量一致性目标的前提下，具体技术栈、物理表索引优化、进程内缓存策略、WebGL 图布局管线与宿主机部署拓扑由系统架构（Architecture 2.0，ADR01—ADR13）决策并记录权衡依据。第三方商业 SMTP 长期配额、公网 ORCID 生产客户端审批及 16 vCPU / 32 GB 独立压测机排期属于运行环境与验收资源事项，按 DI24 优雅降级与隔离实测分步推进，不虚构未发生的外部签核或用户访谈。

DI36 生产混合部署、幂等增量迁移、压测套件与周期自洁

本条于 2026-12-26（基线 3.0）正式确立，规范线上生产站点 https://share.ubaa.top 的真实运行拓扑、零死锁增量数据库迁移、原子回滚发布、后台周期自洁与全栈压测验证机制（对应迁移 0014—0020 与架构决策 ADR11、ADR12）。

1. 生产混合部署拓扑（宿主机 Nginx + systemd 原生二进制 + Docker 持久化数据层）：

   - 为在单机资源约束下消除多层容器网络转发与 JVM/运行时重复内存开销，生产环境（Ubuntu 主机，域名 https://share.ubaa.top）采用混合部署架构：宿主机 Nginx 负责 HTTPS TLS 终止、前端构建产物 frontend/dist 静态托管及 /api/v1 反向代理；宿主机 systemd 直接托管并守护 3 个 Rust Release 原生服务进程——share-api（HTTP 服务，配无锁 Bytes 缓存与 128 连接复用池）、share-collector（etl_pool(8) + ai_pool(32) 双连接池采集与 AI 治理守护进程）与 share-projector（6 协程异步投影守护进程：OpenSearch v2 投影、分区统计合并、认领到期维护、异步邮件通知、team_atlas_worker 星图预计算、housekeeping_worker 周期自洁），同时同步安装核心运维 CLI 二进制；Docker Compose 专职托管有状态基础设施容器（PostgreSQL 17 设 jit=off 并针对高频更新表配置激进 autovacuum、OpenSearch 2.18 双分片瘦身 *_v2 索引、RustFS S3 兼容私有对象存储、Mailpit）。

2. 停 Worker 幂等增量 SQL 迁移与原子回滚流水线：

   - 数据库演进严格锁定 0001_initial_schema.sql 不做回改，所有新增表、列与性能索引统一按四位递增序号编写 0002—0020（及后续 0021+）SQL 迁移文件（现行 Schema v2.20，共 20 份迁移、69 张物理表）。每份增量迁移脚本必须具备完全可重入幂等性（统一使用 CREATE TABLE/INDEX IF NOT EXISTS、ALTER TABLE ... ADD COLUMN IF NOT EXISTS 与系统目录存在性检查）。

   - GitHub Actions 持续集成（ci.yml：自动执行文档链接与契约双射校验、全新 PostgreSQL 17 容器按序执行全部 0001—0020 迁移与 verify_schema_v2.sql、cargo clippy -- -D warnings、全工作区测试、前端 gen:api 零漂移校验与构建）与持续部署（deploy.yml 调用服务端 scripts/deploy/server_apply.sh）遵循严格原子顺序：① 若本次包含迁移变更，先执行 systemctl stop share-collector share-projector 触发优雅停机与 SIGTERM 租约主动释放，彻底避免后台长事务与 DDL 锁表冲突，再按文件名顺序重放 0002+ 幂等迁移；② 将线上当前前端 dist 与后端 Release 二进制备份至 .rollback/ 目录，再通过原子目录/文件替换切换新版本；③ 重启 share-api、share-collector、share-projector，轮询本机就绪接口直至全服务 active，随后从外部执行公网 HTTPS 冒烟脚本 scripts/deploy/smoke_check.sh（核验 /api/v1/capabilities、/api/v1/search/achievements 及 /、/stats、/coauthor、/console/login 核心路由 HTTP 200）；若任一环节失败，立即基于 .rollback/ 快照与 backup_db.sh 备份执行回滚（AC71）。

3. 后台周期自洁（housekeeping_worker）与高并发读写隔离：

   - share-projector 内置周期自洁协程（默认每 HOUSEKEEPING_INTERVAL_SECS=900 秒执行 run_housekeeping_tick），分批清理已过 24 小时保留期的 idempotency_records、已过期撤销的 sessions 与一次性 auth_tokens/orcid_oauth_states/claim_email_challenges、超 24 小时未被任务消费的临时上传记录、已全部成功投递且超保留窗的 outbox_consumer_deliveries/outbox_events 以及超 24 小时无业务关联的 pending 账号，保障长期运行与高并发压测后热表体积紧凑、B-Tree 索引不退化。

   - 统计重建采用 STATS_COALESCE_MS（默认 30000 毫秒）时间窗合并高频普通入库事件以降低写放大，同时对 priority=1 下架紧缩事件实行零延迟抢占刷新；OpenSearch 批量重索引（scripts/deploy/reindex_opensearch_v2.sh）采用双分片瘦身映射、多路切片与≥98% 文档数校验后再原子切换别名。

4. 零污染全栈压测与浏览器性能追踪套件（scripts/bench/）：

   - 仓库内置标准化性能验证工具链：bench_read_mix.py 执行 DI25 标准混合只读并发压测并自动校验 P95/P99 延迟预算；wave3_full_suite.py 与 wave3_isolated_stress.py 在独立本地隔离库（share_wave3_bench）与独立端口上注入慢速 SMTP 延迟、测试 32 并发登录 + /api/v1/health 连接池防雪崩、20 并发匿名隐私异议 429 限流、100 并发认领审批唯一锁竞争以及 200 VU / 500 VU 过载恢复（严禁向线上 https://share.ubaa.top 直接倾泻破坏性写压测流量）；verify_p04_ab.py 验证合著自连接优化与原证据表的精确等价性；chrome_perf_trace.mjs 通过 Headless Chrome CDP 采集核心路由真实 FCP、LCP、TBT 与长任务耗时。

覆盖与决策记录

1 审查与基线收敛目标

本文件的目标是确保平台全部已上线功能与后续验收项具备唯一、无歧义、可机器核验的业务定义，并完整记录从早期调研建模（2.0 / 2.1）、开工前收敛（2.2）到生产系统全量上线（Baseline 3.0，2026-12-26）的历次规则取舍与条款替换。模型评审意见、代码实现事实与运行实测边界在此逐一对齐，严禁任由文档停留在开工前旧口径而与真实线上代码脱节。

2 十六项功能需求全量映射（Baseline 3.0）

| 需求 | 业务说明及现行适用 DI 规则 | 代表性核心逻辑操作（全集共 138 项） | 补充验收场景（共 71 项） |
| --- | --- | --- | --- |
| FR01 账号权限 | DI01—DI04：账号状态、邮箱激活、密码重置、5 会话上限、Cookie+CSRF，以及 CLI 首任引导 + 后台接口双轨管理员角色治理（防自降权与末位管理员保护） | register / activate_account / login / set_account_status / set_admin_role / set_account_role | AC01—AC04、AC34、AC36、AC47、AC62、AC71 |
| FR02 采集任务 | DI07—DI09：四大生产主力源（OpenAlex / Awards / Lens / 公开文件）及扩展源准入、外部实体联想、规模预估 estimated_total、文件预览、停止与父子续跑 | save_source / set_source_status / lookup_collection_entities / estimate_collection_scope / create_collection_task / stop_collection_task / resume_collection_task | AC05—AC07、AC32、AC35、AC40、AC54 |
| FR03 数据清洗 | DI05—DI09：四类成果主标识与日期精度、缺词成果确定性标题术语受控补提（kw-v2）、AI 获奖公报辅助抽取、坏行隔离与四类计数对账 | upload_import_file / preview_import / ai_extract_awards / get_collection_task_records / resolve_review_case | AC06、AC08、AC32、AC37、AC40 |
| FR04 去重消歧 | DI10、DI13—DI14、DI33：来源映射、中英双语确认汉字名优先、Layer 0 规则快路径 + 向量/LLM 受控消歧、亚分预算护栏与一键事务级 undo | trigger_ai_governance_sweep / list_ai_governance_cases / decide_ai_governance_case / undo_ai_governance_decision / link_contributor / merge_achievements / merge_scholars | AC08—AC09、AC21—AC24、AC44、AC53、AC63—AC65 |
| FR05 领域分类 | DI07、DI15：预置 26 个 OpenAlex 一级学科与教育部 2022 参照词表、映射审批退役版本化及存量异步重分类 | list_topics / save_topic / save_classification_mapping / approve_classification_mapping / retire_classification_mapping / reclassify_records | AC10、AC45 |
| FR06 检索 | DI20—DI21、DI35：双模式公开发现首页、精确置顶 + 加权 BM25 排序、滚动 PIT 快照游标与逐页权威库下架核对 | get_public_home_overview / search_achievements / search_scholars | AC11—AC13、AC43、AC46、AC52、AC70 |
| FR07 成果详情 | DI06、DI11：四类成果专属字段、专利多公开版本、项目年度资助、下架通用 404 及合并/拆分公开更正说明 | get_achievement / set_publication / reject_candidate | AC08、AC12、AC21—AC22、AC41、AC46 |
| FR08 学者门户 | DI10、DI12、DI14、DI32：门户公开建立、分类型成果检索、合并重定向、拆分未认领初始化及个人信息异议隐藏门户 | get_scholar / get_scholar_portal / list_scholar_achievements / split_scholar / submit_privacy_request | AC09、AC13、AC23—AC24、AC55、AC60 |
| FR09 门户认领 | DI18、DI31—DI32：关联材料与多门户理由、机构邮箱挑战/ORCID OAuth/管理员人工核实三渠道、双版本联动与未决撤回 | create_claim / request_email_challenge / verify_email_challenge / start_orcid / complete_orcid / record_manual_proof / supplement_claim / withdraw_claim | AC14—AC18、AC42、AC57、AC59 |
| FR10 认领审核 | DI18—DI19：非本人回避、7 天有效控制证明核验、唯一 active 绑定锁竞争、100 路并发保护与站内/邮件异步通知 | list_admin_inbox / decide_claim | AC16—AC18、AC30、AC34、AC61 |
| FR11 成果维护 | DI12—DI13、DI32—DI33：门户简介/领域/排序即时编辑、主动解除绑定、门户疑似成果本人确认/拒绝、成果补录与字段更正送审 | edit_portal / release_binding / list_suggested_contributions / respond_suggested_contribution / save_submission / decide_submission / save_correction / decide_correction | AC19—AC20、AC34、AC48、AC56、AC65 |
| FR12 统计分析 | DI22、DI34—DI35：机构角色全计数竞赛排名、学科父级并集分布、多维清洗关键词趋势洞察（词形归并、补零、五态标签）与首页概览 | get_statistics / get_keyword_insights / get_public_home_overview / get_collaboration_overview | AC26—AC27、AC33、AC51、AC66—AC67、AC70 |
| FR13 合作路径 | DI23、DI34：离线/实时合作团队聚合超图（Team Atlas）、学者 1.5 跳子图、确定性 BFS 最短路径、轻量多跳直连路径与跨团/学者边论文证据下钻 | get_collaboration_teams / get_collaboration_team_detail / get_collaboration_team_edge_evidence / get_scholar_collaboration / get_collaboration_graph / get_shortest_path / find_collaboration_path / find_direct_collaboration_path / get_edge_evidence | AC28—AC29、AC33、AC66—AC69 |
| FR14 增量更新 | DI07—DI09、DI36：重叠时间窗与范围分片重拉、payload_hash 内容版本比对、单事务批次回执、游标恢复与周期自洁 | create_collection_task / resume_collection_task / reclassify_records | AC05—AC07、AC10、AC35 |
| FR15 操作审计 | DI19、DI26—DI27、DI33、DI36：全写操作与关键冲突尝试审计、AI 可逆决策流水追溯、健康探针、邮件死信重发与备份恢复 | query_audit / get_audit_log / list_ai_governance_decisions / list_dead_letters / retry_dead_letter / get_health / generate_benchmark_dataset | AC02、AC17、AC30—AC31、AC36、AC39、AC62、AC71 |
| FR16 冲突治理 | DI11—DI15、DI32—DI33：字段级人工覆盖/清除、结构化治理异议、成果/学者/机构合并拆分、归属争议裁决、个人信息异议与 AI 决策撤销 | set_manual_override / clear_manual_override / submit_governance_issue / merge_organizations / split_achievement / decide_ownership_dispute / decide_privacy_request / undo_ai_governance_decision | AC20—AC25、AC34、AC38、AC49—AC50、AC55、AC58、AC60、AC64 |

机器可检查的需求覆盖映射见 coverage.json 与 operations.json。UC01—UC12 十二个核心用例均具备完整操作入口；SP01—SP05 核心算法规范与本目录 DI01—DI36 共同生效。全仓 138 项逻辑操作（135 项 HTTP 接口 + 3 项 internal_only 内部契约操作） 精确映射至 8 个后端业务模块 crate 与 2 个前端工作区，并配套 8 个后端模块 CLI。

3 十项非功能需求映射

| 原编号 | 设计输入规则与验收核验依据 |
| --- | --- |
| NFR01 性能 | DI21、DI25、DI34—DI36 及规模验收规范；Wave 0—3 无锁缓存、滚动 PIT 池、分区统计合并及 scripts/bench/ 压测套件。 |
| NFR02 数据规模 | DI07、DI25；四层数据集（487 真实种子 / 1 万演示闭环 / 线上 https://share.ubaa.top 约 9.3 万真实多源成果 / gen-dataset 100 万 CR02 压测集）。 |
| NFR03 权限安全 | DI01—DI04、DI17—DI18；Cookie+内存态 CSRF、双轨管理员角色防自降权与末位保护、利益回避、AC01—AC04、AC14—AC18、AC34、AC62。 |
| NFR04 数据可靠性 | DI09、DI26、DI33、DI36；单事务批次回执、90s 租约与 SIGTERM 主动释租、可逆消歧账本 undo_decision_tx、AC06—AC07、AC35—AC36、AC64。 |
| NFR05 可用性 | DI24—DI27、DI36；/api/v1/health 实时探针、慢 SMTP 异步解耦防雪崩、第三方密钥缺失优雅降级与 .rollback/ 原子回滚。 |
| NFR06 可理解性 | DI16、DI20—DI23、DI34—DI35；双模首页导览、机构角色说明、缺失统计单列、五态热词趋势标签、超图三级证据下钻与无路径明确原因。 |
| NFR07 更新一致性 | DI09、DI21、DI34—DI36；takedown_ver（priority=1）可见性换代分离、检索与边证据逐页权威核对、首页缓存即时失效、统计与超图抢占重建（未就绪返回 503）。 |
| NFR08 数据合规 | DI07—DI09、DI32；来源许可与允许主机白名单、防 SSRF、JSONL/文本 PDF 严格校验、免登个人信息异议与隐藏门户机制（AC55、AC60）。 |
| NFR09 可测试性 | DI28；全工作区自动化单元与数据库集成测试、核心算法模块 llvm-cov 实测覆盖率追踪及 governance-eval 离线评测工具。 |
| NFR10 工程部署 | DI24—DI29、DI36；Schema v2.20（20 份幂等迁移 / 69 张表）、GitHub Actions ci.yml + deploy.yml 混合部署与 Agentic 工程证据。 |

4 DeepSeek 第一轮意见的处理（2026-10-24 历史基线记录）

原文见第一轮审查。

| 意见 | 当轮处理决定 | 原因及后续演进位置 |
| --- | --- | --- |
| DS01 账号与管理员权限不完整 | 采纳问题，分步完善 | DI01—DI03 补齐状态、激活和重置；基线 3.0 升级为 set-admin-role CLI 首任引导 + set_account_role 后台管理双轨并共享末位保护。 |
| DS02 学者与门户何时创建不清楚 | 采纳并演进 | DI10 明确强标识/人工确认发布条件；基线 3.0 通过 DI33 建立分层规则 + AI 可逆消歧闭环。 |
| DS03 成果发布与补录生命周期缺失 | 采纳并细分对象 | DI11—DI12 将草稿放在 Submission，公开 Achievement 独立管理 6 态发布状态。 |
| DS04 学者合并拆分时绑定不清楚 | 采纳并收紧 | DI14 要求被吸收者无 active 绑定、双方无未决申请/争议，新拆分门户一律初始化为未认领。 |
| DS05 人工值与分类生效不清楚 | 采纳 | DI13 字段级人工保护，DI15 新映射仅作用于新入库数据，存量须显式发起重分类任务。 |
| DS06 快照与撤权冲突 | 采纳并经 2.1/3.0 优化 | DI21 最终确立检索逐页权威核对 + takedown_ver 换代分离，仅受影响的统计/超图分片在重建期间返回 503。 |
| DS07 机构与排名口径不全 | 部分采纳并深化 | DI22 细分专利权利人/申请人与竞赛排名 Top-N；DI35 增补多维清洗关键词趋势洞察。 |
| DS08 来源映射和频率缺失 | 采纳并扩充 | DI07—DI09 确立准入、预算与 stale 标志，基线 3.0 落地四大生产主力源、26 学科与 30 高校字典。 |
| DS09 材料与申请版本缺失 | 采纳 | DI18 定义材料结构、version 与 evidence_version 双版本递增及 7 天证明到期退回规则。 |
| DS10 图展示与完整路径边界缺失 | 采纳并扩展多尺度超图 | DI23 明确 5,000 节点 / 200,000 边守卫与 200 展示节点上限；DI34 增补 Team Atlas 团队聚合超图支撑全库探索。 |
| DS11 通知失败处理缺失 | 采纳 | DI19 站内通知同事务落盘、外部邮件异步 5 次退避重试及死信重发。 |
| DS12 输入边界不完整 | 部分采纳 | DI20 年份允许 1000 起、业务输入错误统一 422；DI21 对损坏/变更/过期游标区分 400/409/410。 |
| DS13 保留、备份与部署条件未定 | 采纳并落地生产 | DI24—DI27 规定配置降级与 RPO/RTO；DI36 落地 https://share.ubaa.top 混合部署与幂等增量迁移。 |

5 第二轮至第四轮契约复核（2026-10-24 历史基线记录）

| 意见 | 最终修改 | 验收依据 |
| --- | --- | --- |
| R201/R204 复核分支与嵌套结构 | ReviewDecisionPayload、四类详情、预览行、候选及统计行均建立严格 JSON Schema。 | AC37、Schema 正反例 |
| R202 人工值写入口 | set_manual_override 与 clear_manual_override 明确字段白名单、值及回退来源记录版本。 | AC38 |
| R203 死信收件人 | 按 delivery_attempt_id 唯一锁定事件、收件人和邮件渠道，只重发当前最新死信。 | AC39 |
| R205 文件任务绑定 | 上传私有桶、30 分钟预览、SHA-256/来源/映射版本校验及单次消费。 | AC40 |
| R206 候选拒绝 | candidate/pending_review 可经 reject_candidate 转 rejected 终态，保留依据且不自动重开。 | AC41 |
| R207 人工核实状态 | 材料齐全且双版本匹配时可经 record_manual_proof 原子转入 待审核，仍须独立执行归属审批。 | AC42 |
| R208 游标例外 | 成果、学者、门户成果及边证据分页游标统一区分 400/409/410。 | AC43 |
| R209 合并选值 | 学者姓名、简介冲突必须显式选择，别名与已确认领域按确定性规则求并集。 | AC44 |
| R210 映射退役 | retire_classification_mapping 独立退役转换；保留历史追溯，禁止新任务选用。 | AC45 |
| R211 公开输出 | PublicAchievement / PublicScholar 严格剥离账号 ID、私有证明与内部治理备注。 | AC46 |
| R212 必填与对象定位 | 每项操作区分必填与可选输入，新建 expected_version=0 与更新 >=1 边界明确。 | AC47—AC48 |
| R213 治理提案回读 | 保存原始 proposal 与 decision_payload，向合格管理员完整回读、对提交人自动裁剪。 | AC49—AC50 |
| R214 热词 rank | 必填竞赛排名名次及固定 Top-N 截断边界。 | AC51 |
| R215 查询模式 | SearchQuery.mode 必填且按端点严格校验，错配返回 422。 | AC52 |
| R216 无冲突合并 | 无冲突时接受空 field_choices={}，存在冲突字段时必须逐项指定。 | AC53 |
| R217 来源初始状态 | 所有新增数据源初始一律 disabled，显式启用并通过准入校验后方可运行任务。 | AC54 |

原始评审提示词、答复与采纳记录见协作记录。

6 设计输入现行结论（Baseline 3.0）

截至 2026-12-26（Baseline 3.0），统一设计输入共包含 36 条设计输入规则（DI01—DI36）、138 项逻辑操作（135 项 HTTP 接口 + 3 项 internal_only 内部操作）、8 个后端模块 CLI、170 个契约输入字段、200 个结构化 Schema 定义 与 71 项具体验收场景（AC01—AC71）；原 FR01—FR16、BR01—BR10、UC01—UC12、SP01—SP05、AT01—AT16 及 NFR01—NFR10 一级编号体系保持 100% 连续。

系统已按 Architecture 2.0（ADR01—ADR13）、Schema v2.20（0001—0020 共 20 份幂等 SQL 迁移、69 张物理基表） 与 OpenAPI 3.0.0 完成全部 10 个业务模块的开发集成，并部署上线至生产环境 https://share.ubaa.top（实载约 9.3 万条真实多源高校学术成果）。71 项验收场景在 acceptance.json 中实行有据分态管理（已通过自动化模块集成测试并绑定测试源码引用的场景标记为 module_verified，需待 16 vCPU / 32 GB 独立基准环境百万级 30 分钟稳态压测归档或公网 ORCID 生产凭据联调的场景如实保持 not_executed）。具体实现与关闭核验状态见需求审查与关闭条件。

7 替换条款表

后续任何历史阶段快照、旧版课程导出物与本表冲突时，一律以本节“现行条款”为准。

7.1 2026-10-24 至 2026-12-01 历史演进替换条款

| 日期 | 被替换的早期表述 | 当轮替换后的条款 | 变更原因 | 同步影响范围 |
| --- | --- | --- | --- | --- |
| 2026-10-24 | AT01“注册后直接登录” | DI02 注册创建 pending 账号，完成一次性邮箱激活后方可登录 | 补齐真实账号激活生命周期与防滥用限流 | SRS AT01、DI02、AC01 |
| 2026-11-17 | DI21（2.0）“任何可见性变化使全站公共快照失效返回 410；索引追上前新查询返回 503” | DI21 检索按页向权威库逐项核对移除已下架对象；仅受影响的统计/合作图分片在重建期间返回 503 | 全局快照连坐失效会导致日常治理下架时全站检索不可用 | SRS NFR07、SPEC SP03、DI20—DI23、AC12、AC33、ADR04 |
| 2026-11-17 | DI21“固定快照物化首次查询的完整 ID 顺序” | 允许采用 OpenSearch Point-in-Time（PIT）加 search_after 实现快照分页，不强制物化 ID 表 | 百万规模下逐查询物化完整结果集在内存与延迟上不可行 | SPEC 4.3、ADR04、ADR07 |
| 2026-11-17 | 未定义自然人异议与解绑退出机制 | 新增 DI32 个人信息异议（hide_portal/correct_profile/other）、门户所有者主动解绑与多门户认领理由说明 | 满足《个人信息保护法》公开个人信息异议权与门户权限安全退出需求 | SRS BR02/NFR08、DI06、DI32、AC55—AC57、AC60 |
| 2026-12-01 | SP03 等级 1 内部采用无 IDF 的词项覆盖率公式 $R = 5M_t + 3M_k + 2M_a + M_v$ 与定制脚本评分 | 保留精确规范 DOI（等级 3）与完整规范题名（等级 2）置顶及确定性决胜序；等级 1 改用 OpenSearch 字段加权 BM25（title^5, keywords^3, author_names^2, venue^1） | 解决常见词/专有词区分力不足并消除百万级 script_score 性能瓶颈 | SPEC SP03、DI20、ADR07 |
| 2026-12-01 | DI20 承诺检索 total 跨未读页实时精确扣减下架数；统计首版强制构建多维内存立方体 | 保留逐页权威核对（零下架泄露），明确 total 为首次查询时刻索引命中总数；统计基于 PostgreSQL 预聚合汇总表与增量重建演进 | 消除索引异步窗口内跨未读页 total 语义悖论，降低单机内存占用 | DI20—DI21、AC12、ADR04、ADR05 |

7.2 2026-12-26 基线 3.0 替换条款表

| 日期 | 被替换的旧禁令或过时口径 | 现行 Baseline 3.0 权威条款 | 替换原因与工程依据 | 同步修改文件 |
| --- | --- | --- | --- | --- |
| 2026-12-26 | DI01 / DI03 / SRS FR01 / SPEC SP04：“后台页面均不提供角色授予功能，管理员角色仅由部署维护者通过命令行授予或收回” | 双轨管理员角色治理（DI01）：普通注册仍严禁自授管理员；支持 set-admin-role CLI（首任管理员引导与应急恢复）+ 管理后台接口 POST /api/v1/admin/accounts/{account_id}/role（set_account_role）双轨授予或收回角色，共享数据库串行守卫（严禁自改角色/防自降权、严禁剥夺或禁用末位 active 管理员），变更后同事务吊销目标全部会话并写审计 | 生产多管理员日常运维与权限交接需受控后台界面支撑，且后端 share-mod-auth 与前端 AdminUsersView.vue 已完整实现并通过集成测试（AC62） | 01-业务范围与账号权限.md、04-交互与业务操作.md、01-SRS.md、02-SPEC.md、03-需求模型与追踪矩阵.md |
| 2026-12-26 | 00-设计输入 / DI08 / DI22 / SRS AT03 / SPEC SP01 C10 & SP05 6.1：“一期仅使用来源明确提供的关键词数组，缺失保持空列表，不从题名自动提取关键词” | 来源关键词优先 + 缺词成果确定性标题术语受控补提（DI08 / kw-v2）：来源已提供关键词时始终优先采用（kw-v1）；对天然无源关键词的专利、科研项目、获奖及无源关键词的中文论文，启用固定跨学科专业术语词典（≥350 专业术语 + 37 边界敏感缩写，Aho-Corasick 左起最长匹配 + 技术短语剥离、剔除行政套话，最多 5 项，支持 backfill-keywords CLI 回填）受控补提；仍严禁以学科标签冒充关键词或用 LLM 自由幻觉生成无依据词汇 | 真实专利（Lens）、项目与获奖公报源天然无独立 keywords 字段，不补提将导致三类成果热词统计全空；固定词典确定性抽取既保证零幻觉可重放，又支撑全类型热词洞察（ADR13） | 00-设计输入与阅读顺序.md、02-数据字典与来源接入.md、05-检索统计与合作网络.md、01-SRS.md、02-SPEC.md |
| 2026-12-26 | DI10 / DI14 / SRS FR04 / SPEC SP02 3.2：“任何软分数都不直接触发作者合并；两个不同可靠 ORCID 一律视为绝对硬冲突；仅靠管理员逐条手工消歧” | AI 自主可逆消歧治理体系 v4/v5（DI33 / sp02-v3）：保留“不凭单纯裸姓名合并”与“门户 active 绑定防覆盖”底线，升级为：① Layer 0 零 Token 确定性快路径（6 类 scholar_name_keys、单机构无污染 ORCID 汇聚、污染 ORCID 自动剥离）；② 语义向量 + LLM N-choose-1 判定（对同机构同名高共著但持多 ORCID 的学者对送复核研判而非机械排斥，受双置信度阈值与 cost_nano_cny 亚分日预算护栏约束）；③ 门户疑似成果学者本人一键确认/拒绝；④ 基于 governance_decisions + governance_decision_effects + contribution_history 的事务级一键无损撤销（undo_decision_tx）与 disambiguation_exclusions 排斥锁 | ~9.3 万多源真实成果存在数万条未决跨源署名，纯手工逐条点击不可扩展；通过分层快路径、预算护栏与 100% 事务可逆账本实现了高覆盖率与零不可逆误并风险的统一（ADR09、AC64—AC65） | 02-数据字典与来源接入.md、03-发布与治理规则.md、04-交互与业务操作.md、01-SRS.md、02-SPEC.md |
| 2026-12-26 | 旧契约与文档中分裂的规模数字（“2.0/2.1/2.2 基线、45 张表、95/96/97 项操作、54/59/60 项 AC”）及已废弃的手工批跑写操作 create/cancel/retry_ai_governance_run（旧 AC64、AC65） | Baseline 3.0 唯一精确口径：Schema v2.20（20 份迁移 / 69 张物理表）、OpenAPI 3.0.0（138 项逻辑操作 = 135 HTTP + 3 internal_only）、8 个模块 CLI、36 条 DI 规则（DI01—DI36）、71 项 AC（AC01—AC71）；清退 3 条旧 AI 批跑写路由（保留 /admin/ai/runs* 3 条只读历史查询），纳管 9 条 AI v5 与门户建议路由、/api/v1/health 及 /api/v1/collaboration/path，原地重定义 AC64、AC65 并新增 AC70、AC71 | 彻底消除跨目录数字撕裂与指向已删除死路由的失效验收项，恢复契约源到 OpenAPI 与前端 TS 类型的 100% 自动化双射 | 00—10 全部设计输入正文、2-modeling/01—04、contracts/*.json、openapi.json |
| 2026-12-26 | 合作网络仅定义单层 5,000 节点学者子图；首页仅单一搜索框；部署文档仅描述纯容器规划态且 validate_design_input.py 锁死全部 AC 为 not_executed | 新增 DI34（Team Atlas 团队聚合超图、三档实时聚类、Sigma.js v3 WebGL + WebWorker 与三级证据下钻）、DI35（双模式发现首页概览 home-overview 与多维关键词趋势洞察 keyword-insights）、DI36（https://share.ubaa.top 混合部署、停 worker 幂等增量迁移、.rollback/ 原子回滚、压测套件与 housekeeping 周期自洁）；AC 校验支持带 evidence_ref 的有据分态核验 | 完整纳管已上线生产系统的核心可视化、性能与运维架构能力（ADR10—ADR13），据实记录自动化验证证据并保留未执行压测归档边界 | 02、04、05、06、08、09、10、models/*.puml |

结构化数据与操作载荷

DI30 结构、必填与字段选择

结构化载荷定义文件 payload-schemas.json 采用 JSON Schema Draft 2020-12 规范（共 200 个 $defs 类型定义），与输入字段契约 fields.json（170 个规范输入字段）、响应对象契约 responses.json 及统一 HTTP 接口契约 openapi.json（OpenAPI 3.1.0，info.version: "3.0.0"）保持严格同步。除原始采集载荷容器（raw_fields / payload 及采集任务动态过滤 scope）显式允许保留外部来源键值对之外，全部外部 HTTP 请求 JSON 对象一律强制拒绝未知字段（Rust #[serde(deny_unknown_fields)] / additionalProperties: false）。公开读接口统一采用 PublicAchievement 与 PublicScholar 裁剪模型，严禁泄露内部 bigint 主键、账号 ID、私有控制证明、内部复核备注或字段决定人账号。

操作契约 operations.json 逐项规定全部 138 项逻辑操作（135 项 HTTP 接口 + 3 项 internal_only 内部操作） 的必填参数（required_inputs）与可选参数（optional_inputs）。新建 source、topic、mapping、submission、correction 时不传目标对象 ID 且 expected_version=0；更新已有实体时必须传入目标小写 UUID 且 expected_version >= 1。跨对象写事务（如成果/学者/机构合并、认领审批、归属争议撤销）在同一数据库事务内同时校验涉及的全部实体版本。信息更正单必须明确 target_type、target_id 与 target_version；管理员人工控制核实（record_manual_proof）同时校验认领申请的 version 与 evidence_version。

通过语法级 Schema 校验后，服务端必须继续执行以下领域不变式守卫：

1. 四类成果与日期/金额不变式：外层成果 type 必须与 type_details.type 一致；全部引用 UUID 真实存在且当前调用者有权访问；年份过滤不超过当前年加 1 且 year_from <= year_to；科研项目 start_on <= end_on，资助金额 amount 与币种 currency 必须同时有值或同时为 null；未知日期统一存 null，严禁伪造 01-01；专利仅允许发布具备可核实授权依据且 granted_on 非空的申请实体（granted_on 缺失的候选停留在待复核），局别代码允许 CN、US、EP、WO 等来源标识而不把地区专利局伪称为主权国家，CN 申请号规范为 12 位数字加点号加校验位（数字或大写 X），US 申请号去分隔符并完整保留前导零。

2. 角色与关系绑定：机构角色与成果类型严格绑定（论文 affiliation、专利 applicant/rightsholder、项目 host/implementer、获奖 completing_organization）；人员贡献角色按类型限定（论文 author、专利 inventor/individual_applicant/individual_rightsholder、项目 principal_investigator/participant、获奖 recipient）。人员身份未消歧时保留 raw_name 且 scholar_id=null；机构无法命中规范字典时 organization_id=null 并保留原始名称，统计时归入 unknown_organization_count。

3. 白名单字段补丁与合并拆分载荷：FieldPatch.field_name 仅允许成果 title、statistical_year、type_details 中的非主标识说明属性、keywords，以及学者 name、aliases、biography，且 current_value 必须与当前生效值一致；主标识、人员署名、机构归属、学科分类、权限和发布状态严禁通过通用补丁修改。人工字段覆盖（set_manual_override）共用该白名单，source 选择必须指向真实关联且含该字段的 SourceRecord 版本。成果与学者合并在无冲突字段时允许传空对象 field_choices={}，有冲突字段时必须逐项显式指定（学者合并 aliases 取标准化去重并集并保留未选中旧姓名，topic_ids 仅合并已确认领域）；拆分分组必须覆盖全部关联来源记录或署名映射且互不重叠（下标从 0 开始）。

4. 专利版本、获奖命名空间与传统复核决定：PatentDetails 同时携带申请主体与 publication_versions 数组（含 office、publication_number、可空 kind_code、published_on 及精度、is_grant），多公开版本绝不重复计成果数。AwardDetails 保存 issuer、announcement_date、release_status 与 identifier_type（缺少官方编号时局部序号只存 local_sequence，不得冒充 official_entry_id）。ReviewDecisionPayload.decision 必须与外层操作参数一致，ReviewCandidate 必须结构化返回命中字段、冲突字段与来源证据。

5. 统计、首页概览、热词洞察与多尺度合作图谱载荷（Baseline 3.0 扩展）：

   - get_statistics 返回行以 kind 区分 institution_ranking、topic_distribution、keyword_trend（KeywordTrendRow.rank 必填，采用 1, 1, 3 竞赛排名）；get_public_home_overview 返回真实公开数据的 7 板块聚合对象；get_keyword_insights 接受 sort_by（total / latest / growth）与 top_n（1..=50），每个条目输出 keyword、display_label、query_terms、连续补零 series、yoy_growth 与五态 trend_tag（emerging/surging/rising/steady/cooling）。

   - 合作网络载荷严格区分多尺度端点：get_collaboration_teams 接受 granularity（coarse/standard/fine）、max_teams（1..=3500）与 q，返回 source（atlas/realtime）、团队超图与 size_histogram；get_collaboration_team_edge_evidence 复用 AchievementPage；find_direct_collaboration_path（/collaboration/path-direct）接受顶层筛选与 max_hops（1..=6）；get_shortest_path（/collaboration/shortest-path）与兼容路由 find_collaboration_path（/collaboration/path）共用 PathRequest（graph_query.data_version 请求时为十进制正整数字符串，响应 PathResult.data_version 为整数且顶层路径边 evidence_total 与展示子图边 weight 分别建模）。

DI31 导入、角色、健康检查与 AI 可逆治理补充条件

1. 发布状态切换与候选拒绝终态：set_publication 传 published=false 仅允许将 published 对象下架为 hidden；传 published=true 允许满足全部发布守卫与利益回避条件的 candidate 学者或 pending_review 成果发布，或将复核通过的 hidden 对象恢复为 published。rejected、merged、split 均为不可通过 set_publication 恢复的状态。reject_candidate 必须填写理由，进入 rejected 后保留原始依据，同来源同内容版本重采不自动重开。

2. 复核单裁剪、结构化治理异议与数据源准入：get_review_case 对普通提交者自动隐藏 decision_payload（置 null）、其他候选实体及内部审核备注，仅向通过资格与回避检查的管理员返回完整视图。submit_governance_issue 严格校验关系动作：人员 link 必填 proposed_scholar_id、unlink 必须置空；机构 remove/replace 必填既有 relation_id、add 禁止传旧 relation_id。所有新建数据源初始状态一律为 disabled，save_source 修改配置不改变启停状态，必须经 set_source_status 通过凭据与预算核验后显式启用。

3. 检索模式、离线上传单次预览与人工控制证明时效：SearchQuery.mode 必填且与端点严格绑定（错配返回 422）。upload_import_file 只接收真实文件字节流（multipart/form-data）与 jsonl/pdf 格式声明，返回私有桶引用、SHA-256 与大小；preview_import 生成绑定上传人、文件哈希、来源版本与映射版本的 30 分钟单次有效预览（create_collection_task 运行文件型任务必传 preview_id，API 任务禁传；重复用新幂等键消费同一预览返回 409，过期返回 410）。record_manual_proof 要求 checked_at 不在未来且距核实提交不超过 24 小时，单事务写入 7 天有效证明并推进 claim_status 至 待审核（version + 1、evidence_version 不变），仍须由独立审批操作完成最终决定。

4. 死信精确重发、映射退役、双轨角色治理与健康探针：retry_dead_letter 仅允许对最新且处于 dead 状态的 delivery_attempt_id 发起重试（其余状态或历史旧尝试返回 409）。approve_classification_mapping 在批准替代映射的同一事务内将同源同目标体系的旧 approved 映射自动置为 retired。set_account_role（后台 HTTP）与 set-admin-role（CLI）均强制填写理由、禁止自改角色、禁止剥夺末位有效管理员并同事务吊销目标账号会话。GET /api/v1/health 公开无副作用执行权威库 SELECT 1 探活，返回 status="ok"、database="ok" 及与 Resp_Capabilities 同构的 5 个布尔能力字段（registration、claim_email、claim_orcid、claim_manual、maintenance）。

5. AI 自主可逆消歧与门户疑似成果建议载荷守卫（DI33 配套）：

   - PUT /api/v1/admin/ai/governance/policy 要求 6 个字段（auto_enabled、auto_link_min_confidence、auto_merge_min_confidence、daily_token_limit、daily_cost_limit_fen、max_concurrency）全部显式提交并校验数值区间（置信度 0..=1，并发度 1..=48），成功后直接返回生效策略对象。

   - POST /api/v1/admin/ai/governance/sweep 拒绝任何额外查询参数或未知请求体字段（仅接受空体或 {}），返回 202 Accepted 及 {started, running: true, reset}。

   - POST /api/v1/admin/ai/governance/cases/{case_id}/decide 区分动作守卫：link 仅适用于微簇案件且必传 target_scholar_id；merge 仅适用于双候选学者对案件；defer 仅返回更新后的案件 state，而实际生效的 link/merge/keep_separate 返回 {state, decision_id, linked}（linked 为关联署名计数整数）。

   - POST /api/v1/admin/ai/governance/decisions/{decision_id}/undo 必传布尔字段 add_exclusion 与可选 reason；当受影响实体存在不可安全逆转的后置版本修改时返回 409 及 {code: "UNDO_CONFLICT", message, conflicts}；成功时返回新生成的 undo_decision_id、恢复的署名与学者 UUID 列表及受影响成果 UUID 列表。

   - POST /api/v1/portal/suggested-contributions/{case_id}/respond 仅接受 action: "confirm" | "reject" 与可选 scholar_id，服务端强制校验当前登录会话通过 active 门户绑定唯一命中该建议案件的目标候选学者，否则返回 409/403。

实现路线图与已落地工程总结

本文记录统一设计输入从 Baseline 2.2 开工蓝图 到 Baseline 3.0 生产上线系统（https://share.ubaa.top，2026-12-26） 的模块物理边界、核心事务不变量、五波次落地演进轨迹与真实测试验证边界，作为系统持续维护和后续迭代的权威工程指南。

1 权威锁定输入与契约派生链

任何增量功能开发与缺陷修复均严格锁定并同步维护以下权威源：

1. 01-SRS.md 的 FR01—FR16、BR01—BR10、NFR01—NFR10、AT01—AT16 编号体系。

2. 02-SPEC.md 的清洗与标题术语受控补提（SP01 / kw-v2）、可逆消歧（SP02 / sp02-v3）、精确置顶与加权 BM25 检索（SP03）、认领与双轨权限（SP04）、多维统计与多尺度合作网络（SP05）规范。

3. 03-需求模型与追踪矩阵.md 的 UC01—UC12 用例与追踪关系。

4. 本目录 01—08 的 DI01—DI36（共 36 条设计输入规则）。

5. 结构化契约源 operations.json（138 项逻辑操作）、fields.json（170 个字段）、responses.json、states.json、payload-schemas.json（200 个 Schema）与 acceptance.json（AC01—AC71 共 71 项验收场景），以及由此自动派生的 openapi.json（OpenAPI 3.0.0）、operation-routing.json 和前端强类型定义。

6. 数据库物理模式 Schema v2.20（0001_initial_schema.sql 冻结基表 + 0002—0020 幂等增量迁移，共 69 张物理基表）及 系统架构 2.0（ADR01—ADR13）。

2 已落地的全栈模块物理边界

系统采用“Rust Edition 2024 Cargo Workspace（3 共享 crate + 8 业务模块 crate + 3 服务守护进程 + 8 模块 CLI）+ Vue 3.5 TypeScript 前端双工作区”模块化架构，物理边界与职责一一对应：

| 规范模块 ID（物理路径） | 落地核心职责 | 规则与规范输入 | 关键架构与并发约束 |
| --- | --- | --- | --- |
| 00-foundation（share-domain / share-core / share-storage） | 小写 public_id 强类型、统一错误信封、鉴权/CSRF/24h 幂等协议、连接池、Outbox/审计写入助手、run_housekeeping_tick | DI04—DI05、DI17、DI36、ADR01—ADR03、ADR08 | 严禁泄露内部 bigint ID；全部外部请求结构体启用 #[serde(deny_unknown_fields)]。 |
| 01-auth-sessions（backend/crates/share-mod-auth） | 注册激活、登录、5 会话上限、找回/修改密码、能力探针、账号启停与双轨管理员角色治理（15 项操作 + 2 个 CLI） | DI01—DI04、FR01、UC01、SP04 | 角色变更与账号禁用共享 lock_admin_guard 串行守卫，防自降权与末位管理员被剥夺，立即吊销目标会话。 |
| 02-collection-control（backend/crates/share-mod-collection） | 数据源准入与启停、离线 JSONL/PDF 私有桶上传与 30 分钟单次预览、采集任务创建/停止/父子续跑与明细查询（12 项操作 + enqueue-dataset CLI） | DI07—DI09、DI31、FR02、FR14、UC02 | 出网严格校验 allowed_hosts 防 SSRF；停止请求递增版本阻断旧工作进程迟到写入。 |
| 03-etl-pipeline（backend/crates/share-mod-etl） | 四类成果清洗、OpenAlex / Awards / The Lens / 公开文件适配、kw-v2 标题术语词典补提、规模预估、AI 获奖抽取、AI 自主可逆消歧 v4/v5 与门户疑似成果建议（19 项操作 + 4 个 CLI） | DI05—DI10、DI13—DI14、DI33、SP01—SP02、ADR09、ADR13 | share-collector 内置 etl_pool(8) 与 ai_pool(32) 双连接池及 90s 租约 + SIGTERM 释租；cost_nano_cny 亚分日预算熔断与全事务可逆 undo_decision_tx。 |
| 04-search-projection（backend/crates/share-mod-search） | OpenSearch v2 双分片索引投影、128 连接复用与滚动 PIT 池、精确置顶 + 加权 BM25 检索、成果与学者详情（5 项操作） | DI11、DI20—DI21、SP03、UC04—UC06、ADR04、ADR07、ADR11 | 返回检索页与门户成果前强制向权威库批量逐页核对 published 可见性，实现零下架泄露。 |
| 05-portal-claim（backend/crates/share-mod-claim） | 门户展示编辑、主动解绑、7 态认领申请、邮箱挑战/ORCID OAuth CAS/人工控制核实、100 路并发审批保护与归属争议（20 项操作） | DI12、DI18、DI31—DI32、SP04、UC07—UC09 | ORCID 换码严禁跨外部 HTTP 持有 DB 事务；active 绑定唯一索引兜底并发批准，撤销绑定不回写历史申请。 |
| 06-governance-taxonomy（backend/crates/share-mod-governance） | 26 学科与分类映射版本/重分类、30 高校机构字典与合并、复核队列、结构化治理异议、字段人工覆盖、成果/学者合并拆分、补录/更正与免登个人信息异议（44 项操作） | DI11—DI15、DI30—DI32、FR05、FR11、FR16、UC03 | 人工覆盖精确保护单字段；下架与隐私隐藏同事务发 priority=1 高优可见性事件。 |
| 07-stats-coauthor（backend/crates/share-mod-stats） | 分区增量统计投影、双模首页概览、多维关键词趋势洞察、离线 Team Atlas 星图 + 三档实时团队聚类、1.5 跳子图与 BFS/直连合作路径（13 项操作） | DI21—DI23、DI34—DI35、SP05、UC10—UC11、ADR05、ADR10、ADR11、ADR13 | 进程内无锁 Bytes 超图与版本化统计缓存；takedown_ver 推进未重建完前严格返回 503 VIEW_REBUILDING。 |
| 08-audit-ops（backend/crates/share-mod-ops） | 公开 /api/v1/health 探针、管理运行总览、5 类工单统一收件箱、站内通知、异步 SMTP 5 次退避与死信重试、审计查询与基准集生成器（10 项操作 + gen-dataset CLI） | DI19、DI24—DI28、DI36、FR15、UC12 | 慢邮件与 API 主事务彻底异步解耦；审计表只追加不可删改。 |
| 09-web-public & 10-web-console（frontend/src/features/） | 双模式公开发现首页、详情、门户、ECharts 统计与热词洞察、Sigma.js v3 WebGL + WebWorker 合作超图；认证、个人认领/疑似成果确认/隐私异议及 4 大治理管理台 | DI16、DI33—DI35、ADR08、ADR10、ADR13 | 同源 Cookie + 模块内存态 CSRF；AbortController 竞态取消；WebWorker 剥离 Vue Proxy 并支持故障自动降级主线程。 |

3 八大持久层与跨进程事务不变量

1. 权威实体与双标识隔离：69 张物理表内部采用紧凑 bigint 外键关联，对外接口仅暴露不可变小写 public_id uuid；外部来源键独立存储于 source_records、scholar_source_mappings 与 organization_source_mappings。

2. 乐观并发版本与不可变审计：所有可变业务实体维护 version >= 1，任何状态或内容修改均单调递增版本并在同事务内追加 audit_logs。

3. 数据库唯一约束兜底：大小写不敏感用户名/邮箱、来源稳定记录键、按 data_scope 隔离的学者 ORCID、单门户唯一 active 绑定、24 小时作用域幂等键与 (organization_id, name_key) 治理脏桶均由 PostgreSQL 唯一索引作最终并发防线。

4. 采集批次全原子提交：share-collector 单批次在同一数据库事务内提交规范实体、来源映射、collection_batch_receipts、四类计数、任务游标、Outbox 事件与 governance_dirty_buckets；失败时游标绝不推进。

5. 认领批准多守卫单事务：decide_claim(approve) 同事务锁定目标门户、核验 claim_status=待审核、version、evidence_version、7 天有效 ControlProof、非自审回避及零 active 绑定，原子写入绑定、决定、审计与通知 Outbox。

6. AI 消歧全可逆账本事务（DI33）：规则、AI、管理员或学者本人执行的归并/关联同事务写入 governance_decisions、governance_decision_effects（前后 JSON 快照）与 contribution_history；undo_decision_tx 在同事务内检测后置版本冲突、原子还原全部实体状态与计数并按需写入 disambiguation_exclusions。

7. 可见性换代分离与抢占重建（DI21 / ADR11）：下架或隐私隐藏写入 priority=1 高优 Outbox 事件（推进 takedown_ver），使首页概览缓存即时换代并抢占 STATS_COALESCE_MS 触发分区统计与超图重建，与高频普通入库流量解耦。

8. 周期自洁防膨胀（DI36）：share-projector 内置 housekeeping_worker 定期清理过期幂等记录、过期会话/挑战令牌、超时临时上传、已消费历史 Outbox 明细与超 24 小时无关联 pending 账号，绝不触碰规范来源证据与 365 天审计账本。

4 已完成五波次工程演进记录

1. 波次 0（公共底座冻结）：落地 0001_initial_schema.sql 初始 45 张基表、Rust Workspace 与 Vue 3 工程骨架、统一错误信封、request_id、24h 幂等组件、Cookie 会话 + CSRF 中间件、Outbox 写入器与 OpenSearch 2.18 双索引原型。

2. 波次 1（核心用户主链路与合作路径闭环）：并行交付 01 认证、02 采集控制、03 四类成果 ETL、04 精确置顶 + 加权 BM25 + PIT 检索、05 门户与 7 态认领、07 基础统计与 BFS 最短路径以及 09/10 前后端联调，打通 487 条真实归档种子端到端链路。

3. 波次 2（完整数据治理、隐私合规与 1 万条课程闭环）：交付 06 补录/更正/合并拆分/字段覆盖/分类重算/DI32 免登个人信息异议与 08 审计查询/邮件死信重发/gen-dataset，完成 10,396 条课程演示数据集全链路闭环与首批 集成验证记录。

4. 波次 3A（海淀多源真实扩量、AI 可逆治理 v4/v5 与多尺度超图）：接入 OpenAlex 论文与科研项目（Awards）、The Lens 专利与官方公开文件四大主力源，预置 26 个一级学科与 30 所高校字典，上线约 9.3 万条真实多源学术成果；通过迁移 0005—0012 交付 kw-v2 确定性标题术语受控补提、AI 自主可逆消歧引擎 v4/v5（含亚分预算护栏、一键 undo 与门户疑似成果建议，DI33）以及 Team Atlas 合作团队聚合超图与 Sigma.js v3 WebGL + WebWorker 渲染（DI34）。

5. 波次 3B（Wave 0—3 高并发性能架构、双模洞察与生产混合部署）：通过迁移 0013—0020 落地 takedown_ver 可见性分离、无锁 Bytes 缓存、滚动 PIT 池、分区统计抢占合并、大论文作者隔离、housekeeping 周期自洁、双模式发现首页概览与多维关键词趋势洞察（DI35），并通过 GitHub Actions ci.yml + deploy.yml 与 server_apply.sh 完成生产站点 https://share.ubaa.top 宿主机 Nginx + systemd + Docker 混合部署与隔离压测套件建设（DI36）。

5 实测验证证据与待执行边界（实事求是声明）

| 验证维度 | 当前已完成实测证据（代码 HEAD 2026-12-26） | 尚未完成或待归档的验收边界 |
| --- | --- | --- |
| 数据库模式与契约门禁 | 全新库顺序执行 0001—0020 全部 20 份迁移（0001 冻结基表 + 0002—0020 幂等增量迁移）生成 69 张物理基表并通过 verify_schema_v2.sql 事务自检；138 项逻辑操作在 operations.json、operation-routing.json、openapi.json 与前端 schema.d.ts 之间 100% 双射零漂移。 | 本地 docker-compose.yml 与 bootstrap_*.sh 已统一自动加载全部 0001—0020 迁移；如在存量旧数据卷上升级，只需按序重放 0002—0020 幂等迁移。 |
| 静态检查、单测与核心覆盖率 | cargo clippy --workspace --all-targets -- -D warnings 零警告通过；cargo test --workspace 全工作区数百项单元与实库集成测试 0 失败，share-collector --once 与 share-projector --once 冒烟通过；cargo llvm-cov 实测核心算法源文件达高行覆盖率（如 share-mod-search 中 lib.rs 99.44%、text.rs 96.91%、opensearch_index.rs 96.24%、projector.rs 93.79%、query.rs 93.24%、rank.rs 93.13%；share-mod-stats 中 team_clustering.rs 98.83%、collaboration.rs 98.78%、keyword_insights.rs 94.41%、statistics.rs 92.40%、collaboration_store.rs 90.00%；share-mod-etl 中 scholar_input.rs 98.05%、worker_pdf.rs 96.55%、project.rs 92.73%、paper.rs 91.59%、patent.rs 90.05%、openalex_awards.rs 87.10%）。前端 vue-tsc 类型检查与 Vite 生产构建全绿。 | 包含 CLI 入口、未挂载模拟桩的外部网络传输层与后台循环外壳在内，当前全工作区整体行覆盖率为 58.55%（etl+search+stats 三 crate 整体含 CLI/外壳为 59.77%）；如按整 crate 口径考核 80% 覆盖率，仍需为外围传输/CLI 包装层补充离线桩测试，严禁将核心算法单文件高覆盖率虚报为全仓总覆盖率。 |
| 业务验收场景（AC01—AC71） | 12 项具备完整自动化集成断言映射的场景（AC01、AC03、AC04、AC19、AC28、AC47、AC48、AC53、AC60、AC62、AC66、AC68）已绑定源码 evidence_ref 标记为 module_verified；其余功能在单元测试、模块测试与线上 https://share.ubaa.top 公网冒烟中持续运行。 | 其余 59 项 AC 在完成标准化脱敏请求/响应运行证据包归档前，在 acceptance.json 中如实保持 not_executed。 |
| 容量、并发压测与外部生产凭据 | 线上生产站稳定承载约 9.3 万条真实多源成果；scripts/bench/ 已完成本地隔离库（share_wave3_bench）慢 SMTP 防雪崩、100 并发认领锁竞争、匿名隐私异议限流与 Wave 0—3 性能优化验证；gen-dataset 已支持一键确定性生成 100 万 CR02 数据集与 1,000 条查询集。 | 在独立 16 vCPU / 32 GB 基准测试机上装载完整 100 万条 CR02 数据集连续 30 分钟 200 VU 稳态 + 500 VU 恢复的正式归档运行包、公网生产 ORCID 官方客户端回调实证及商业 SMTP 大规模送达率报告尚待独立排期执行与归档。 |

6 后续迭代与变更红线

后续任何跨模块新需求必须在 OpenSpec 活跃变更区新建立项包（既有 00—10 首批模块开发记录已归档，现行模块契约见 As-Built 规格），并严格遵守：先改 Markdown 规则与 design-input/contracts/*.json → 自动重生成 openapi.json、operation-routing.json 与前端 schema.d.ts → 新增 0021+ 幂等 SQL 迁移（严禁回改 0001—0020）→ 通过 make check-all、Clippy -D warnings、前端构建与敏感信息零命中扫描，最后按需更新课程展示快照。

需求审查与关闭条件

版本 3.0，2026 年 12 月 26 日（2.2 版为 2026 年 11 月 17 日 / 12 月 1 日，2.1 版为 10 月 27 日）。本文严格区分“规范与契约已闭环”“代码与自动化测试已落地实现”和“独立大规模基准环境运行包待归档”三层状态，确保 Baseline 3.0 全部结论真实可查、不虚报未执行项。

1 已关闭的文档、契约与基线撕裂问题

| 事项 | Baseline 3.0 收敛结果 | 核验依据 |
| --- | --- | --- |
| Markdown 与课程快照分层 | 正式 Markdown、JSON 契约、PlantUML 与 SQL 迁移作为唯一维护源；Word/PDF/PPT 提交快照集中于 docs/course/deliverables 与 dist | 课堂与提交文件、三阶段材料入口 |
| 双组协作与 Agentic 留痕 | 正式文档统一第 1 组（GPT）与第 2 组（DeepSeek）分工、取舍及人工终审责任，并在 docs/dev/agentic 沉淀全模块规范-代码映射与人工修正案例 | AI 使用声明、Agentic 资产入口 |
| 全仓版本号与规模数字统一 | 消除跨文档的 2.0/2.1/2.2、45 表、95/96/97 操作、54/59/60 AC 撕裂，统一收敛至 Baseline 3.0 / Architecture 2.0（ADR01—ADR13）/ OpenAPI 3.0.0（138 操作 = 135 HTTP + 3 internal_only）/ Schema v2.20（20 份迁移 / 69 张表）/ DI01—DI36 / AC01—AC71 | 阅读入口、覆盖与决策记录 |
| 三处旧业务禁令与上线代码冲突清零 | 原地同步双轨管理员角色治理（DI01）、缺词成果确定性标题术语受控补提（DI08/DI22/kw-v2）与 AI 自主可逆消歧治理体系（DI10/DI14/DI33/sp02-v3），全部记入 2026-12-26 替换条款表 | 覆盖与决策记录、SRS 3.0、SPEC 3.0 |
| 废弃路由清退与契约 100% 双射恢复 | 清退已从后端移除的 3 条旧 AI 批跑写路由，补入 9 条 AI 治理 v5 与门户建议路由、/api/v1/health 及 /api/v1/collaboration/path 共 11 条上线路由，重定义 AC64、AC65 并新增 AC70、AC71 | operations.json、openapi.json、operation-routing.json |
| 补充模型图与状态机对齐 | 成果发布状态、补录与更正状态、业务对象补充关系（含个人信息异议与可逆消歧账本）、下架可见性换代与公开快照交互模型全部同步至 Baseline 3.0 | 补充模型说明、业务对象补充关系、追踪矩阵 |

2 核心架构与功能关闭项核验总表（C01—C20）

下表逐项报告原开工前 P0/P1 必闭项（C01—C17）及生产演进新增核心项（C18—C20）的真实落地状态：

| 编号 | 审查事项 | 关闭判据 | 当前工程状态与实证边界 | 关联编号 |
| --- | --- | --- | --- | --- |
| C01 | 专利公开版本 | patent_publication_versions 持久化文献种类、日期精度、来源记录与授权标记；同申请号多版本只计 1 项专利成果 | 代码与实库已实现（0001 基表 + share-mod-etl/src/patent.rs & lens.rs，单测覆盖率 90.05%） | FR04/07、BR05、AT04/16 |
| C02 | 获奖标识和状态 | 区分颁奖机构、公告日期精度、release_status 与 official/local 标识；公示和提名不计入正式获奖统计 | 代码与实库已实现（share-mod-etl 获奖清洗与 ai_extract_awards 预览导入管线） | FR03/07/12、BR06、AT07/12 |
| C03 | 人工控制核实状态 | record_manual_proof 校验 24h 时间窗与双版本后转 待审核，进入 states.json、PlantUML 与 AC，不跨过独立审批 | 代码与契约已实现（share-mod-claim + states.json + 模型 04/05 + AC42） | DI18/31、SP04、AT09 |
| C04 | 下架与隐藏对象响应 | hidden 对公众统一返回通用 404；检索与边证据逐页权威库核对移除；takedown_ver 驱动首页即时换代与受影响统计/超图 503 抢占重建 | 代码与实库已实现（share-mod-search/src/visibility.rs 100% 覆盖 + 0015—0019 Wave 1—3 迁移） | DI11/21、NFR07、ADR04/11 |
| C05 | 24h 幂等契约 | 写操作按“操作者+操作ID+目标ID+键”隔离重放、冲突 409 与并发 OPERATION_IN_PROGRESS，且不绕过实时撤权检查 | 代码与实库已实现（idempotency_records + share-core/share-storage 统一幂等守卫） | DI17、SP04、AC09/10/14 |
| C06 | 复核队列与批次回执 | review_cases 支持 case_type/severity 过滤排序；collection_tasks 含 estimated_total、四类计数、隔离原因与辅助实体对账 | 代码与实库已实现（0001、0010 迁移 + share-mod-collection / share-mod-governance） | DI08/09/15、FR02—04/16 |
| C07 | 机构主数据与字典 | 支持机构新建/更新、中英文来源变体映射、机构合并与递归归并统计；预置 30 所重点高校与科研机构字典 | 代码与生产已实现（share-mod-governance/src/organizations.rs + bootstrap_haidian.sh + AC58） | DI06/07/14/22、FR04/12/16 |
| C08 | 日期精度与项目年度资助 | 日期支持 day/month/year 精度；project_annual_fundings 独立保存年度资助事件且不虚增项目成果总数 | 代码与实库已实现（0001 基表 + share-mod-etl/src/project.rs & openalex_awards.rs） | DI05—07、BR06、AT03/12 |
| C09 | 字段级人工决定与门户排序 | field_decisions 与 achievement_field_owners 单字段保护与指定来源回退；门户前 200 项自定义排序持久化回读 | 代码与实库已实现（field_decisions.rs 单测覆盖率 94.05% + share-mod-claim 门户接口 + AC38） | DI12/13、FR08/11/16 |
| C10 | 统一范围与快照信封 | 检索、门户成果、统计、热词洞察、团队超图、局部子图、最短路径与边证据统一携带 data_scope、构成计数与版本时间戳 | 代码与契约已实现（responses.json、openapi.json 及 04/07 模块响应层） | DI20—23、DI34—35 |
| C11 | 138 操作与双轨权限映射 | 138 项逻辑操作（135 HTTP + 3 internal_only） 与 8 个模块 CLI 全量纳管，含双轨管理员角色防自降权与末位保护 | 代码与契约已关闭（operations.json ≡ operation-routing.json ≡ openapi.json，AC62 module_verified） | DI01/17、FR01—16、UC01—12 |
| C12 | 物理模式 v2.20 与性能索引 | 0001—0020 共 20 份 SQL 迁移（0001 冻结基表 + 0002—0020 幂等增量）、69 张物理基表、247 个索引，含大论文隔离、分区统计、autovacuum 调优与死索引清理 | 代码与生产已实现（通过 verify_schema_v2.sql，且 docker-compose.yml 与 bootstrap_*.sh 已全量加载 0001—0020） | NFR01/02/04、DI06/25/36 |
| C13 | 异步投影、死信与自洁管线 | Outbox 多消费者投递、OpenSearch v2 投影、分区统计抢占合并、Team Atlas 预计算、认领到期维护、邮件 5 次退避死信重发与 housekeeping 周期自洁 | 代码与生产已实现（share-projector 6 并发协程 + housekeeping 集成测试 + AC39） | NFR04/07、DI19/21/27/36 |
| C14 | 健康探针、备份与混合部署 | /api/v1/health 探针、request_id 审计串联、ci.yml+deploy.yml、server_apply.sh 停 worker 迁移与 .rollback/ 回滚、backup_db.sh 每日校验备份、smoke_check.sh 冒烟 | 代码与生产已实现（线上 https://share.ubaa.top 稳定运行；大规模灾难恢复正式演练记录待独立归档） | NFR03/05/08/10、DI24—27/36 |
| C15 | 71 项验收场景与压测套件 | AC01—AC71 全覆盖 16 项 FR 与全部写操作；内置 gen-dataset 百万生成器与 scripts/bench/ 隔离压测套件 | 工具链已实现，部分归档待执行（12 项 module_verified，59 项待正式运行包归档；CR02 100 万 30 分钟稳态压测包待独立机器执行归档） | AT01—16、AC01—71、NFR01—10 |
| C16 | 人工核对与课程交付快照 | 阶段 1—5 课程提交物快照归档于 docs/course/deliverables 与 dist；规范-代码映射与人工修正案例归档于 docs/dev/agentic | 文档已整理，线下签核按实保留（模型评审不冒充全体成员纸质签核或课程平台最终回执） | 课程要求、NFR10、DI28 |
| C17 | 个人信息异议与主动解绑 | 免登 PrivacyRequest（含匿名 withdraw_token 撤回、回避审批、hide_portal 联动与 correct_profile 白名单补丁）及 release_binding 主动解绑 | 代码与测试已实现（share-mod-governance/src/privacy.rs + share-mod-claim，AC60 module_verified） | DI32、NFR08、AC55—57/60 |
| C18 | AI 自主可逆消歧治理 v4/v5 | 90s 脏桶租约、Layer 0 快路径、向量/LLM N-choose-1、cost_nano_cny 亚分日预算护栏、门户疑似成果本人确认/拒绝、3-Tab 治理台与事务级一键 undo | 代码与生产已实现（0005—0009 迁移 11 张专表 + share-mod-etl/src/ai* + governance-eval CLI + AdminAiGovernanceView.vue） | DI33、FR04/11/16、ADR09、AC63—65 |
| C19 | 团队聚合超图、双模首页与热词洞察 | Team Atlas 离线星图 + 三档实时聚类 + Sigma.js v3 WebGL + WebWorker + 三级证据下钻；home-overview 双模首页；kw-v2 词典补提 + keyword-insights 多维趋势洞察 | 代码与生产已实现（0012、0020 迁移 + share-mod-stats + keyword_extract.rs + CoauthorView.vue / PublicHomeView.vue / StatsView.vue） | DI08/34/35、FR06/12/13、ADR10/13、AC67—70 |
| C20 | 第三方通道与前端残余清理边界 | 未配置 ORCID/SMTP/Lens/AI Key 时按 DI24 优雅降级；静态审计识别的少量零引用前端旧子组件不影响编译与运行 | 降级守卫已实现，外部生产凭据按实标注（公网生产 ORCID 官方客户端回调与无引用死组件清理留作后续常规维护项） | DI24、DI29 |

3 变更关闭标准流程

1. 任何业务规则或接口变更，先登记受影响的 FR/BR/NFR/DI、操作 ID、状态机、物理表与 AC 编号，发现与旧条款冲突时写入覆盖与决策记录替换条款表。

2. 同步修改本目录 Markdown、结构化 JSON 契约、PlantUML 模型源与增量幂等 SQL 迁移（0021+），运行契约生成器刷新 openapi.json、operation-routing.json 与前端 schema.d.ts。

3. 在隔离测试库完成 cargo clippy -- -D warnings、cargo test --workspace、前端 type-check / build、validate_design_input.py 与 check_repo_integrity.py 全量门禁检查。

4. 仅当具备真实可复核的自动化测试源码或脱敏运行归档包（evidence_ref）时，方可推进 acceptance.json 中对应 AC 的验证状态；单纯文档与 Schema 校验不得将未执行验收项改为已通过。

4 当前状态如实声明

当前 validation.json 记录 Baseline 3.0 全部 36 条 DI 规则、138 项逻辑操作、170 个输入字段、200 个 Schema 定义与 71 项 AC 验收场景 的交叉追踪与正反例校验结果。在 71 项 AC 中，12 项已绑定模块集成测试源码标记为 module_verified，59 项在完成标准化脱敏验收证据包归档前保持 not_executed。

线上生产站点 https://share.ubaa.top 已稳定承载约 9.3 万条真实高校学术成果并通过公网 HTTPS 冒烟检查；但 16 vCPU / 32 GB 独立基准环境下的 100 万条 CR02 数据集连续 30 分钟 200 VU 稳态与 500 VU 压力恢复正式验收包、公网生产 ORCID 官方客户端实证回调、商业 SMTP 大规模送达实测及全体成员线下纸质签核 仍保持待执行/待归档状态，绝不以局部隔离压测或文档收敛结果冒充。历史阶段整理清单见材料清单。

补充业务模型

01-成果发布状态

02-补录与更正状态

03-业务对象补充关系

04-下架与公开快照交互

图表版式及嵌入图片见原件。
