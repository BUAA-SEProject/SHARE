# Verification Scenarios: `05-portal-claim`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## AC02 (`set_account_status`)
- **Given**：账号有会话及门户绑定
- **When**：管理员禁用后用旧会话写门户
- **Then**：旧会话拒绝；门户仍公开；恢复须重新登录，不产生第二绑定
- **涉及操作**：`set_account_status, list_accounts, edit_portal`

## AC14 (`create_claim`)
- **Given**：登录账号，门户未绑定
- **When**：缺关联材料创建；随后合法创建两次
- **Then**：缺材料422无申请；合法创建1份未决，重复新键返回已有申请冲突
- **涉及操作**：`create_claim, get_claim, list_claims`

## AC15 (`supplement_claim`)
- **Given**：当前版本有有效证明和未决申请
- **When**：更换材料后旧回调到达
- **Then**：两个版本各增1、unverified、旧回调拒绝；简介编辑不改证据版本
- **涉及操作**：`supplement_claim, start_orcid, complete_orcid, edit_portal`

## AC16 (`decide_claim`)
- **Given**：待审核证明到期时刻为T
- **When**：T前一瞬批准及T时批准分别测试
- **Then**：T前可继续其他守卫；T时证明无效，转待补充；不能停表
- **涉及操作**：`decide_claim, request_email_challenge, verify_email_challenge`

## AC17 (`decide_claim`)
- **Given**：100个有效申请，同一模拟门户，合格管理员
- **When**：100个不同键并发批准，随后同键重放
- **Then**：1成功99冲突、1绑定、100尝试审计、1批准通知；重放不增副作用
- **涉及操作**：`decide_claim`

## AC18 (`withdraw_claim`)
- **Given**：一份待审申请
- **When**：撤回与批准并发
- **Then**：仅先提交者生效，后到请求409；没有已撤回又新建绑定
- **涉及操作**：`withdraw_claim`

## AC25 (`decide_ownership_dispute`)
- **Given**：存在open争议和active绑定
- **When**：无涉事管理员revoke
- **Then**：旧编辑权立即失效；历史通过仍保留；公开成果保留；发起人需新申请
- **涉及操作**：`decide_ownership_dispute, create_ownership_dispute, withdraw_ownership_dispute, list_disputes, get_dispute`

## AC34 (`decide_claim`)
- **Given**：旧请求已成功，但操作者权限已撤销
- **When**：重放原幂等键
- **Then**：身份权限检查先执行，401/403，不返回旧敏感数据
- **涉及操作**：`decide_claim`

## AC42 (`record_manual_proof`)
- **Given**：已提交，材料齐全，申请未撤回
- **When**：管理员直接登记有效人工证明
- **Then**：一次事务进入待审核，version只加1，evidence_version不变，审计一次
- **涉及操作**：`record_manual_proof`

## AC56 (`release_binding`)
- **Given**：账号持有active绑定和旧会话
- **When**：本人主动解除后用旧会话编辑门户，再次申请同一门户
- **Then**：绑定revoked(released)；旧会话编辑403；门户仍公开；再次认领生成新申请并需验证和人工审批
- **涉及操作**：`release_binding, edit_portal, create_claim`

## AC57 (`decide_claim`)
- **Given**：账号已绑定门户A，申请门户B且B疑似A的重复实体
- **When**：不写理由提交；写理由后管理员审核
- **Then**：缺理由422；管理员判定重复实体时只能要求补充或驳回并转merge_scholars，不产生第二个绑定
- **涉及操作**：`decide_claim, create_claim, merge_scholars`

## AC59 (`get_capabilities`)
- **Given**：SMTP与ORCID均未配置
- **When**：读取能力、注册、发起ORCID认领
- **Then**：capabilities显示邮箱与ORCID渠道关闭、人工渠道开放；注册503 CHANNEL_UNAVAILABLE且不留半成品账号；start_orcid 503
- **涉及操作**：`get_capabilities, register, start_orcid`

