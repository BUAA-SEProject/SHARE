# Verification Scenarios: `04-search-projection`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## AC09 (`link_contributor`)
- **Given**：两位同名学者与一个只有姓名的来源作者
- **When**：人工确认前后分别检索
- **Then**：确认前不建同名合并/合作边；确认后只关联指定学者
- **涉及操作**：`link_contributor, create_scholar, search_scholars`

## AC11 (`search_achievements`)
- **Given**：同一查询存在10个结果
- **When**：两页读取期间普通新增一项成果
- **Then**：原total与顺序不变，无重无漏；新查询可见新增
- **涉及操作**：`search_achievements`

## AC13 (`search_scholars`)
- **Given**：同名学者、不同机构和3篇代表成果
- **When**：按机构与年份联合筛选
- **Then**：同一成果须满足联合条件；不同ID分行；返回最新2篇代表成果
- **涉及操作**：`search_scholars, get_scholar, list_scholar_achievements`

## AC43 (`search_scholars`)
- **Given**：旧学者/门户成果游标
- **When**：改变查询参数或损坏游标
- **Then**：参数变化409，损坏400，过期410，三种查询规则一致
- **涉及操作**：`search_scholars`

## AC46 (`get_achievement`)
- **Given**：成果有私有字段决定和质量备注
- **When**：公众与管理员分别查看
- **Then**：公众只得到PublicAchievement，管理员可用授权治理入口查内部字段
- **涉及操作**：`get_achievement`

## AC52 (`search_scholars`)
- **Given**：同一查询Schema供不同操作使用
- **When**：省略mode或在学者检索传achievement
- **Then**：均422；正确模式才返回相应结果类型
- **涉及操作**：`search_scholars`

