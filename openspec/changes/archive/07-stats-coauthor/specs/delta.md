# Verification Scenarios: `07-stats-coauthor`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## AC26 (`get_statistics`)
- **Given**：一成果两机构、多领域、未知年份及缺关键词记录
- **When**：读取排名、领域分布和趋势
- **Then**：机构各计1全站计1；父领域并集去重；未知单列；覆盖率分母包含缺关键词项
- **涉及操作**：`get_statistics`

## AC27 (`get_statistics`)
- **Given**：两机构同分，下一机构低分，top_n=2
- **When**：取得排名
- **Then**：rank为1,1；第三名rank3但不越过固定2条截断；顺序按ID
- **涉及操作**：`get_statistics`

## AC28 (`get_shortest_path`)
- **Given**：A-B、B-C；另有同长A-D-C，ID B小于D
- **When**：查询A到C，再过滤去除B-C/D-C
- **Then**：先A-B-C两跳且证据可读；随后found=false；A到A为0跳
- **涉及操作**：`get_shortest_path, get_edge_evidence`

## AC29 (`get_shortest_path`)
- **Given**：5001节点或200001边；另有250节点长路径
- **When**：分别查询
- **Then**：超规模422；范围内长路径完整列表，graph_omitted=true，不截断成伪最短
- **涉及操作**：`get_shortest_path, get_collaboration_graph`

## AC33 (`get_statistics`)
- **Given**：某机构一篇论文下架，相关统计分片尚未重建
- **When**：查询统计和关系网络
- **Then**：受影响分片503 VIEW_REBUILDING且不返回旧聚合；未受影响的统计与关系照常返回；60秒内新版本恢复，否则告警
- **涉及操作**：`get_statistics`

## AC51 (`get_statistics`)
- **Given**：两关键词同数，下一词较少
- **When**：查询年度热词top_n=2
- **Then**：前两项均rank1，下一项rank3且不越过固定2条边界
- **涉及操作**：`get_statistics`

## AC58 (`merge_organizations`)
- **Given**：两个机构实体指同一单位，各有论文
- **When**：管理员提交 expected_versions 合并两个机构后，更新保留机构并执行检索、统计和旧机构 ID 访问
- **Then**：旧ID重定向到保留ID；机构过滤与排名按合并后计数且同一成果只计1；历史映射可追溯
- **涉及操作**：`merge_organizations, search_organizations, save_organization, get_statistics`

