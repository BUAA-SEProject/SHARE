# Verification Scenarios: `03-etl-pipeline`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## AC06 (`process_batch`)
- **Given**：10000条输入分成10批，每批1000条，含重复来源
- **When**：同批重放并注入写入失败
- **Then**：重放不增成果；失败不推进游标；四类计数可核对
- **涉及操作**：`process_batch`

## AC08 (`process_batch`)
- **Given**：无作者论文、缺申请号专利、合并单元格奖项
- **When**：执行来源清洗
- **Then**：论文可入库且无虚构学者；专利待关联；奖项人员单位不冒充完成单位
- **涉及操作**：`process_batch`

## AC09 (`link_contributor`)
- **Given**：两位同名学者与一个只有姓名的来源作者
- **When**：人工确认前后分别检索
- **Then**：确认前不建同名合并/合作边；确认后只关联指定学者
- **涉及操作**：`link_contributor, create_scholar, search_scholars`

