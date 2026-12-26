# Verification Scenarios: `09-web-public`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## FE-PUB-01 公开检索、分面筛选与短页提示
- **Given**：访客进入 `/`（公开首页与检索页），支持论文/专利/项目/获奖四类与学者双模式切换。
- **When**：输入 DOI/题名/关键词或组合分面（类型、年份、领域、机构、数据范围 `real`/`simulated`/`mixed`）并翻页。
- **Then**：调用 `apiClient` 正确传递 `SearchQuery`，展示排序解释、数据范围标签、真实/模拟计数；当 `visibility_adjusted=true` 时显示“部分已下架条目已隐藏”提示。

## FE-PUB-02 成果详情重定向与学者门户跳转
- **Given**：访客打开 `/works/:id` 或 `/scholars/:id`。
- **When**：接口返回 `kind="detail" | "merged" | "split"`。
- **Then**：`detail` 渲染四类成果类型化字段与来源溯源；`merged`/`split` 展示规范提示并可跳转至 `replacement_ids`；学者门户页提供跳转 `/console/claims/new?scholar_id=:id` 的认领入口。

## FE-PUB-03 ECharts 统计仪表盘与交互式合作网络最短路径
- **Given**：访客打开 `/stats` 与 `/coauthor`。
- **When**：切换机构排名/领域分布/热词趋势，或在合作网络中选定两名学者查询最短路径并点击任意合作边。
- **Then**：ECharts 正常渲染图表与 ≤200 节点力导向图；后端返回 `503 VIEW_REBUILDING` 时显示温和重建提示而不崩溃；`found=true` 高亮最短路径且点击边弹出逐边论文证据抽屉，`found=false` 提示无合作路径。

## FE-PUB-04 类型零漂移与构建门禁
- **Then**：`cd frontend && npm run gen:api && npm run type-check && npm run build` 0 报错且 `schema.d.ts` 无未提交漂移。

