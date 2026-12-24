//! 按机构和原始署名处理真实、已发布的成果。模型调用不占用写事务。
use serde_json::{Value, json};
use share_core::AppError;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{collections::BTreeMap, sync::Arc};
use tokio::{sync::Semaphore, task::JoinSet};
use uuid::Uuid;

use super::batch_write;
use super::{
    candidates::{self, Cluster, NameIndex},
    dismiss::{Decision, DismissCandidateRequest},
    profiles::evaluate_cluster,
};
use crate::{
    contributor::ambiguous,
    scholar_tx::{Result, db, invalid},
};

const HAIDIAN: [&str; 5] = [
    "北京航空航天大学",
    "清华大学",
    "北京大学",
    "北京理工大学",
    "北京邮电大学",
];

struct Options {
    names: Vec<String>,
    min: i64,
    create: i64,
    link: i64,
    dismiss: i64,
    dedup: bool,
    max: Option<i64>,
    concurrency: usize,
    apply: bool,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut opts = Self {
            names: HAIDIAN.map(String::from).into(),
            min: 2,
            create: 3,
            link: 90,
            dismiss: 85,
            dedup: false,
            max: None,
            concurrency: 8,
            apply: false,
        };
        while let Some(flag) = args.next() {
            let mut value = || {
                args.next()
                    .filter(|s| !s.starts_with("--"))
                    .ok_or_else(|| invalid("选项缺少参数"))
            };
            let mut number = || value()?.parse::<i64>().map_err(|_| invalid("请输入整数"));
            match flag.as_str() {
                "--haidian5" => opts.names = HAIDIAN.map(String::from).into(),
                "--org-names" => {
                    opts.names = value()?
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect()
                }
                "--min-works" => opts.min = number()?,
                "--create-min-works" => opts.create = number()?,
                "--auto-link-threshold" => opts.link = number()?,
                "--dismiss-threshold" => opts.dismiss = number()?,
                "--max-clusters" => opts.max = Some(number()?),
                "--concurrency" => {
                    opts.concurrency = number()?.try_into().map_err(|_| invalid("并发数无效"))?
                }
                "--dedup-scholars" => opts.dedup = true,
                "--apply" => opts.apply = true,
                _ => return Err(invalid("未知选项，请使用 --help 查看用法")),
            }
        }
        if opts.names.is_empty()
            || opts.min < 1
            || opts.create < 0
            || opts.max.is_some_and(|n| n < 1)
            || !(0..=100).contains(&opts.link)
            || !(0..=100).contains(&opts.dismiss)
            || !(1..=Semaphore::MAX_PERMITS).contains(&opts.concurrency)
        {
            return Err(invalid(
                "机构不能为空，数量须为正整数，创建数量可为零，置信度范围为 0 至 100",
            ));
        }
        Ok(opts)
    }

    fn can_create(&self, g: &Cluster) -> bool {
        self.create > 0
            && g.works >= self.create
            && (2..=4).contains(&g.raw_name.chars().count())
            && g.raw_name
                .chars()
                .all(|c| matches!(c,'一'..='鿿'|'㐀'..='䶿'))
            && !ambiguous(&g.raw_name)
    }
}

enum Job {
    Link(Cluster, Vec<Uuid>),
    Merge((Uuid, i64), (Uuid, i64)),
}

