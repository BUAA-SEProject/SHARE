//! 领取任务、并发研判、按项提交。模型请求期间不持有数据库连接或事务。
use super::{
    batch_write,
    candidates::{Card, Catalog},
    profiles::{MultiDecision, MultiOutcome, evaluate_cluster, evaluate_multi_candidates},
    reviews, runs,
};
use crate::scholar_tx::{Result, conflict, db};
use serde_json::{Value, json};
use share_core::{AppError, AppState};
use share_domain::AuditResult;
use share_storage::{AuditLogInput, PgTx, record_audit_in_tx};
use sqlx::{Acquire, FromRow, PgPool};
use tokio::{
    task::JoinSet,
    time::{Duration, timeout},
};
use uuid::Uuid;

#[derive(FromRow)]
struct Run {
    id: i64,
    public_id: Uuid,
    organization_id: Option<Uuid>,
    scope_type: String,
    tasks: Vec<String>,
    max_items: i32,
    cancel_requested: bool,
    status: String,
    current_phase: String,
    mode: String,
    min_confidence: f32,
}

async fn discover(tx: &mut PgTx<'_>, run: &Run) -> Result<()> {
    let org = run.organization_id;
    if run.scope_type == "organization" && org.is_none() {
        return Err(conflict());
    }
    let catalog = Catalog::load(tx, org).await?;
    let enabled = |name: &str| run.tasks.iter().any(|s| s == name);
    let (groups, unmatched): (Vec<_>, Vec<_>) = if enabled("contribution_link") {
        catalog
            .groups(tx, org)
            .await?
            .into_iter()
            .partition(|g| !g.candidates.is_empty())
    } else {
        Default::default()
    };
    let pairs = if enabled("scholar_merge") {
        catalog.pairs(tx).await?
    } else {
        vec![]
    };
    let cases = if enabled("review_cases") {
        reviews::discover(tx, &catalog, org, run.max_items).await?
    } else {
        vec![]
    };
    // 三类任务轮流取样，剩余名额用于记录没有候选的署名。
    let mut tracks = [groups.into_iter(), pairs.into_iter(), cases.into_iter()];
    let mut selected = Vec::new();
    let mut unmatched = unmatched.into_iter();
    let mut next = 0;
    while selected.len() < run.max_items as usize {
        let card = (0..3)
            .find_map(|_| {
                let i = next;
                next = (next + 1) % 3;
                tracks[i].next()
            })
            .or_else(|| unmatched.next());
        let Some(card) = card else {
            break;
        };
        selected.push(card);
    }
    // 同一署名只研判一次，复核单提供的额外候选也必须参加整组比较。
    let mut covered = std::collections::HashMap::new();
    for (index, card) in selected.iter().enumerate() {
        if !card.pair && card.review.is_none() {
            for credit in &card.credits {
                covered.insert((card.organization_id, credit.contribution_id), index);
            }
        }
    }
    for i in 0..selected.len() {
        let card = &mut selected[i];
        if let Some(case) = &mut card.review
            && !case.submitted
            && case.case_type == "identity_unknown"
            && let Some(group) = case
                .target_public_id
                .and_then(|id| covered.get(&(card.organization_id, id)))
        {
            case.covered_by_group = true;
            let candidates = card.candidates.clone();
            for candidate in candidates {
                if !selected[*group]
                    .candidates
                    .iter()
                    .any(|s| s.id == candidate.id)
                {
                    selected[*group].candidates.push(candidate);
                }
            }
        }
    }
    let mut items = vec![];
    for card in selected {
        let (kind, target, label) = if let Some(case) = &card.review {
            (
                "review_case",
                Some(case.id),
                format!("{} · {}", case.case_type, card.raw_name),
            )
        } else if card.pair {
            (
                "scholar_pair",
                Some(card.candidates[0].id),
                card.raw_name.clone(),
            )
        } else {
            ("contribution_group", None, card.raw_name.clone())
        };
        items.push(json!({"kind":kind,"key":card.key(),"org":card.organization_id,"label":label,"target":target,"payload":card}));
    }
    for chunk in items.chunks(200) {
        sqlx::query("INSERT INTO ai_governance_items(run_id,item_kind,item_key,organization_id,display_label,target_public_id,candidate_payload)
            SELECT $1,x.kind,x.key,o.id,left(x.label,512),x.target,x.payload
            FROM jsonb_to_recordset($2) x(kind text,key text,org uuid,label text,target uuid,payload jsonb)
            JOIN organizations o ON o.public_id=x.org AND o.status='active'
            ON CONFLICT (run_id,item_key) DO NOTHING")
            .bind(run.id).bind(json!(chunk)).execute(&mut **tx).await.map_err(db)?;
    }
    Ok(())
}

#[derive(FromRow)]
struct Item {
    id: i64,
    public_id: Uuid,
    lease_owner: String,
    candidate_payload: sqlx::types::Json<Card>,
}

async fn claim(pool: &PgPool) -> Result<Option<(Run, Vec<Item>)>> {
    let mut tx = pool.begin().await.map_err(db)?;
    let run:Option<Run>=sqlx::query_as("SELECT r.id,r.public_id,r.scope_type,o.public_id organization_id,r.tasks,r.max_items,
        r.cancel_requested,r.status,r.current_phase,r.mode,r.min_confidence
        FROM ai_governance_runs r LEFT JOIN organizations o ON o.id=r.organization_id AND o.status='active'
        WHERE r.status IN ('queued','running') ORDER BY r.cancel_requested DESC,r.updated_at,r.id LIMIT 1 FOR UPDATE OF r SKIP LOCKED")
        .fetch_optional(&mut *tx).await.map_err(db)?;
    let Some(run) = run else {
        return Ok(None);
    };
    if run.cancel_requested {
        runs::cancel_pending(&mut tx, run.id).await?;
    } else {
        if run.status == "queued" {
            sqlx::query("UPDATE ai_governance_runs SET status='running',current_phase='discovery',started_at=coalesce(started_at,now()),updated_at=now() WHERE id=$1")
                .bind(run.id).execute(&mut *tx).await.map_err(db)?;
            if run.current_phase != "retry" {
                let mut savepoint = tx.begin().await.map_err(db)?;
                if let Err(error) = discover(&mut savepoint, &run).await {
                    savepoint.rollback().await.map_err(db)?;
                    sqlx::query("UPDATE ai_governance_runs SET status='failed',current_phase='failed',finished_at=now(),error_message=$2,updated_at=now() WHERE id=$1")
                        .bind(run.id).bind(format!("候选发现失败，{}",error.to_response("").code)).execute(&mut *tx).await.map_err(db)?;
                    tx.commit().await.map_err(db)?;
                    return Ok(None);
                }
                savepoint.commit().await.map_err(db)?;
            }
        }
        sqlx::query("UPDATE ai_governance_items SET status='pending',lease_owner=NULL,lease_expires_at=NULL,updated_at=now()
            WHERE run_id=$1 AND status='processing' AND lease_expires_at<now()")
            .bind(run.id).execute(&mut *tx).await.map_err(db)?;
    }
    let items=sqlx::query_as("WITH picked AS (SELECT id FROM ai_governance_items WHERE run_id=$1 AND status='pending'
        ORDER BY id LIMIT 6 FOR UPDATE SKIP LOCKED)
        UPDATE ai_governance_items i SET status='processing',lease_owner=$2,lease_expires_at=now()+interval '180 seconds',
        attempts=attempts+1,updated_at=now() FROM picked WHERE i.id=picked.id RETURNING i.id,i.public_id,i.lease_owner,i.candidate_payload")
        .bind(run.id).bind(Uuid::new_v4().to_string()).fetch_all(&mut *tx).await.map_err(db)?;
    runs::progress(&mut tx, run.id).await?;
    tx.commit().await.map_err(db)?;
    Ok(Some((run, items)))
}

#[derive(Debug)]
pub(super) struct Plan {
    pub action: &'static str,
    pub winner: Option<Uuid>,
    pub used_llm: bool,
    pub reason: String,
    confidence: Option<f32>,
}

impl Plan {
    fn new(action: &'static str, reason: &str) -> Self {
        Self {
            action,
            winner: None,
            used_llm: false,
            reason: reason.into(),
            confidence: None,
        }
    }
    fn failed() -> Self {
        Self::new("failed", "模型未配置、请求超时或返回无效，整组可重试")
    }
    pub(super) fn score(answers: &[(Uuid, Value)], pair: bool, min: f32) -> Self {
        let mut winners = vec![];
        let mut confidence = 1.0_f32;
        let mut ambiguous = false;
        let mut reasons = Vec::new();
        for (id, answer) in answers {
            let Some(score) = answer["confidence"]
                .as_i64()
                .filter(|v| (0..=100).contains(v))
            else {
                return Self::failed();
            };
            if answer["used_llm"] != true {
                return Self::failed();
            }
            confidence = confidence.min(score as f32 / 100.);
            match answer["verdict"].as_str() {
                Some("likely_same") => winners.push(*id),
                Some("different") => {}
                Some("uncertain") => ambiguous = true,
                _ => return Self::failed(),
            }
            if let Some(text) = answer["reasons"][0].as_str() {
                reasons.push(text);
            }
        }
        let (action, reason) = match winners.as_slice() {
            _ if ambiguous || confidence < min => ("manual_review", "证据不足或置信度低于阈值"),
            [_] if pair => ("merge", "两份学者资料匹配"),
            [_] => ("link", "仅一位学者匹配，其余候选均已排除"),
            [] => ("dismiss", "所有候选均不匹配，保留独立记录"),
            _ => ("manual_review", "多位学者同时匹配"),
        };
        let joined = reasons
            .into_iter()
            .take(2)
            .map(|s| s.trim().trim_end_matches(['。', '；', ';']))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("；");
        let full_reason = if joined.is_empty() {
            format!("{reason}。")
        } else {
            format!("{reason}：{joined}。")
        };
        Self {
            action,
            winner: if matches!(action, "merge" | "link") {
                winners.first().copied()
            } else {
                None
            },
            confidence: Some(confidence),
            used_llm: true,
            reason: full_reason.chars().take(300).collect(),
        }
    }

    pub(super) fn from_multi(outcome: &MultiOutcome, min: f32) -> Self {
        if !outcome.used_llm {
            return Self::failed();
        }
        let Some(conf) = outcome.confidence else {
            return Self::failed();
        };
        let (action, winner) = match outcome.decision {
            MultiDecision::Match if conf >= min && outcome.winner.is_some() => {
                ("link", outcome.winner)
            }
            MultiDecision::None if conf >= min => ("dismiss", None),
            _ => ("manual_review", None),
        };
        Self {
            action,
            winner,
            confidence: Some(conf),
            used_llm: true,
            reason: outcome.summary.chars().take(300).collect(),
        }
    }
}

async fn evaluate(pool: &PgPool, card: &Card, min: f32) -> Result<Plan> {
    if let Some(case) = &card.review {
        if case.submitted || case.case_type == "governance" {
            return Ok(Plan::new(
                "manual_review",
                "治理提案或用户提交的复核单须由人工处理",
            ));
        }
        if case.covered_by_group {
            return Ok(Plan::new(
                "skipped",
                "本次任务已将该复核单纳入同机构署名组统一研判",
            ));
        }
        if let Some(action) = case.deterministic() {
            return Ok(Plan::new(
                "resolve_case",
                if action == "link" {
                    "来源和候选已归入同一规范成果"
                } else {
                    "缺失字段的来源已隔离"
                },
            ));
        }
        if case.case_type != "identity_unknown" || card.credits.is_empty() {
            return Ok(Plan::new(
                "manual_review",
                "当前资料无法确定唯一安全的处理方式",
            ));
        }
    }
    if card.candidates.is_empty() {
        return Ok(Plan::new("skipped", "本机构没有可关联学者，保留未关联署名"));
    }
    let ids = card.sample_ids();
    if card.pair {
        let secondary = Some(card.candidates[1].id);
        let answer = evaluate_cluster(pool, card.candidates[0].id, secondary, &ids).await?;
        if answer["used_llm"] != true {
            return Ok(Plan::failed());
        }
        return Ok(Plan::score(&[(card.candidates[0].id, answer)], true, min));
    }

    let cand_ids: Vec<Uuid> = card.candidates.iter().map(|c| c.id).collect();
    let outcome =
        evaluate_multi_candidates(pool, &card.organization_name, &cand_ids, &ids).await?;
    let mut plan = Plan::from_multi(&outcome, min);
    // 单条复核单不能排除同一机构下其他同名署名的全部候选。
    if card.review.is_some() && plan.action == "dismiss" {
        plan.action = "skipped";
    }
    Ok(plan)
}

async fn save(pool: &PgPool, run: &Run, item: Item, mut plan: Plan) -> Result<()> {
    let mut tx = pool.begin().await.map_err(db)?;
    let active=sqlx::query("SELECT id FROM ai_governance_runs WHERE id=$1 AND status='running' AND NOT cancel_requested FOR UPDATE")
        .bind(run.id).fetch_optional(&mut *tx).await.map_err(db)?;
    if active.is_none() {
        return Ok(());
    }
    let owned=sqlx::query("SELECT id FROM ai_governance_items WHERE id=$1 AND status='processing' AND lease_owner=$2 AND lease_expires_at>clock_timestamp() FOR UPDATE")
        .bind(item.id).bind(&item.lease_owner).fetch_optional(&mut *tx).await.map_err(db)?;
    if owned.is_none() {
        return Ok(());
    }
    let card = &item.candidate_payload.0;
    let apply = run.mode == "apply";
    let mut result = json!({});
    let status = if matches!(plan.action, "link" | "merge" | "dismiss" | "resolve_case") {
        let mut sp = tx.begin().await.map_err(db)?;
        match batch_write::execute(&mut sp, run.id, card, &plan, apply).await {
            Ok(value) => {
                sp.commit().await.map_err(db)?;
                result = value;
                if !apply {
                    "dry_run_ready"
                } else if plan.action == "dismiss" {
                    "dismissed"
                } else {
                    "applied"
                }
            }
            Err(error) => {
                sp.rollback().await.map_err(db)?;
                if matches!(error, AppError::Conflict { .. } | AppError::NotFound(_)) {
                    plan.reason =
                        "归属、版本、排除记录、认领状态或身份资料存在冲突，转人工复核".into();
                    plan.action = "manual_review";
                } else {
                    plan.reason = format!("写入失败，{}", error.to_response("").code);
                    plan.action = "failed";
                }
                plan.action
            }
        }
    } else {
        plan.action
    };
    if let Some(id) = plan.winner {
        result["matched_scholar_id"] = json!(id);
    }
    let request = item.public_id.to_string();
    record_audit_in_tx(&mut tx,AuditLogInput{
        actor_kind:"system",actor_account_db_id:None,operator_id:None,operation_id:"ai_governance_item",
        target_kind:"ai_governance_item",target_public_id:Some(item.public_id),
        result:if status=="failed"{AuditResult::Failed}else{AuditResult::Succeeded},
        before_version:None,after_version:None,reason:Some(&plan.reason),request_id:&request,
        details:json!({"run_id":run.public_id,"status":status,"decision":plan.action,"used_llm":plan.used_llm,"result":result}),
    }).await?;
    sqlx::query("UPDATE ai_governance_items SET status=$2,decision=$3,confidence=$4,used_llm=$5,rationale=$6,
        result_payload=$7,error_message=$8,model_name=left($9,128),lease_owner=NULL,lease_expires_at=NULL,updated_at=now() WHERE id=$1")
        .bind(item.id).bind(status).bind(plan.action).bind(plan.confidence).bind(plan.used_llm).bind(&plan.reason)
        .bind(result).bind((status=="failed").then_some(&plan.reason)).bind(plan.used_llm.then(super::configured_model).flatten())
        .execute(&mut *tx).await.map_err(db)?;
    runs::progress(&mut tx, run.id).await?;
    tx.commit().await.map_err(db)?;
    Ok(())
}

pub async fn run_ai_governance_worker_tick(state: &AppState) -> Result<usize> {
    let Some((run, items)) = claim(&state.pool).await? else {
        return Ok(0);
    };
    let count = items.len();
    let mut jobs = JoinSet::new();
    for item in items {
        let pool = state.pool.clone();
        let min = run.min_confidence;
        jobs.spawn(async move {
            let plan = match timeout(
                Duration::from_secs(150),
                evaluate(&pool, &item.candidate_payload, min),
            )
            .await
            {
                Ok(Ok(plan)) => plan,
                Ok(Err(AppError::NotFound(_) | AppError::Unprocessable { .. })) => {
                    Plan::new("manual_review", "对象已变更，需重新核对")
                }
                Ok(Err(_)) => Plan::new("failed", "读取候选证据失败，可重试"),
                Err(_) => Plan::failed(),
            };
            (item, plan)
        });
    }
    while let Some(job) = jobs.join_next().await {
        let (item, plan) = job.map_err(|_| AppError::Internal("治理任务中断".into()))?;
        save(&state.pool, &run, item, plan).await?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn submitted_and_governance_cases_never_reach_the_model() {
        let pool = sqlx::postgres::PgPoolOptions::new().connect_lazy_with(Default::default());
        let mut card:Card=serde_json::from_value(json!({
            "organization_id":Uuid::new_v4(),"organization_name":"甲大学","raw_name":"甲",
            "credits":[],"candidates":[],"pair":false,
            "review":{"id":Uuid::new_v4(),"version":1,"case_type":"field_missing",
                "submitted":true,"quarantine_reason":"missing_title","source_record_ids":[Uuid::new_v4()],"candidates":[]}
        })).unwrap();
        for (kind, submitted, expected) in [
            ("field_missing", true, "manual_review"),
            ("identity_unknown", true, "manual_review"),
            ("governance", false, "manual_review"),
            ("possible_duplicate", false, "manual_review"),
            ("identifier_conflict", false, "manual_review"),
            ("field_missing", false, "resolve_case"),
        ] {
            let case = card.review.as_mut().unwrap();
            case.case_type = kind.into();
            case.submitted = submitted;
            let plan = evaluate(&pool, &card, 0.9).await.unwrap();
            assert_eq!(plan.action, expected);
            assert!(!plan.used_llm);
        }
    }

    #[test]
    fn low_confidence_or_invalid_scores_cannot_be_applied() {
        for (score, expected) in [
            (89, "manual_review"),
            (90, "merge"),
            (101, "failed"),
            (-1, "failed"),
        ] {
            let answer = json!({"verdict":"likely_same","used_llm":true,"confidence":score});
            assert_eq!(
                Plan::score(&[(Uuid::new_v4(), answer)], true, 0.90).action,
                expected
            );
        }
    }

    #[test]
    fn requires_complete_group_and_unique_winner() {
        let answer = |verdict: &str, used: bool| {
            (
                Uuid::new_v4(),
                json!({"verdict":verdict,"used_llm":used,"confidence":95}),
            )
        };
        for (verdict, used, expected) in [
            ("different", false, "failed"),
            ("likely_same", true, "manual_review"),
            ("uncertain", true, "manual_review"),
            ("different", true, "link"),
        ] {
            let plan = Plan::score(
                &[answer("likely_same", true), answer(verdict, used)],
                false,
                0.90,
            );
            assert_eq!(plan.action, expected);
        }
        assert_eq!(
            Plan::score(
                &[answer("different", true), answer("likely_same", false)],
                false,
                0.90
            )
            .action,
            "failed"
        );
    }

    #[test]
    fn multi_selection_maps_to_link_dismiss_manual_or_failed() {
        use super::super::profiles::{MultiDecision, MultiSelection, validate_multi_selection};
        let ids = [Uuid::from_u128(10), Uuid::from_u128(20)];
        let good = validate_multi_selection(
            MultiSelection {
                decision: MultiDecision::Match,
                matched_index: Some(2),
                finalist_indices: vec![],
                confidence: 95,
                summary: "唯一匹配 [2] Zhiqiang Chen，均聚焦静态 CT 重建。；".into(),
            },
            &ids,
        )
        .unwrap();
        let plan = Plan::from_multi(&good, 0.90);
        assert_eq!(plan.action, "link");
        assert_eq!(plan.winner, Some(ids[1]));
        assert_eq!(plan.reason, "唯一匹配 [2] Zhiqiang Chen，均聚焦静态 CT 重建。");

        let none_high = validate_multi_selection(
            MultiSelection {
                decision: MultiDecision::None,
                matched_index: None,
                finalist_indices: vec![],
                confidence: 94,
                summary: "待归属成果为 OLED 材料，全部同名候选均在电力与城市计算领域".into(),
            },
            &ids,
        )
        .unwrap();
        assert_eq!(Plan::from_multi(&none_high, 0.90).action, "dismiss");
        assert_eq!(Plan::from_multi(&none_high, 0.95).action, "manual_review");

        assert!(
            validate_multi_selection(
                MultiSelection {
                    decision: MultiDecision::Match,
                    matched_index: Some(3),
                    finalist_indices: vec![],
                    confidence: 95,
                    summary: "越界".into(),
                },
                &ids,
            )
            .is_none()
        );
        assert!(
            validate_multi_selection(
                MultiSelection {
                    decision: MultiDecision::Uncertain,
                    matched_index: None,
                    finalist_indices: vec![1, 2],
                    confidence: 105,
                    summary: "越界分数".into(),
                },
                &ids,
            )
            .is_none()
        );
    }
}
