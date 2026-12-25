//! M2 只读评估。释放数据库快照后再访问模型服务。
#[path = "governance_eval/audit.rs"]
mod audit;
#[path = "governance_eval/provider.rs"]
mod provider;
#[path = "governance_eval/selection.rs"]
mod selection;
#[path = "governance_eval/snapshot.rs"]
mod snapshot;

use provider::{Call, Client, Meter, Offline, answer, cny};
use serde_json::{Value, json};
use share_mod_etl::{identity_engine::*, name_key::parse_name};
use sqlx::{Connection, PgConnection};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    time::Instant,
};
use tokio::task::JoinSet;
type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;

struct Args {
    output: PathBuf,
    cache: PathBuf,
    limit: usize,
    concurrency: usize,
}
impl Args {
    fn read() -> Result<Self> {
        let mut args = std::env::args().skip(1);
        let mut output = None;
        let mut cache = PathBuf::from("/tmp/m2_embed_cache.json");
        let mut limit = 60;
        let mut concurrency = 4;
        while let Some(k) = args.next() {
            let v = args.next().ok_or("参数缺少值")?;
            match k.as_str() {
                "--output" => output = Some(PathBuf::from(v)),
                "--embed-cache" => cache = v.into(),
                "--ab-limit" => limit = v.parse()?,
                "--concurrency" => concurrency = v.parse()?,
                _ => return Err("未知参数".into()),
            }
        }
        let output = output.ok_or("需要 --output")?;
        if output == cache || concurrency == 0 {
            return Err("输出和缓存必须分开，并发数必须大于零".into());
        }
        Ok(Self {
            output,
            cache,
            limit,
            concurrency,
        })
    }
}

async fn benchmark(client: Arc<Client>, calls: Vec<Call>, args: &Args) -> Result<(Value, Meter)> {
    let mut queues: BTreeMap<_, std::collections::VecDeque<_>> = BTreeMap::new();
    for c in calls {
        queues.entry(c.kind.clone()).or_default().push_back(c)
    }
    let mut chosen = vec![];
    for kinds in [&["patent", "project", "merge"][..], &["award", "paper"][..]] {
        loop {
            let before = chosen.len();
            for k in kinds {
                if chosen.len() < args.limit
                    && let Some(c) = queues.get_mut(*k).and_then(|q| q.pop_front())
                {
                    chosen.push(c)
                }
            }
            if chosen.len() == before {
                break;
            }
        }
    }
    let n = chosen.len();
    let mut agreement = 0;
    let mut high = [0; 2];
    let mut latency = [0; 2];
    let mut totals = [Meter::default(), Meter::default()];
    let mut disagreements = vec![];
    let mut replay = vec![];
    let mut tasks = JoinSet::new();
    let mut results = BTreeMap::new();
    for (i, c) in chosen.into_iter().enumerate() {
        let client = client.clone();
        tasks.spawn(async move {
            let b = client
                .complete(
                    &c.system,
                    &c.data,
                    &LlmOptions {
                        thinking_disabled: false,
                        reasoning_effort: Some("low".into()),
                        max_tokens: 2048,
                    },
                )
                .await?;
            Ok::<_, Error>((i, (c, b)))
        });
        if tasks.len() >= args.concurrency {
            let (i, r) = tasks.join_next().await.unwrap()??;
            results.insert(i, r);
        }
    }
    while let Some(r) = tasks.join_next().await {
        let (i, r) = r??;
        results.insert(i, r);
    }
    for (c, b) in results.into_values() {
        for (j, r) in [&c.a, &b].iter().enumerate() {
            totals[j].add(&r.usage);
            high[j] += usize::from(r.answer.confidence >= 0.85);
            latency[j] += r.latency;
        }
        let a = &c.a.answer;
        let y = &b.answer;
        let row = json!({
            "block_key": c.block,
            "call_kind": c.kind,
            "subject_id": c.subject,
            "subject_summary": c.data["subject"],
            "candidates": c.data["candidates"],
            "a_choice": a.choice,
            "a_conf": a.confidence,
            "a_reason": a.reason,
            "b_choice": y.choice,
            "b_conf": y.confidence,
            "b_reason": y.reason,
            "b_answer": answer(y),
            "b_usage": b.usage.json(),
            "b_latency_ms": b.latency,
        });
        if a.choice == y.choice {
            agreement += 1
        } else {
            disagreements.push(row.clone())
        }
        replay.push(row)
    }
    let [a, b] = totals;
    let avg = |v: f64| (n > 0).then_some(v / n as f64);
    Ok((
        json!({
            "total_ab_calls": n,
            "choice_agreement_count": agreement,
            "choice_agreement_rate": avg(agreement as f64),
            "a_high_conf_rate": avg(high[0] as f64),
            "b_high_conf_rate": avg(high[1] as f64),
            "a_avg_completion_tokens": avg(a.out as f64),
            "b_avg_completion_tokens": avg(b.out as f64),
            "a_avg_latency_ms": avg(latency[0] as f64),
            "b_avg_latency_ms": avg(latency[1] as f64),
            "a_cost_offpeak_cny": cny(a.off),
            "b_cost_offpeak_cny": cny(b.off),
            "a_cost_peak_cny": cny(a.peak),
            "b_cost_peak_cny": cny(b.peak),
            "disagreements": disagreements,
            "replay": replay,
        }),
        b,
    ))
}