#[derive(Default)]
struct Scores {
    same: Vec<(Uuid, i64)>,
    different: Vec<(Uuid, i64)>,
    failed: bool,
}
impl Scores {
    fn add(&mut self, id: Uuid, reply: &Value, threshold: i64, dismiss: i64) {
        if reply["used_llm"] != true {
            self.failed = true;
            return;
        }
        let score = reply["confidence"].as_i64().unwrap_or_default();
        match reply["verdict"].as_str() {
            Some("likely_same") if score >= threshold => self.same.push((id, score)),
            Some("different") if score >= dismiss => self.different.push((id, score)),
            _ => {}
        }
    }
    fn winner(&self) -> Option<(Uuid, i64)> {
        match self.same.as_slice() {
            [one] if !self.failed => Some(*one),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Outcome {
    action: &'static str,
    contributions: usize,
    dismissed: usize,
}

async fn process(pool: &PgPool, opts: &Options, actor: Option<i64>, job: Job) -> Result<Outcome> {
    let mut scores = Scores::default();
    match &job {
        Job::Link(g, ids) => {
            for &id in ids {
                let answer = evaluate_cluster(pool, id, None, &g.ids).await?;
                scores.add(id, &answer, opts.link, opts.dismiss);
            }
        }
        Job::Merge((id, _), (other, _)) => {
            let answer = evaluate_cluster(pool, *id, Some(*other), &[]).await?;
            scores.add(*id, &answer, 95, opts.dismiss);
        }
    }
    let request = Uuid::new_v4().to_string();
    let mut result = Outcome {
        action: if scores.failed {
            "llm_unavailable"
        } else if scores.same.len() > 1 {
            "ambiguous"
        } else {
            "skipped"
        },
        ..Default::default()
    };
    let mut tx = pool.begin().await.map_err(db)?;
    let winner = scores.winner();
    for (id, score) in scores.different {
        let (secondary, org, raw) = match &job {
            Job::Link(g, _) => (None, Some(g.organization_id), Some(g.raw_name.clone())),
            Job::Merge(_, other) => (Some(other.0), None, None),
        };
        let exclusion = DismissCandidateRequest {
            pair_kind: if secondary.is_some() {
                "scholar_merge"
            } else {
                "contribution_link"
            }
            .into(),
            primary_scholar_id: id,
            secondary_scholar_id: secondary,
            organization_id: org,
            raw_name: raw,
            reason: Some(format!("AI 判定为不同学者，置信度 {score}")),
        };
        if let Some(actor) = actor {
            result.dismissed += usize::from(exclusion.record(&mut tx, actor, &request).await?);
        } else {
            result.dismissed += 1;
        }
    }
    let reason = winner.map_or_else(
        || "同机构活跃中文署名未匹配到已有学者".to_owned(),
        |(_, score)| format!("AI 判定为同一学者，置信度 {score}"),
    );
    let decision = actor.map(|actor| Decision {
        actor,
        request_id: &request,
        reason: &reason,
    });
    match job {
        Job::Link(g, ids) if winner.is_some() || (ids.is_empty() && opts.can_create(&g)) => {
            let count =
                batch_write::link(&mut tx, &g, winner.map(|v| v.0), decision.as_ref()).await?;
            if count > 0 {
                result.action = if winner.is_some() { "link" } else { "create" };
                result.contributions = count;
            }
        }
        Job::Merge(a, b)
            if winner.is_some() && batch_write::merge(&mut tx, a, b, decision.as_ref()).await? =>
        {
            result.action = "merge";
        }
        _ => {}
    }
    tx.commit().await.map_err(db)?;
    Ok(result)
}

#[derive(Default, serde::Serialize)]
struct Summary {
    dry_run: bool,
    processed: usize,
    actions: BTreeMap<&'static str, usize>,
    contributions: usize,
    dismissals: usize,
    errors: usize,
}

async fn execute(
    pool: &PgPool,
    opts: Arc<Options>,
    actor: Option<i64>,
    jobs: Vec<Job>,
    summary: &mut Summary,
) -> Result<()> {
    let semaphore = Arc::new(Semaphore::new(opts.concurrency));
    let mut tasks = JoinSet::new();
    let mut jobs = jobs.into_iter();
    loop {
        while tasks.len() < opts.concurrency {
            let Some(job) = jobs.next() else { break };
            let pool = pool.clone();
            let opts = opts.clone();
            let permit = semaphore.clone().acquire_owned().await.unwrap();
            tasks.spawn(async move {
                let _permit = permit;
                process(&pool, &opts, actor, job).await
            });
        }
        let Some(next) = tasks.join_next().await else {
            break;
        };
        summary.processed += 1;
        match next.map_err(|_| AppError::Internal("消歧任务意外中止".into()))? {
            Ok(out) => {
                *summary.actions.entry(out.action).or_default() += 1;
                summary.contributions += out.contributions;
                summary.dismissals += out.dismissed;
            }
            Err(e) => {
                summary.errors += 1;
                eprintln!(
                    "第 {} 组处理失败，{}",
                    summary.processed,
                    e.to_response("").code
                );
            }
        }
        if summary.processed.is_multiple_of(50) {
            eprintln!(
                "已处理 {} 组，失败 {} 组",
                summary.processed, summary.errors
            );
        }
    }
    Ok(())
}

pub async fn run(args: impl Iterator<Item = String>) -> Result<()> {
    let mut args = args.peekable();
    if args.peek().is_some_and(|s| s == "--help" || s == "-h") {
        println!(
            "默认预演海淀五校。用法 batch-disambiguate [--haidian5 | --org-names 机构一,机构二] [--min-works 2] [--create-min-works 3] [--auto-link-threshold 90] [--dismiss-threshold 85] [--dedup-scholars] [--max-clusters N] [--concurrency 8] [--apply]"
        );
        return Ok(());
    }
    let opts = Arc::new(Options::parse(args)?);
    let url = std::env::var("DATABASE_URL").map_err(|_| invalid("未设置 DATABASE_URL"))?;
    let pool = PgPoolOptions::new().connect(&url).await.map_err(db)?;
    let actor = if opts.apply {
        Some(
            sqlx::query_scalar("SELECT id FROM accounts WHERE is_admin ORDER BY id LIMIT 1")
                .fetch_optional(&pool)
                .await
                .map_err(db)?
                .ok_or_else(|| invalid("找不到管理员账号"))?,
        )
    } else {
        None
    };
    let mut summary = Summary {
        dry_run: !opts.apply,
        ..Default::default()
    };
    let groups = candidates::clusters(&pool, None, &opts.names, opts.min, opts.max).await?;
    let scholars = candidates::link_scholars(&pool, &groups, true).await?;
    let index = NameIndex::new(&scholars);
    let jobs = groups
        .into_iter()
        .map(|g| {
            let ids = index.links(&g).into_iter().map(|(s, _)| s.id).collect();
            Job::Link(g, ids)
        })
        .collect();
    execute(&pool, opts.clone(), actor, jobs, &mut summary).await?;
    if opts.dedup {
        let people = candidates::merge_scholars(&pool, None, &opts.names, None).await?;
        let excluded = candidates::excluded_pairs(&pool).await?;
        let jobs = NameIndex::new(&people)
            .pairs(
                &people,
                excluded,
                true,
                opts.max.map_or(usize::MAX, |v| v as usize),
            )
            .into_iter()
            .map(|(a, b, _)| Job::Merge((a.id, a.version), (b.id, b.version)))
            .collect();
        execute(&pool, opts, actor, jobs, &mut summary).await?;
    }
    println!("{}", json!(summary));
    if summary.errors > 0 || summary.actions.contains_key("llm_unavailable") {
        return Err(AppError::Internal(
            "部分组未能完成研判，请检查批处理汇总".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_creation_thresholds() {
        let opts = Options::parse(std::iter::empty()).unwrap();
        assert!(!opts.apply && !opts.dedup);
        assert_eq!(
            (
                opts.names.len(),
                opts.concurrency,
                opts.min,
                opts.create,
                opts.link,
                opts.dismiss
            ),
            (5, 8, 2, 3, 90, 85)
        );
        let mut g = Cluster {
            organization_id: Uuid::nil(),
            raw_name: "郭雷".into(),
            works: 3,
            total: 5,
            ids: vec![],
        };
        assert!(opts.can_create(&g));
        for raw in ["郭", "张 三", "某大学", "张三1", "研究院"] {
            g.raw_name = raw.into();
            assert!(!opts.can_create(&g));
        }
        for args in [
            ["--concurrency", "0"],
            ["--auto-link-threshold", "101"],
            ["--org-names", ","],
        ] {
            assert!(Options::parse(args.map(String::from).into_iter()).is_err());
        }
    }
    #[test]
    fn only_one_model_match_can_win() {
        let mut scores = Scores::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let mut answer = json!({"verdict":"likely_same","confidence":90,"used_llm":true});
        scores.add(a, &answer, 90, 85);
        assert_eq!(scores.winner(), Some((a, 90)));
        scores.add(b, &answer, 90, 85);
        assert!(scores.winner().is_none());
        let mut scores = Scores::default();
        answer["verdict"] = json!("different");
        scores.add(a, &answer, 90, 85);
        assert_eq!(scores.different, vec![(a, 90)]);
        answer["verdict"] = json!("likely_same");
        scores.add(b, &answer, 90, 85);
        answer["used_llm"] = json!(false);
        scores.add(a, &answer, 90, 85);
        assert!(scores.winner().is_none());
    }
}
