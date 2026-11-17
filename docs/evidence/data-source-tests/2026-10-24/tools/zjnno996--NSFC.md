# NSFC 结题项目爬虫

从国家自然科学基金大数据知识管理服务门户的结题项目接口抓取检索结果，并导出 CSV 或 JSONL。

## 安装

```bash
cd /root/NSFC
python3 -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
```

当前脚本也支持在没有 `pycryptodome` 时调用系统 `openssl` 解密，不过推荐安装依赖。

## 基本用法

按关键词抓取前 3 页：

```bash
python3 nsfc_spider.py -k "机器学习" --max-pages 3 -o data/machine_learning.csv
```

抓取多个关键词：

```bash
python3 nsfc_spider.py -k "机器学习" -k "深度学习" --max-pages 2 -o data/ai_projects.csv
```

同时抓取详情页的项目摘要和结题摘要：

```bash
python3 nsfc_spider.py -k "机器学习" --max-pages 1 --details -o data/ml_with_details.csv
```

使用高级筛选：

```bash
python3 nsfc_spider.py \
  --project-keywords "机器学习" \
  --conclusion-year 2024 \
  --code F06 \
  --max-pages 5 \
  -o data/advanced.csv
```

按指定条件抓取：结题年度 `2020-2025`，资助类型为“联合基金项目”“重点项目”和“重大研究计划”，申请代码为 `F0202/F0204/F0206/F0207/F0208`：

```bash
python3 nsfc_spider.py \
  --conclusion-year 2020-2025 \
  --project-type-name "联合基金项目" \
  --project-type-name "重点项目" \
  --project-type-name "重大研究计划" \
  --code F202,F204,F206,F207,F208 \
  -o data/nsfc_2020_2025_union_key_major_f02.csv
```

也可以直接运行项目内的一键脚本：

```bash
bash crawl_target_filters.sh
```

导出 JSONL：

```bash
python3 nsfc_spider.py -k "机器学习" --format jsonl -o data/ml.jsonl
```

## 常用参数

- `-k, --keyword`：首页模糊检索关键词，可重复。
- `--project-keywords`：高级检索里的“项目关键词”字段。
- `--project-name`：高级检索里的“项目名称”字段。
- `--person`：项目负责人。
- `--unit`：依托单位。
- `--ratify-no`：项目批准号。
- `--ratify-year`：批准年度。
- `--conclusion-year`：结题年度，支持 `2020-2025` 和逗号分隔。
- `--code`：申请代码，支持逗号分隔；例如 `F202` 会自动规范成官网代码 `F0202`。
- `--project-type`：资助类别代码，例如 `579` 是联合基金项目，`220` 是重点项目，`339` 是重大研究计划。
- `--project-type-name`：资助类别中文名，支持“联合基金项目”“重点项目”和“重大研究计划”；“重大研发计划”会按“重大研究计划”处理。
- `--max-pages`：最多抓取页数；不填则自动抓取所有页。
- `--screen-keyword / --screen-code / --screen-unit / --screen-project-type`：左侧聚合筛选项。
- `--details`：额外抓详情页，包含中文摘要、英文摘要、结题摘要等。
- `--delay`：翻页请求间隔，建议保留适当间隔，避免请求过快。

## 导出字段

列表字段包括项目 ID、项目名称、批准号、项目类别、依托单位、负责人、资助经费、批准年度、关键词、申请代码、结题年度等。

加 `--details` 后会额外导出 `projectAbstractC`、`projectAbstractE`、`conclusionAbstract`、`detail_json` 等详情字段。
