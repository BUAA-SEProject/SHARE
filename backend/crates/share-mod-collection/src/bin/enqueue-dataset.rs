//! 将 gen-dataset 默认目录下的内部数据集交给采集调度器。
use serde_json::{Value, json};
use share_storage::{AppConfig, connect_pg_pool};
use std::{env, fs::File, path::Path};
use uuid::Uuid;

const USAGE: &str = "用法：enqueue-dataset <数据集名称> [real|simulated]";

fn dataset(
    name: &str,
    requested: Option<&str>,
) -> Result<(&'static str, &'static str), &'static str> {
    let (scope, code) = match name {
        "real-seed-487-v1" => ("real", "real_seed_487"),
        "demo-supplement-10000-v1" => ("simulated", "demo_simulated"),
        "cr02-simulated-v1" => ("simulated", "cr02_simulated"),
        _ => return Err("仅支持 gen-dataset 生成的三个内部数据集"),
    };
    if requested.is_some_and(|s| s != scope) {
        return Err("数据范围与数据集不符");
    }
    Ok((scope, code))
}

#[tokio::main]
async fn main() -> Result<(), &'static str> {
    let mut args = env::args().skip(1);
    let name = args.next().ok_or(USAGE)?;
    let requested = args.next();
    if args.next().is_some() {
        return Err(USAGE);
    }
    let (scope, code) = dataset(&name, requested.as_deref())?;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../data/generated")
        .join(&name);
    let manifest: Value = serde_json::from_reader(
        File::open(dir.join("dataset_manifest.json")).map_err(|_| "未找到数据集清单")?,
    )
    .map_err(|_| "数据集清单格式错误")?;
    if manifest["dataset_name"] != name
        || manifest["data_scope"] != scope
        || !dir.join("records.jsonl").is_file()
    {
        return Err("数据集清单不匹配或缺少 records.jsonl");
    }
    let config = AppConfig::from_env().map_err(|_| "无法加载运行配置")?;
    let pool = connect_pg_pool(&config.database_url, 1)
        .await
        .map_err(|_| "无法连接数据库")?;
    let mut tx = pool.begin().await.map_err(|_| "无法开启事务")?;
    let admin: i64 = sqlx::query_scalar(
        "SELECT id FROM accounts WHERE status='active' AND is_admin ORDER BY id LIMIT 1",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| "需要启用的管理员账号")?;
    sqlx::query(
        "INSERT INTO data_sources(source_code,name,acquisition_method,allowed_types,use_basis,mapping_version,status,last_reviewed_at)
         VALUES ($1,$2,'file',ARRAY['paper','patent','project','award'],'内部数据集导入','dataset-v1','enabled',now())
         ON CONFLICT (source_code) DO NOTHING")
        .bind(code).bind(&name).execute(&mut *tx).await.map_err(|_| "无法登记数据集来源")?;
    let source: i64 = sqlx::query_scalar(
        "SELECT id FROM data_sources WHERE source_code=$1 AND status='enabled'
         AND acquisition_method='file' AND mapping_version='dataset-v1' AND credential_ref IS NULL
         AND allowed_types @> ARRAY['paper','patent','project','award'] FOR UPDATE",
    )
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| "内部来源已停用或配置不匹配")?;
    let task: Uuid = sqlx::query_scalar(
        "INSERT INTO collection_tasks(source_id,data_scope,scope_params,mapping_version,created_by)
         VALUES ($1,$2,$3,'dataset-v1',$4) ON CONFLICT DO NOTHING RETURNING public_id",
    )
    .bind(source)
    .bind(scope)
    .bind(json!({"dataset_name":name,"data_scope":scope}))
    .bind(admin)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| "任务创建失败")?
    .ok_or("该来源已有活动任务")?;
    tx.commit().await.map_err(|_| "入队事务提交失败")?;
    println!("{task}");
    Ok(())
}

#[test]
fn only_enqueue_generated_datasets_with_matching_scope() {
    assert_eq!(dataset("real-seed-487-v1", None).unwrap().0, "real");
    assert_eq!(
        dataset("demo-supplement-10000-v1", None).unwrap().0,
        "simulated"
    );
    assert!(dataset("cr02-simulated-v1", Some("real")).is_err());
    assert!(dataset("../other", None).is_err());
}
