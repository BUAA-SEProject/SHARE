# 三阶段材料的维护与检查

业务正文在docs/design-input和docs/submission-materials维护。FR、UC、SP、AT、NFR原编号不重排，新增规则使用DI，新增验收使用AC。修改业务时同时修改生成器中的操作、类型和场景，避免正文与JSON分离。

使用Python及jsonschema依赖重新生成并检查结构化文件：

```powershell
python scripts/build_design_contracts.py
python scripts/complete_design_payloads.py
python scripts/validate_design_input.py
```

validation.json记录需求覆盖、输入字段、输出引用、状态及JSON Schema正反例。acceptance.json的not_executed表示业务系统尚未运行这些场景。实现测试应另存代码版本、环境和执行证据，不能直接把文档校验状态改成系统通过。

Word生成需要python-docx和Pillow，分析报告使用同目录render_rewritten_report.py；Office导出需要Windows与Microsoft Word。PDF检查需要PyMuPDF和Pillow。原课堂PPT不会在此流程中更新。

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
