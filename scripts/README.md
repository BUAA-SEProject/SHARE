# 脚本说明

| 位置 | 内容 |
| --- | --- |
| `scripts/` | 当前流程：契约生成与校验、Word 生成、Office 导出检查、完整材料包和作业3提交包打包、DeepSeek 只读复核 |
| `scripts/data-sources/` | 数据源实测工具：探测、客户端测试、汇总和报告，可复现 `docs/dev/evidence/data-source-tests` |
| `scripts/archive/` | 已用完的一次性生成器（旧PPT、旧打包、早期正文和模型生成）。保留供追溯，不再维护；其中部分脚本重跑会覆盖现行正文或模型，不要运行 |

作业3：`python scripts/build_analysis_submission.py` 生成作业3的 Word 并打包 `dist/01组-自定义名称8-需求分析成果.zip`。

# 三阶段材料的维护与检查

业务正文在docs/design-input和docs/requirements维护。FR、UC、SP、AT、NFR原编号不重排，新增规则使用DI，新增验收使用AC。修改业务时同时修改生成器中的操作、类型和场景，避免正文与JSON分离。

使用Python及jsonschema依赖重新生成并检查结构化文件：

```powershell
python scripts/build_design_contracts.py
python scripts/complete_design_payloads.py
python scripts/validate_design_input.py
```

validation.json记录需求覆盖、输入字段、输出引用、状态及JSON Schema正反例。acceptance.json的not_executed表示业务系统尚未运行这些场景。实现测试应另存代码版本、环境和执行证据，不能直接把文档校验状态改成系统通过。

Word生成需要python-docx和Pillow，分析报告使用同目录render_rewritten_report.py；Office导出需要Windows与Microsoft Word。PDF检查需要PyMuPDF和Pillow。课堂PPT通过下述独立生成器更新。

```powershell
python scripts/render_three_stage_docs.py
./scripts/render_three_stage_office.ps1
python scripts/inspect_three_stage_render.py
```

先打开tmp/design-readiness/qa下的页面图检查布局，再将最终系统设计输入PDF放入docs/design-input。修改PlantUML后须用UTF-8重新生成同名PNG，再重建Word。各轮AI原始回答不回写。

```powershell
python scripts/package_three_stages.py
```

打包脚本重新打开压缩包，校验逐文件内容、相对引用、Office XML和模型源图配对。dist下的validation文件记录结果。原始会话、事件、诊断日志和修改前备份留在本地，不自动进入交付包。

## 课堂幻灯片

当前为2.3课堂版，在幻灯片页面维护，导出 PPTX 和 PDF 后保存为 `docs/course/deliverables/3-analysis/06-需求分析汇报-01组-自定义名称8-2.3课堂版.pptx`（PDF 同名）。幻灯片中的类图和时序图来自 `docs/dev/requirements/3-analysis/models/classroom/` 的 PlantUML 源，修改后重新导出 PNG 并在页面中替换。

`build_analysis_slides.mjs` 与 `docs/dev/requirements/3-analysis/06-课堂幻灯片.json` 是2.2课堂版的生成器和来源，已被2.3版取代，保留供追溯，不再进入提交包。

完成修改后执行 `python scripts/build_analysis_submission.py` 重新生成Word和提交包。报告未变更时可加 `--skip-report` 保留现有报告快照；只需重新打包时可用 `--skip-render`。

## 2026-11-17 起的维护流程

契约 JSON 已不能由 `build_design_contracts.py` 完整复现（后续由已归档的补全脚本修改过）。修改契约时改用 `revise_design_contracts.py`：它在现有 JSON 上幂等地打补丁，然后运行校验。校验现在还要求每个写操作至少被一个 AC 的 `operations` 覆盖。

```bash
/path/to/python scripts/revise_design_contracts.py
/path/to/python scripts/validate_design_input.py
```

架构阶段（macOS 可运行，需要 python-docx、python-pptx、PyMuPDF、Pillow 和 LibreOffice）：

```bash
python scripts/render_three_stage_docs.py        # 三阶段与设计输入 Word
python scripts/build_architecture_delivery.py    # 架构 Word 与 PPT
python scripts/export_architecture_pdf.py        # 架构与设计输入 PDF（LibreOffice）
python scripts/archive_reading_versions.py       # 阅读版与阅读索引
python scripts/package_architecture.py           # 按课程9项平铺命名打包
python scripts/validate_architecture.py
python scripts/build_material_manifest.py
```

架构汇报 PPT 由 `architecture_slides.py` 按 `docs/dev/architecture/06-架构设计汇报.md` 绘制：表格画成原生表格，`cards`、`layers`、`zones`、`flow` 代码块画成可编辑的卡片、分层图、分区部署图和流程图，“讲稿”之后的文字写入备注。
