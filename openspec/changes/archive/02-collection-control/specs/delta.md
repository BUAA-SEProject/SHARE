# Verification Scenarios: `02-collection-control`

以下场景直接映射自 [`acceptance.json`](../../../../../docs/dev/design-input/contracts/acceptance.json)，实现完成后须编写对应的自动化测试并保留脱敏后的运行证据（严禁保存密码、Cookie、令牌或 OAuth code，不手工伪填通过）。

## AC05 (`create_collection_task`)
- **Given**：OpenAlex未配置Key
- **When**：创建采集任务
- **Then**：来源disabled，拒绝启动且不给出伪成功
- **涉及操作**：`create_collection_task`

## AC07 (`stop_collection_task`)
- **Given**：旧工作进程正在获取批次
- **When**：停止后旧进程提交，再请求恢复
- **Then**：拒绝旧执行版本；恢复生成新ID且保留父ID和最后进度
- **涉及操作**：`stop_collection_task, resume_collection_task, get_collection_task, list_collection_tasks`

## AC32 (`preview_import`)
- **Given**：包含内部地址URL或超大/图片PDF
- **When**：预览或后台补全
- **Then**：拒绝网络访问内部地址；超限413；图片PDF明确不支持；无任意文件执行
- **涉及操作**：`preview_import`

## AC35 (`resume_collection_task`)
- **Given**：运行进程崩溃、游标已过期
- **When**：重启恢复
- **Then**：旧任务终结，新任务从记录时间前7天或分片开头重拉，重复不新建实体
- **涉及操作**：`resume_collection_task`

## AC40 (`create_collection_task`)
- **Given**：文件上传并预览，随后更换文件或映射
- **When**：无预览/过期/哈希或映射改变分别创建
- **Then**：无预览422，过期410，变更409；正确绑定才创建任务
- **涉及操作**：`create_collection_task, upload_import_file, preview_import`

## AC54 (`save_source`)
- **Given**：创建Crossref及未配置Key的OpenAlex
- **When**：创建后自动计划及手动启动
- **Then**：新来源均disabled，启用Crossref后才可采集；OpenAlex缺凭据不能启用
- **涉及操作**：`save_source, set_source_status, list_sources`

