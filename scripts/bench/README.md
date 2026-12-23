# SHARE 性能基准与压测套件

本目录包含可直接复现的只读混合并发压测工具，覆盖 **9.3 万真实数据生产摸底** 与 **100 万级 CR02 压测验收**。

## 1. 9.3 万真实数据只读压测（不污染线上数据）

在生产服务器本机执行（消除跨网 RTT，真实测量后端容量）：

```bash
# 50 VU / 30s 预热摸底
python3 scripts/bench/bench_read_mix.py \
  --base-url http://127.0.0.1:8000 --vus 50 --duration 30 --scope real

# 200 VU / 60s 高并发只读压测（对应 DI06 60/20/10/10 读混合 + 合著一跳）
python3 scripts/bench/bench_read_mix.py \
  --base-url http://127.0.0.1:8000 --vus 200 --duration 60 --scope real --out /tmp/bench-93k-200vu.json
```

## 2. 100 万级 CR02 正式压测方案（建议临时 16 vCPU / 32 GB RAM 计算增强实例）

1. **环境参数建议**：
   - PostgreSQL：`shm_size: 2g`，`shared_buffers=8GB`，`work_mem=32MB`，`max_connections=200`
   - OpenSearch：`OPENSEARCH_JAVA_OPTS="-Xms8g -Xmx8g"`，分片 `number_of_shards: 2`（百万级推荐）
   - `share-api`：`DB_MAX_CONNECTIONS=48`
2. **生成并导入 100 万模拟基准集**：
   ```bash
   cargo run --release -p share-mod-ops --bin gen-dataset -- --preset benchmark-1m --out data/generated/benchmark-1m
   ```
   通过采集任务或 `enqueue-dataset` 导入并等待 `share-projector` 消费至 `pending = 0`。
3. **运行 200 VU / 30 分钟稳态压测**：
   ```bash
   python3 scripts/bench/bench_read_mix.py \
     --base-url http://127.0.0.1:8000 --vus 200 --duration 1800 --scope mixed --out /tmp/bench-1m-200vu.json
   ```

## 3. DI06 验收门槛

- 并发：`200 VU`，稳态 `30 分钟`
- 吞吐：`>= 100 RPS`
- 失败率：整体及单接口 `< 1%`
- 延迟预算：
  - 检索：`P95 <= 2000ms`，`P99 <= 5000ms`
  - 成果详情：`P95 <= 1000ms`，`P99 <= 2000ms`
  - 学者门户：`P95 <= 1000ms`，`P99 <= 2000ms`
  - 统计查询：`P95 <= 3000ms`，`P99 <= 5000ms`
