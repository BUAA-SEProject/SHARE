# SHARE 性能基准与压测套件

本目录包含可直接复现的并发只读压测、隔离抗压/雪崩演练、SQL A/B 一致性校验与前端 Web Vitals 采样工具，覆盖 **9.3 万真实数据摸底**、**Wave 0–3 隔离性能回归**与 **100 万级 CR02 压测准备**。

> **安全边界**：写操作、慢邮件雪崩与过载恢复压测仅限在**本地隔离测试库**上运行，严禁对线上 `https://share.ubaa.top` 注入压测写入流量。

## 1 全套脚本清单

| 脚本 | 运行依赖 / 目标 | 核心作用 |
| --- | --- | --- |
| `bench_read_mix.py` | 零依赖 Python 3（HTTP/HTTPS keep-alive） | 按 DI06 60/20/10/10 读混合 + 合著查询执行并发只读压测，输出 RPS、错误率与分接口 P50/P95/P99（内置 `DI06_BUDGET_MS` 阈值） |
| `chrome_perf_trace.mjs` | 零依赖 Node 22 + headless Chrome CDP | 采样 FCP / LCP / TBT / Max Long Task、JS 传输量、API 耗时与控制台报错（默认目标 `https://share.ubaa.top`，macOS 默认查找 `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome`） |
| `verify_p04_ab.py` | Python 3 + 本地 PG 容器（默认 `share-dev-postgres-1`） | P0-4 合著边证据自连接 A/B 一致性与加速比校验（对比旧 `coauthor_edge_evidences` / `coauthor_large_paper_authors` 与直接 `contributions` 自连接） |
| `wave3_isolated_stress.py` | Python 3 + 本地隔离 API（默认 `http://127.0.0.1:18000`） | 32 并发登录 + `/health` 防雪崩、20 并发匿名隐私异议 `429` 限流、64 并发统计/合著/检索压测 |
| `wave3_full_suite.py` | Python 3 + 本地隔离库 `share_wave3_bench`（端口 `18082` / `21025`） | 启动临时延迟 SMTP，评估 32 并发慢邮件防雪崩、100 并发认领审批锁竞争、200 VU/15s + 500 VU/10s 过载与恢复 |

## 2 9.3 万真实数据只读压测

建议在目标服务器本机回环执行（消除公网 RTT）：

```bash
# 50 VU / 30s 预热摸底
python3 scripts/bench/bench_read_mix.py \
  --base-url http://127.0.0.1:8000 --vus 50 --duration 30 --scope real

# 200 VU / 60s 高并发只读压测（可加 --no-coauthor 对比纯检索/统计基线）
python3 scripts/bench/bench_read_mix.py \
  --base-url http://127.0.0.1:8000 --vus 200 --duration 60 --scope real --out /tmp/bench-93k-200vu.json
```

前端渲染与交互性能采样：

```bash
node scripts/bench/chrome_perf_trace.mjs
```

## 3 Wave 3 隔离回归与 P0-4 A/B 校验

```bash
# P0-4 合著边证据 SQL A/B 校验（只读对比）
python3 scripts/bench/verify_p04_ab.py

# 隔离 API 并发与限流验证（请确保 18000 端口指向本地隔离实例）
python3 scripts/bench/wave3_isolated_stress.py

# 全套隔离压测（独立库 share_wave3_bench + 临时延迟 SMTP）
python3 scripts/bench/wave3_full_suite.py
```

## 4 100 万级 CR02 正式压测准备

建议在临时 `16 vCPU / 32 GB RAM` 计算实例上运行：

1. **推荐中间件参数**：
   - PostgreSQL 17：`shm_size: 2g`，`shared_buffers=8GB`，`work_mem=32MB`，`max_connections=200`，`jit=off`
   - OpenSearch 2.18：`OPENSEARCH_JAVA_OPTS="-Xms8g -Xmx8g"`，双分片 `number_of_shards: 2`
   - `share-api`：`DB_MAX_CONNECTIONS=48`
2. **生成 100 万模拟基准集与查询集**（使用真实 `gen-dataset` 参数）：
   ```bash
   cargo run --release --manifest-path backend/Cargo.toml -p share-mod-ops --bin gen-dataset -- --generate-cr02 data/generated/cr02
   cargo run --release --manifest-path backend/Cargo.toml -p share-mod-ops --bin gen-dataset -- --generate-cr02-queries data/generated/cr02/queries.jsonl
   ```
   通过采集任务或 `enqueue-dataset` 导入并等待 `share-projector` 消费至 `pending = 0`。
3. **运行 200 VU / 30 分钟稳态压测**：
   ```bash
   python3 scripts/bench/bench_read_mix.py \
     --base-url http://127.0.0.1:8000 --vus 200 --duration 1800 --scope mixed --out /tmp/bench-1m-200vu.json
   ```

## 5 DI06 验收门槛

- 并发与窗口：`200 VU`，稳态 `30 分钟`
- 吞吐：`>= 100 RPS`
- 失败率：整体及单接口 `< 1%`
- 延迟预算：
  - 检索：`P95 <= 2000ms`，`P99 <= 5000ms`
  - 成果详情：`P95 <= 1000ms`，`P99 <= 2000ms`
  - 学者门户：`P95 <= 1000ms`，`P99 <= 2000ms`
  - 统计查询：`P95 <= 3000ms`，`P99 <= 5000ms`

> 注：9.3 万真实数据摸底与隔离压测结果不替代 100 万级 200 VU / 30 分钟正式稳态验收；对应 CR02 AC 在真实执行并留存证据前保持 `not_executed`。
