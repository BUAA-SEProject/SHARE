//! 按主键分批回填标题术语，试运行只读取每类的首批样本。
use serde_json::json;
use share_mod_etl::keyword_extract::extract_for_achievement;
use share_storage::connect_pg_pool;
use sqlx::PgPool;
use std::{collections::HashMap, error::Error};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Args {
    types: Vec<String>,
    force: bool,
    dry_run: bool,
    batch_size: i64,
    rebuild_stats: bool,
}

const USAGE: &str = "用法：backfill-keywords [--types patent,project,award] [--batch-size 2000] [--force] [--dry-run] [--rebuild-stats]";

impl Args {
    fn parse() -> Result<Self> {
        let mut args = Self {
            types: vec!["patent".into(), "project".into(), "award".into()],
            force: false,
            dry_run: false,
            batch_size: 2000,
            rebuild_stats: false,
        };
        let mut input = std::env::args().skip(1);
        while let Some(arg) = input.next() {
            match arg.as_str() {
                "--types" => {
                    args.types.clear();
                    for kind in input.next().ok_or("缺少成果类型")?.split(',') {
                        if !matches!(kind, "patent" | "project" | "award" | "paper") {
                            return Err("成果类型无效".into());
                        }
                        if !args.types.iter().any(|v| v == kind) {
                            args.types.push(kind.into());
                        }
                    }
                }
                "--batch-size" => {
                    args.batch_size = input.next().ok_or("缺少批量大小")?.parse()?;
                    if args.batch_size <= 0 {
                        return Err("批量大小必须为正整数".into());
                    }
                }
                "--force" => args.force = true,
                "--dry-run" => args.dry_run = true,
                "--rebuild-stats" => args.rebuild_stats = true,
                _ => return Err(USAGE.into()),
            }
        }
        Ok(args)
    }
}

async fn backfill(pool: &PgPool, kind: &str, args: &Args) -> Result<u64> {
    let (mut last, mut total, mut covered, mut changed) = (0i64, 0u64, 0u64, 0u64);
    let mut counts = HashMap::<String, u64>::new();
    loop {
        let rows: Vec<(i64, String, Vec<String>)> = sqlx::query_as(
            "SELECT id,title,keywords FROM achievements WHERE type=$1 AND id>$2 ORDER BY id LIMIT $3"
        )
        .bind(kind)
        .bind(last)
        .bind(args.batch_size)
        .fetch_all(pool)
        .await?;
        if rows.is_empty() {
            break;
        }
        let mut updates = Vec::new();
        for (id, title, mut words) in rows {
            last = id;
            total += 1;
            if words.is_empty() || args.force {
                let extracted = extract_for_achievement(kind, &title);
                if words != extracted && (kind != "paper" || !extracted.is_empty()) {
                    words = extracted;
                    updates.push(json!({"id":id,"keywords":words}));
                }
            }
            covered += u64::from(!words.is_empty());
            words.sort_unstable();
            words.dedup();
            for word in words {
                *counts.entry(word).or_default() += 1;
            }
        }
        if args.dry_run {
            changed = updates.len() as u64;
            break;
        }
        if !updates.is_empty() {
            changed += sqlx::query(
                "UPDATE achievements a SET keywords=b.keywords, updated_at=CURRENT_TIMESTAMP
                 FROM jsonb_to_recordset($1) b(id bigint, keywords text[])
                 WHERE a.id=b.id AND ($2 OR cardinality(a.keywords)=0)",
            )
            .bind(sqlx::types::Json(updates))
            .bind(args.force)
            .execute(pool)
            .await?
            .rows_affected();
        }
    }
    let mut preview: Vec<_> = counts.into_iter().collect();
    preview.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    preview.truncate(if args.dry_run { 40 } else { 25 });
    let label = if args.dry_run {
        "样本预计"
    } else {
        "实际"
    };
    println!(
        "{kind} {label}更新 {changed} 条，覆盖 {covered}/{total}（{:.2}%），高频词 {preview:?}",
        covered as f64 * 100.0 / total.max(1) as f64
    );
    Ok(changed)
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse()?;
    let pool = connect_pg_pool(&std::env::var("DATABASE_URL")?, 2).await?;
    let mut changed = 0;
    for kind in &args.types {
        changed += backfill(&pool, kind, &args).await?;
    }
    if args.dry_run {
        return Ok(());
    }
    sqlx::query("ANALYZE achievements").execute(&pool).await?;
    if args.rebuild_stats {
        share_mod_stats::rebuild_statistics(&pool).await?;
        println!("已重建全部统计汇总。");
    } else if changed > 0 {
        share_mod_stats::request_statistics_rebuild(&pool).await?;
        println!("已请求刷新统计汇总，下一轮 share-projector 将执行重建。");
    }
    Ok(())
}