async fn run() -> Result<bool> {
    let args = Args::read()?;
    let client = Arc::new(Client::load(&args.cache)?);
    let mut db = PgConnection::connect(&std::env::var("DATABASE_URL")?).await?;
    let mut tx = db
        .begin_with("BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await?;
    let (merge_min,link_min):(f32,f32)=sqlx::query_as("SELECT auto_merge_min_confidence::real,auto_link_min_confidence::real FROM ai_governance_policy WHERE id=1").fetch_one(&mut *tx).await?;
    let settings = Arc::new(Settings {
        options: LlmOptions {
            thinking_disabled: true,
            reasoning_effort: None,
            max_tokens: 768,
        },
        high_stakes_options: None,
        merge_min,
        link_min,
    });
    let idx = snapshot::Index::read(&mut tx).await?;
    let mut gates = audit::Gates::default();
    let (mut global, max, layer0_merges) = audit::global(&idx, &mut gates)?;
    let mut blocks = vec![];
    for (k, selection) in selection::select(&idx, &max)? {
        let start = Instant::now();
        let mut block = snapshot::load(&mut tx, &idx, &k).await?;
        // 按生产执行顺序先在内存中应用 Layer 0 同 ORCID 零 Token 合并，再进入块内 Step 2/3。
        for &(survivor, absorbed) in &layer0_merges {
            if let (Some(si), Some(ai)) = (
                block.people.iter().position(|s| s.id == survivor),
                block.people.iter().position(|s| s.id == absorbed),
            ) && si != ai
            {
                let b = block.people[ai].clone();
                let a = &mut block.people[si];
                a.works.extend(&b.works);
                a.team.confirmed.extend(&b.team.confirmed);
                a.team.raw.extend(b.team.raw.iter().cloned());
                a.keys.extend(b.keys.clone());
                a.orgs.extend(&b.orgs);
                a.observed.extend(b.observed.iter().cloned());
                if a.orcid.is_none() {
                    a.orcid.clone_from(&b.orcid);
                }
                a.excluded.extend(&b.excluded);
                a.aliases.push(b.name.clone());
                a.aliases.extend(b.aliases.iter().cloned());
                a.organizations.extend(b.organizations.clone());
                block.people.remove(ai);
                for c in &mut block.credits {
                    for set in [&mut c.excluded, &mut c.mapped, &mut c.team.confirmed] {
                        if set.remove(&absorbed) {
                            set.insert(survivor);
                        }
                    }
                }
            }
        }
        blocks.push((
            format!("{}:{}", k.0, k.1),
            selection,
            block,
            start.elapsed().as_millis(),
        ));
    }
    global["database_orcid_audit"] = snapshot::shared_groups(&mut tx).await?;
    tx.rollback().await?;
    drop(db);
    drop(idx);
    eprintln!("[M2] 快照装载完成，共 {} 个块，开始运行 Variant A (thinking: disabled)", blocks.len());
    let synthetic = audit::stress(&settings).await?;
    gates.han += synthetic;
    let mut reports = BTreeMap::new();
    let mut records = BTreeMap::new();
    let mut embeddings = Meter::default();
    let mut llm = Meter::default();
    let mut tasks = JoinSet::new();
    let mut queue = blocks.into_iter();
    loop {
        while tasks.len() < args.concurrency {
            let Some((id, selection, block, load)) = queue.next() else {
                break;
            };
            let model = Offline {
                client: client.clone(),
                block: id.clone(),
                log: Default::default(),
            };
            let settings = settings.clone();
            tasks.spawn(async move {
                let start = Instant::now();
                let plan = block.solve(&model, &settings).await?;
                Ok::<_, Error>((
                    id,
                    selection,
                    block,
                    load,
                    plan,
                    model.log.into_inner().unwrap(),
                    start.elapsed().as_millis(),
                ))
            });
        }
        let Some(r) = tasks.join_next().await else {
            break;
        };
        let (id, selection, block, load, plan, log, elapsed) = r??;
        let mut report = audit::outcomes(&block, plan, &log, &mut gates);
        embeddings.add(&log.embedding);
        for c in &log.calls {
            llm.add(&c.a.usage)
        }
        let metadata = json!({
            "block_id": id,
            "org_id": block.org,
            "key": block.key,
            "selection": selection,
            "load_ms": load,
            "embed_ms": log.embed_ms,
            "solve_ms": elapsed-log.embed_ms,
            "total_ms": load+elapsed,
            "embedding_usage": log.embedding.json(),
            "cache_misses": log.misses,
            "llm_calls": log.calls.iter().map(Call::json).collect::<Vec<_>>(),
        });
        if let Value::Object(fields) = metadata {
            report.as_object_mut().unwrap().extend(fields);
        }
        records.insert(id.clone(), log.calls);
        eprintln!(
            "[M2] 完成 {}/40: {} (load={}ms embed={}ms solve={}ms llm_calls={})",
            reports.len() + 1,
            id,
            load,
            log.embed_ms,
            elapsed.saturating_sub(log.embed_ms),
            records[&id].len()
        );
        if (reports.len() + 1) % 5 == 0 {
            let _ = client.save(&args.cache).await;
        }
        reports.insert(id, report);
    }
    client.save(&args.cache).await?;
    let (ab, b) = benchmark(client, records.into_values().flatten().collect(), &args).await?;
    let mut total = embeddings.clone();
    total.add(&llm);
    total.add(&b);
    let report = json!({
        "global": global,
        "blocks": reports.into_values().collect::<Vec<_>>(),
        "ab": ab,
        "hard_gates": gates.json(),
        "synthetic_cjk_failures": synthetic,
        "embedding_usage": embeddings.json(),
        "variant_a_usage": llm.json(),
        "variant_b_usage": b.json(),
        "total_usage": total.json(),
        "merge_min": merge_min,
        "link_min": link_min,
    });
    std::fs::write(&args.output, serde_json::to_vec_pretty(&report)?)?;
    println!(
        "五校学者 {} 人，署名桶 {} 个，评估 40 个，A 调用 {} 次，A/B 一致 {}/{}，低峰 {:.8} 元，高峰 {:.8} 元，硬门槛{}。",
        global["core5_scholars"],
        global["core5_total_buckets"],
        llm.calls,
        ab["choice_agreement_count"],
        ab["total_ab_calls"],
        cny(total.off),
        cny(total.peak),
        if gates.passed() {
            "通过"
        } else {
            "未通过"
        }
    );
    Ok(gates.passed())
}
#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            let reason = if e.is::<sqlx::Error>() {
                "数据库连接或快照加载失败".into()
            } else if e.is::<serde_json::Error>() {
                "模型响应或缓存格式无效".into()
            } else if e.is::<tokio::task::JoinError>() {
                "评估任务中断".into()
            } else {
                e.to_string()
            };
            eprintln!("评估失败，{reason}");
            ExitCode::FAILURE
        }
    }
}
