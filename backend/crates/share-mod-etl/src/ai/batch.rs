//! 命令行支持回填治理索引、存量污染修复、中文名回填、专利合著案件重入队与免费外部权威姓名富化。
use crate::scholar_tx::{Result, invalid};
use share_storage::{AppConfig, connect_pg_pool};

fn parse_optional_apply(mut args: impl Iterator<Item = String>, flag_name: &str) -> Result<bool> {
    match args.next().as_deref() {
        None => Ok(false),
        Some("--apply") if args.next().is_none() => Ok(true),
        _ => Err(invalid(&format!("参数无效，仅支持 {flag_name} [--apply]"))),
    }
}

fn print_json<T: serde::Serialize + std::fmt::Debug>(summary: &T) {
    println!(
        "{}",
        serde_json::to_string_pretty(summary).unwrap_or_else(|_| format!("{summary:?}"))
    );
}

pub async fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    match args.next().as_deref() {
        Some("--help" | "-h") => {
            println!(
                "用法:\n  \
                 --backfill                              在线补齐治理索引，后台按优先级处理脏桶\n  \
                 --repair-governance [--apply]           审计并修复不同全名误并、污染姓名键与无效脏桶（默认只读预演，传 --apply 执行写入）\n  \
                 --backfill-han-names [--apply]          存量学者中文名规范化回填与 lv/lyu/空格汉字姓名键重算（默认只读预演）\n  \
                 --requeue-patent-cases [--apply]        重新唤醒已解锁共同合作者确定性证据的 awaiting_evidence 微簇桶（默认只读预演）\n  \
                 --enrich-external-names [选项]          通过免费三源权威档案（OpenAlex / Wikidata / ORCID）富化学者中文名并展开缩写全名\n    \
                   [--org-ids 1,2,3]                     仅处理指定机构 ID 列表（默认全库）\n    \
                   [--min-works 3]                       最低已确认成果数门槛（默认 3）\n    \
                   [--limit N]                           每个来源最多扫描的候选学者数\n    \
                   [--sources openalex,orcid,wikidata]   指定富化来源与顺序（默认三源全开）\n    \
                   [--initial-only]                      仅处理主名为首字母缩写的学者\n    \
                   [--concurrency 6]                     ORCID 并发请求数（1..=16，默认 6）\n    \
                   [--force]                             忽略 scholar_external_enrich_state 断点记录强制重查\n    \
                   [--apply]                             执行可撤销 enrich_name 写入与脏桶唤醒（默认只读预演）"
            );
            Ok(())
        }
        Some("--backfill") if args.next().is_none() => {
            let config = AppConfig::from_env()?;
            let pool = connect_pg_pool(&config.database_url, 8).await?;
            let summary = super::indexer::backfill_governance_index(&pool).await?;
            println!(
                "扫描学者 {} 人、待定署名 {} 条，新增 {} 个脏桶",
                summary.scholars, summary.contributions, summary.buckets
            );
            Ok(())
        }
        Some("--repair-governance") => {
            let apply = parse_optional_apply(args, "--repair-governance")?;
            let config = AppConfig::from_env()?;
            let pool = connect_pg_pool(&config.database_url, 8).await?;
            let summary = super::repair::run_repair(&pool, apply).await?;
            print_json(&summary);
            Ok(())
        }
        Some("--backfill-han-names") => {
            let apply = parse_optional_apply(args, "--backfill-han-names")?;
            let config = AppConfig::from_env()?;
            let pool = connect_pg_pool(&config.database_url, 8).await?;
            let summary = super::han_backfill::run_backfill_han_names(&pool, apply).await?;
            print_json(&summary);
            Ok(())
        }
        Some("--requeue-patent-cases") => {
            let apply = parse_optional_apply(args, "--requeue-patent-cases")?;
            let config = AppConfig::from_env()?;
            let pool = connect_pg_pool(&config.database_url, 8).await?;
            let summary = super::han_backfill::run_requeue_patent_cases(&pool, apply).await?;
            print_json(&summary);
            Ok(())
        }
        Some("--enrich-external-names") => {
            let opts = super::external_enrich::parse_enrich_args(args)?;
            let config = AppConfig::from_env()?;
            let max_conns = (opts.concurrency as u32 + 4).max(8);
            let pool = connect_pg_pool(&config.database_url, max_conns).await?;
            let summary = super::external_enrich::run_enrich_external_names(&pool, opts).await?;
            print_json(&summary);
            Ok(())
        }
        _ => Err(invalid(
            "请使用 --backfill、--repair-governance [--apply]、--backfill-han-names [--apply]、--requeue-patent-cases [--apply] 或 --enrich-external-names [选项]",
        )),
    }
}
