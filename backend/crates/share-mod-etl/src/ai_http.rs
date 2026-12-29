use axum::{
    Json,
    extract::{
        Extension, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::{HeaderMap, StatusCode},
};
use serde_json::Value;
use share_core::{AppError, AppState, RequestId, authenticate_request, verify_csrf_header};

use crate::{
    ai::{
        awards::ExtractAwardsRequest,
        candidates::{self, CandidateQuery},
        dismiss::DismissCandidateRequest,
        profiles::DisambiguateRequest,
    },
    scholar_input::invalid_input,
};

type Reply = Result<(StatusCode, Json<Value>), AppError>;

pub(crate) fn map_json_rejection(rejection: JsonRejection) -> AppError {
    if matches!(rejection, JsonRejection::JsonSyntaxError(_)) {
        return AppError::BadRequest {
            code: "INVALID_JSON",
            message: "JSON 格式错误".into(),
        };
    }
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return AppError::PayloadTooLarge("请求正文过大".into());
    }
    invalid_input("请求字段缺失、类型错误或包含未知字段")
}

pub(crate) async fn extract_awards(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<ExtractAwardsRequest>, JsonRejection>,
) -> Reply {
    let ctx = authenticate_request(&state.pool, &headers, request_id.0).await?;
    let session = ctx.require_admin()?;
    verify_csrf_header(&headers, session)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    Ok((StatusCode::OK, Json(input.extract(&state.pool).await?)))
}

pub(crate) async fn scholar_candidates(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    params: Result<Query<CandidateQuery>, QueryRejection>,
) -> Reply {
    let ctx = authenticate_request(&state.pool, &headers, request_id.0).await?;
    ctx.require_admin()?;
    let Query(query) = params.map_err(|_| invalid_input("机构编号或候选数量无效"))?;
    Ok((
        StatusCode::OK,
        Json(candidates::list(&state.pool, query).await?),
    ))
}

pub(crate) async fn disambiguate_scholars(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<DisambiguateRequest>, JsonRejection>,
) -> Reply {
    let ctx = authenticate_request(&state.pool, &headers, request_id.0).await?;
    let session = ctx.require_admin()?;
    verify_csrf_header(&headers, session)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    Ok((StatusCode::OK, Json(input.disambiguate(&state.pool).await?)))
}

pub(crate) async fn dismiss_candidate(
    State(state): State<AppState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<DismissCandidateRequest>, JsonRejection>,
) -> Reply {
    let ctx = authenticate_request(&state.pool, &headers, request_id.0).await?;
    let session = ctx.require_admin()?;
    verify_csrf_header(&headers, session)?;
    let Json(input) = payload.map_err(map_json_rejection)?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(share_storage::StorageError::from)?;
    input
        .record(&mut tx, session.account_db_id, &ctx.request_id)
        .await?;
    tx.commit()
        .await
        .map_err(share_storage::StorageError::from)?;
    Ok((StatusCode::OK, Json(serde_json::json!({"dismissed":true}))))
}

use crate::{ai::runs, scholar_tx::db};
use axum::extract::Path;
use uuid::Uuid;

pub(crate) async fn recent(
    State(state): State<AppState>,
    Extension(request): Extension<RequestId>,
    headers: HeaderMap,
    Query(query): Query<runs::Page>,
) -> Reply {
    authenticate_request(&state.pool, &headers, request.0)
        .await?
        .require_admin()?;
    Ok((
        StatusCode::OK,
        Json(runs::page(&state.pool, None, query).await?),
    ))
}

pub(crate) async fn items(
    State(state): State<AppState>,
    Extension(request): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(query): Query<runs::Page>,
) -> Reply {
    authenticate_request(&state.pool, &headers, request.0)
        .await?
        .require_admin()?;
    Ok((
        StatusCode::OK,
        Json(runs::page(&state.pool, Some(id), query).await?),
    ))
}

pub(crate) async fn detail(
    State(state): State<AppState>,
    Extension(request): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Reply {
    authenticate_request(&state.pool, &headers, request.0)
        .await?
        .require_admin()?;
    let mut conn = state.pool.acquire().await.map_err(db)?;
    Ok((StatusCode::OK, Json(runs::detail(&mut conn, id).await?)))
}

use crate::ai::{self, apply, budget::Policy, indexer};
use crate::scholar_tx::{
    conflict,
    undo::{self, UndoResult},
};
use serde::Deserialize;
use serde_json::json;

async fn authorize(
    state: &AppState,
    request: RequestId,
    headers: &HeaderMap,
    admin: bool,
    write: bool,
) -> Result<i64, AppError> {
    let ctx = authenticate_request(&state.pool, headers, request.0).await?;
    let session = if admin {
        ctx.require_admin()?
    } else {
        ctx.require_session()?
    };
    if write {
        verify_csrf_header(headers, session)?;
    }
    Ok(session.account_db_id)
}
fn ok(v: Value) -> Reply {
    Ok((StatusCode::OK, Json(v)))
}

const OVERVIEW_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(20);
const OVERVIEW_STALE_MAX: std::time::Duration = std::time::Duration::from_secs(300);
const OVERVIEW_SWR_THRESHOLD: std::time::Duration = std::time::Duration::from_millis(80);
const COVERAGE_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(60);
const COVERAGE_SWR_THRESHOLD: std::time::Duration = std::time::Duration::from_millis(500);
const DECISIONS_COUNT_TTL: std::time::Duration = std::time::Duration::from_secs(15);
const DECISIONS_COUNT_CACHE_THRESHOLD: std::time::Duration = std::time::Duration::from_millis(20);

type DecisionCountKey = (Option<String>, Option<String>, Option<bool>);

struct CachedSnapshot {
    updated_at: std::time::Instant,
    compute_time: std::time::Duration,
    value: Value,
    refreshing: bool,
}

static OVERVIEW_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<CachedSnapshot>>> =
    std::sync::OnceLock::new();
static OVERVIEW_SINGLEFLIGHT: std::sync::OnceLock<tokio::sync::Mutex<()>> =
    std::sync::OnceLock::new();
static COVERAGE_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<CachedSnapshot>>> =
    std::sync::OnceLock::new();
static COVERAGE_SINGLEFLIGHT: std::sync::OnceLock<tokio::sync::Mutex<()>> =
    std::sync::OnceLock::new();
static DECISIONS_COUNT_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<DecisionCountKey, (std::time::Instant, i64)>>,
> = std::sync::OnceLock::new();

fn overview_cache() -> &'static std::sync::Mutex<Option<CachedSnapshot>> {
    OVERVIEW_CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

fn overview_singleflight() -> &'static tokio::sync::Mutex<()> {
    OVERVIEW_SINGLEFLIGHT.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn coverage_cache() -> &'static std::sync::Mutex<Option<CachedSnapshot>> {
    COVERAGE_CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

fn coverage_singleflight() -> &'static tokio::sync::Mutex<()> {
    COVERAGE_SINGLEFLIGHT.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn decisions_count_cache() -> &'static std::sync::Mutex<
    std::collections::HashMap<DecisionCountKey, (std::time::Instant, i64)>,
> {
    DECISIONS_COUNT_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn invalidate_overview_cache() {
    if let Ok(mut guard) = overview_cache().lock() {
        *guard = None;
    }
    if let Ok(mut guard) = decisions_count_cache().lock() {
        guard.clear();
    }
    if let Ok(mut guard) = coverage_cache().lock()
        && let Some(entry) = guard.as_mut()
    {
        // 小库/测试环境同步失效；大库（>500ms）标记为过期走 stale-while-revalidate，不阻塞管理端 HTTP。
        if entry.compute_time < COVERAGE_SWR_THRESHOLD {
            *guard = None;
        } else if let Some(expired) = entry.updated_at.checked_sub(COVERAGE_CACHE_TTL) {
            entry.updated_at = expired;
        }
    }
}

async fn compute_coverage(pool: &sqlx::PgPool) -> Result<Value, AppError> {
    let started = std::time::Instant::now();
    let coverage: Value = sqlx::query_scalar(
        "WITH coverage AS (
             SELECT t.kind,
                    count(*) FILTER (WHERE c.status = 'confirmed') AS confirmed,
                    count(*) FILTER (WHERE c.status = 'unresolved') AS unresolved
             FROM unnest(ARRAY['paper','patent','project','award']) t(kind)
             LEFT JOIN achievements a
               ON a.type = t.kind AND a.publication_status IN ('published','pending_review')
             LEFT JOIN contributions c ON c.achievement_id = a.id
             GROUP BY t.kind
         )
         SELECT jsonb_object_agg(
             kind,
             jsonb_build_object(
                 'confirmed', confirmed,
                 'unresolved', unresolved,
                 'coverage_rate', coalesce(confirmed::numeric / nullif(confirmed + unresolved, 0), 0)
             )
         )
         FROM coverage",
    )
    .fetch_one(pool)
    .await
    .map_err(db)?;
    let elapsed = started.elapsed();
    if let Ok(mut guard) = coverage_cache().lock() {
        *guard = Some(CachedSnapshot {
            updated_at: std::time::Instant::now(),
            compute_time: elapsed,
            value: coverage.clone(),
            refreshing: false,
        });
    }
    Ok(coverage)
}

async fn load_coverage(pool: &sqlx::PgPool) -> Result<Value, AppError> {
    let stale_value = {
        let mut guard = coverage_cache().lock().map_err(|_| AppError::Internal("coverage cache poisoned".into()))?;
        if let Some(entry) = guard.as_mut() {
            if entry.updated_at.elapsed() < COVERAGE_CACHE_TTL {
                return Ok(entry.value.clone());
            }
            if entry.compute_time >= COVERAGE_SWR_THRESHOLD {
                let value = entry.value.clone();
                let should_spawn = !entry.refreshing;
                if should_spawn {
                    entry.refreshing = true;
                }
                Some((value, should_spawn))
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some((value, should_spawn)) = stale_value {
        if should_spawn {
            let pool = pool.clone();
            tokio::spawn(async move {
                let _guard = coverage_singleflight().lock().await;
                if let Err(err) = compute_coverage(&pool).await {
                    tracing::warn!(error = %err, "AI governance coverage background refresh failed");
                    if let Ok(mut guard) = coverage_cache().lock()
                        && let Some(entry) = guard.as_mut()
                    {
                        entry.refreshing = false;
                    }
                }
            });
        }
        return Ok(value);
    }
    let _guard = coverage_singleflight().lock().await;
    if let Ok(guard) = coverage_cache().lock()
        && let Some(entry) = guard.as_ref()
        && entry.updated_at.elapsed() < COVERAGE_CACHE_TTL
    {
        return Ok(entry.value.clone());
    }
    compute_coverage(pool).await
}

async fn compute_overview_data(pool: &sqlx::PgPool) -> Result<Value, AppError> {
    let started = std::time::Instant::now();
    let (coverage, mut data, policy) = tokio::try_join!(
        load_coverage(pool),
        async {
            sqlx::query_scalar::<_, Value>(
                "WITH buckets AS (
                     SELECT count(*) FILTER (WHERE attempts < 5) AS dirty_buckets,
                            count(*) FILTER (WHERE attempts >= 5) AS failed_buckets
                     FROM governance_dirty_buckets
                 )
                 SELECT jsonb_build_object(
                     'cases', (
                         SELECT jsonb_build_object(
                             'unassessed', count(*) FILTER (WHERE state = 'unassessed'),
                             'awaiting_evidence', count(*) FILTER (WHERE state = 'awaiting_evidence'),
                             'needs_human_review', count(*) FILTER (WHERE state = 'needs_human_review'),
                             'resolved', count(*) FILTER (WHERE state = 'resolved'),
                             'dirty_buckets', (SELECT dirty_buckets FROM buckets),
                             'failed_buckets', (SELECT failed_buckets FROM buckets)
                         ) FROM governance_cases
                     ),
                     'today', (
                         SELECT jsonb_build_object(
                             'prompt_tokens', coalesce(sum(prompt_tokens), 0),
                             'completion_tokens', coalesce(sum(completion_tokens), 0),
                             'estimated_cost_fen', coalesce(sum(estimated_cost_fen), 0),
                             'estimated_cost_yuan', round(coalesce(sum(cost_nano_cny), 0)::numeric / 100000000.0, 4),
                             'request_count', coalesce(sum(request_count), 0),
                             'auto_decisions', (
                                 SELECT count(*) FROM governance_decisions
                                 WHERE decided_by_kind IN ('ai', 'rule') AND created_at >= current_date
                             )
                         ) FROM ai_usage_daily WHERE usage_date = current_date
                     )
                 )",
            )
            .fetch_one(pool)
            .await
            .map_err(db)
        },
        Policy::read(pool),
    )?;
    data["coverage"] = coverage;
    let model = ai::configured_model();
    data["llm"] = json!({"configured":model.is_some(),"model":model});
    data["embedding"] = ai::embedding::Provider::load().status();
    data["policy"] = json!(policy);
    let elapsed = started.elapsed();
    if let Ok(mut guard) = overview_cache().lock() {
        *guard = Some(CachedSnapshot {
            updated_at: std::time::Instant::now(),
            compute_time: elapsed,
            value: data.clone(),
            refreshing: false,
        });
    }
    Ok(data)
}

pub(crate) async fn warmup_overview_cache(pool: &sqlx::PgPool) -> Result<(), AppError> {
    let _guard = overview_singleflight().lock().await;
    compute_overview_data(pool).await.map(|_| ())
}

pub(crate) async fn overview(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
) -> Reply {
    authorize(&s, r, &h, true, false).await?;
    let stale_value = {
        let mut guard = overview_cache()
            .lock()
            .map_err(|_| AppError::Internal("overview cache poisoned".into()))?;
        if let Some(entry) = guard.as_mut() {
            let age = entry.updated_at.elapsed();
            if age < OVERVIEW_CACHE_TTL {
                return ok(entry.value.clone());
            }
            if age < OVERVIEW_STALE_MAX && entry.compute_time >= OVERVIEW_SWR_THRESHOLD {
                let value = entry.value.clone();
                let should_spawn = !entry.refreshing;
                if should_spawn {
                    entry.refreshing = true;
                }
                Some((value, should_spawn))
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some((value, should_spawn)) = stale_value {
        if should_spawn {
            let pool = s.pool.clone();
            tokio::spawn(async move {
                let _guard = overview_singleflight().lock().await;
                if let Err(err) = compute_overview_data(&pool).await {
                    tracing::warn!(error = %err, "AI governance overview background refresh failed");
                    if let Ok(mut guard) = overview_cache().lock()
                        && let Some(entry) = guard.as_mut()
                    {
                        entry.refreshing = false;
                    }
                }
            });
        }
        return ok(value);
    }
    let _guard = overview_singleflight().lock().await;
    if let Ok(guard) = overview_cache().lock()
        && let Some(entry) = guard.as_ref()
        && entry.updated_at.elapsed() < OVERVIEW_CACHE_TTL
    {
        return ok(entry.value.clone());
    }
    ok(compute_overview_data(&s.pool).await?)
}

pub(crate) async fn policy(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    payload: Result<Json<Policy>, JsonRejection>,
) -> Reply {
    authorize(&s, r, &h, true, true).await?;
    let Json(value) = payload.map_err(map_json_rejection)?;
    value.save(&s.pool).await?;
    invalidate_overview_cache();
    ok(json!(value))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sweep {}
static SWEEP_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) async fn sweep(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Query(_): Query<Sweep>,
    body: axum::body::Bytes,
) -> Reply {
    authorize(&s, r, &h, true, true).await?;
    if !body.is_empty() {
        serde_json::from_slice::<Sweep>(&body).map_err(|_| invalid_input("巡检不接受参数"))?;
    }
    let reset=sqlx::query("UPDATE governance_dirty_buckets SET attempts=0,next_retry_at=NULL,lease_owner=NULL,lease_until=NULL,
 claimed_version=NULL,last_error=NULL WHERE lease_until<now() OR (lease_until IS NULL AND (attempts>0 OR last_error IS NOT NULL))")
        .execute(&s.pool).await.map_err(db)?.rows_affected();
    let started = SWEEP_RUNNING
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_ok();
    if started {
        let pool = s.pool.clone();
        tokio::spawn(async move {
            match indexer::backfill_governance_index(&pool).await {
                Ok(summary) => tracing::info!(?summary, "v5 治理后台增量回填完成"),
                Err(err) => tracing::error!(error = %err, "v5 治理后台增量回填失败"),
            }
            SWEEP_RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }
    invalidate_overview_cache();
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"started":started,"running":true,"reset":reset})),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CaseQuery {
    state: Option<String>,
    case_kind: Option<String>,
    organization_id: Option<Uuid>,
    q: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

const WORKS:&str="coalesce((SELECT jsonb_agg(jsonb_build_object('contribution_id',m.member_public_id,'achievement_id',a.public_id,
    'type',a.type,'title',a.title,'year',a.statistical_year,'name',x.raw_name,
    'coauthors',ARRAY(SELECT y.raw_name FROM contributions y WHERE y.achievement_id=a.id AND y.id<>x.id AND y.status<>'rejected'
       ORDER BY y.author_order,y.id)) ORDER BY a.statistical_year DESC,m.member_id)
    FROM governance_case_members m JOIN contributions x ON x.id=m.member_id JOIN achievements a ON a.id=x.achievement_id
    WHERE m.case_id=g.id AND m.member_kind='contribution'),'[]'::jsonb)";

pub(crate) async fn cases(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Query(q): Query<CaseQuery>,
) -> Reply {
    authorize(&s, r, &h, true, false).await?;
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let offset = q.offset.unwrap_or(0).max(0);
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM governance_cases
         WHERE ($1::text IS NULL OR state=$1) AND ($2::text IS NULL OR case_kind=$2)
           AND ($3::uuid IS NULL OR organization_id=(SELECT id FROM organizations WHERE public_id=$3))
           AND ($4::text IS NULL OR display_label ILIKE '%'||$4||'%' OR name_key ILIKE '%'||$4||'%')",
    )
    .bind(&q.state)
    .bind(&q.case_kind)
    .bind(q.organization_id)
    .bind(&q.q)
    .fetch_one(&s.pool)
    .await
    .map_err(db)?;
    let items:Vec<Value>=sqlx::query_scalar(&format!("WITH page AS MATERIALIZED (
      SELECT * FROM governance_cases WHERE ($1::text IS NULL OR state=$1) AND ($2::text IS NULL OR case_kind=$2)
       AND ($3::uuid IS NULL OR organization_id=(SELECT id FROM organizations WHERE public_id=$3))
       AND ($4::text IS NULL OR display_label ILIKE '%'||$4||'%' OR name_key ILIKE '%'||$4||'%')
       ORDER BY priority_score DESC,id LIMIT $5 OFFSET $6)
      SELECT jsonb_build_object('id',g.public_id,'case_kind',g.case_kind,'state',g.state,'display_label',g.display_label,
        'name_key',g.name_key,'defer_reason',g.candidate_payload->'defer_reason','waiting_reason',g.waiting_reason,'priority_score',g.priority_score,'candidate_count',g.candidate_count,
        'evidence_version',g.evidence_version,'attempts',g.attempts,'last_error',g.last_error,'updated_at',g.updated_at,
        'organization_id',o.public_id,'organization_name',o.canonical_name,'works',{WORKS},'candidates',
        coalesce((SELECT jsonb_agg(jsonb_build_object('id',s.public_id,'name',s.name,'orcid',s.orcid,
          'organization_name',(SELECT org.canonical_name FROM scholar_org_memberships sm JOIN organizations org ON org.id=sm.organization_id
             WHERE sm.scholar_id=s.id ORDER BY work_count DESC,org.id LIMIT 1),
          'score',score->'score','coauthor_overlap',coalesce(score->'coauthor_overlap',to_jsonb(ARRAY(
             SELECT DISTINCT x.raw_name FROM governance_case_members m
             JOIN contributions a ON (m.member_kind='contribution' AND a.id=m.member_id)
                OR (m.member_kind='scholar' AND a.scholar_id=m.member_id AND m.member_id<>s.id AND a.status='confirmed')
             JOIN contributions x ON x.achievement_id=a.achievement_id AND x.id<>a.id
             WHERE m.case_id=g.id AND x.status<>'rejected' AND x.decision_source IN ('source','human','scholar_self')
               AND a.decision_source IN ('source','human','scholar_self') AND lower(x.raw_name)<>lower(a.raw_name)
               AND EXISTS(SELECT FROM contributions b JOIN contributions y ON y.achievement_id=b.achievement_id AND b.id<>y.id
                   WHERE b.scholar_id=s.id AND b.status='confirmed' AND b.decision_source IN ('source','human','scholar_self')
                     AND y.status<>'rejected' AND y.decision_source IN ('source','human','scholar_self') AND lower(y.raw_name)=lower(x.raw_name))
             ORDER BY x.raw_name))),'embedding_similarity',score->'similarity',
          'sample_titles',ARRAY(SELECT a.title FROM contributions c JOIN achievements a ON a.id=c.achievement_id WHERE c.scholar_id=s.id
             AND c.status='confirmed' ORDER BY a.statistical_year DESC NULLS LAST LIMIT 4)) ORDER BY i.pos)
        FROM jsonb_array_elements_text(g.candidate_payload->'ids') WITH ORDINALITY i(uid,pos) JOIN scholars s ON s.public_id=i.uid::uuid
        LEFT JOIN jsonb_array_elements(coalesce(nullif(g.candidate_payload->'scores','null'::jsonb),'[]')) score ON score->>'id'=i.uid),'[]'::jsonb))
        FROM page g LEFT JOIN organizations o ON o.id=g.organization_id ORDER BY g.priority_score DESC,g.id"))
        .bind(q.state).bind(q.case_kind).bind(q.organization_id).bind(q.q).bind(limit).bind(offset).fetch_all(&s.pool).await.map_err(db)?;
    ok(json!({"items":items,"total":total,"limit":limit,"offset":offset}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {
    action: String,
    target_scholar_id: Option<Uuid>,
    reason: Option<String>,
}
pub(crate) async fn decide(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    payload: Result<Json<Decision>, JsonRejection>,
) -> Reply {
    let actor = authorize(&s, r, &h, true, true).await?;
    let Json(d) = payload.map_err(map_json_rejection)?;
    if !matches!(
        d.action.as_str(),
        "link" | "merge" | "keep_separate" | "defer"
    ) {
        return Err(invalid_input("裁决操作无效"));
    }
    let mut tx = s.pool.begin().await.map_err(db)?;
    let c = apply::lock(&mut tx, id).await?;
    let result = apply::decide_case_tx(
        &mut tx,
        &c,
        &d.action,
        "human",
        actor,
        d.target_scholar_id,
        d.reason.as_deref().unwrap_or("管理员裁决"),
    )
    .await?;
    tx.commit().await.map_err(db)?;
    invalidate_overview_cache();
    ok(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stream {
    sort: Option<String>,
    decided_by_kind: Option<String>,
    decision_kind: Option<String>,
    undone: Option<bool>,
    q: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}
// 生成显式过滤子句（特别将 undone=false 展开为 `d.undone_by_decision_id IS NULL`），
// 使 PostgreSQL 能命中部分索引 ix_gov_decisions_active_conf_id / ix_gov_decisions_active_id_desc。
fn build_decision_filter(
    decided_by_kind: &Option<String>,
    decision_kind: &Option<String>,
    undone: Option<bool>,
    has_pattern: bool,
) -> (String, usize) {
    let mut clauses = Vec::new();
    let mut next_idx = 1usize;
    if decided_by_kind.is_some() {
        clauses.push(format!("d.decided_by_kind=${next_idx}"));
        next_idx += 1;
    }
    if decision_kind.is_some() {
        clauses.push(format!("d.decision_kind=${next_idx}"));
        next_idx += 1;
    }
    match undone {
        Some(false) => clauses.push("d.undone_by_decision_id IS NULL".into()),
        Some(true) => clauses.push("d.undone_by_decision_id IS NOT NULL".into()),
        None => {}
    }
    if has_pattern {
        clauses.push(format!(
            "(COALESCE(g.display_label,'') ILIKE ${next_idx} ESCAPE '\\'
              OR COALESCE(d.summary_payload->>'display_label','') ILIKE ${next_idx} ESCAPE '\\'
              OR COALESCE(d.summary_payload->>'name','') ILIKE ${next_idx} ESCAPE '\\'
              OR COALESCE(ts.name,'') ILIKE ${next_idx} ESCAPE '\\'
              OR d.rationale ILIKE ${next_idx} ESCAPE '\\'
              OR COALESCE(d.model_name,'') ILIKE ${next_idx} ESCAPE '\\')"
        ));
        next_idx += 1;
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    (where_sql, next_idx)
}

pub(crate) async fn stream(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Query(q): Query<Stream>,
) -> Reply {
    authorize(&s, r, &h, true, false).await?;
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let offset = q.offset.unwrap_or(0).max(0);
    let order = match q.sort.as_deref() {
        None | Some("confidence_asc") => "d.confidence ASC NULLS LAST,d.id DESC",
        Some("newest") => "d.id DESC",
        _ => return Err(invalid_input("排序参数无效")),
    };
    let pattern = q
        .q
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| {
            format!(
                "%{}%",
                v.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            )
        });
    let (where_sql, next_idx) = build_decision_filter(
        &q.decided_by_kind,
        &q.decision_kind,
        q.undone,
        pattern.is_some(),
    );
    let total: i64 = if let Some(ref pat) = pattern {
        let count_sql = format!(
            "SELECT count(*) FROM governance_decisions d
             LEFT JOIN governance_cases g ON g.id=d.case_id
             LEFT JOIN scholars ts ON ts.public_id = COALESCE(
               NULLIF(d.summary_payload->>'survivor_id','')::uuid,
               NULLIF(d.summary_payload->>'scholar_id','')::uuid
             )
             {where_sql}"
        );
        let mut query = sqlx::query_scalar::<_, i64>(&count_sql);
        if let Some(ref v) = q.decided_by_kind {
            query = query.bind(v);
        }
        if let Some(ref v) = q.decision_kind {
            query = query.bind(v);
        }
        query.bind(pat).fetch_one(&s.pool).await.map_err(db)?
    } else {
        let cache_key = (
            q.decided_by_kind.clone(),
            q.decision_kind.clone(),
            q.undone,
        );
        let cached = decisions_count_cache().lock().ok().and_then(|map| {
            map.get(&cache_key)
                .filter(|(at, _)| at.elapsed() < DECISIONS_COUNT_TTL)
                .map(|(_, count)| *count)
        });
        if let Some(count) = cached {
            count
        } else {
            let started = std::time::Instant::now();
            let count_sql = format!("SELECT count(*) FROM governance_decisions d {where_sql}");
            let mut query = sqlx::query_scalar::<_, i64>(&count_sql);
            if let Some(ref v) = q.decided_by_kind {
                query = query.bind(v);
            }
            if let Some(ref v) = q.decision_kind {
                query = query.bind(v);
            }
            let count = query.fetch_one(&s.pool).await.map_err(db)?;
            if started.elapsed() >= DECISIONS_COUNT_CACHE_THRESHOLD
                && let Ok(mut map) = decisions_count_cache().lock()
            {
                if map.len() >= 64 {
                    map.retain(|_, (at, _)| at.elapsed() < DECISIONS_COUNT_TTL);
                    if map.len() >= 64 {
                        map.clear();
                    }
                }
                map.insert(cache_key, (std::time::Instant::now(), count));
            }
            count
        }
    };
    let limit_idx = next_idx;
    let offset_idx = next_idx + 1;
    let page_sql = if pattern.is_some() {
        format!(
            "WITH page AS MATERIALIZED (
                SELECT d.*, g.public_id AS case_public_id, g.display_label AS case_display_label,
                       ts.public_id AS target_scholar_public_id, ts.name AS target_scholar_name
                FROM governance_decisions d
                LEFT JOIN governance_cases g ON g.id=d.case_id
                LEFT JOIN scholars ts ON ts.public_id = COALESCE(
                  NULLIF(d.summary_payload->>'survivor_id','')::uuid,
                  NULLIF(d.summary_payload->>'scholar_id','')::uuid
                )
                {where_sql}
                ORDER BY {order} LIMIT ${limit_idx} OFFSET ${offset_idx}
             ), pending_outbox AS MATERIALIZED (
                SELECT DISTINCT o.object_kind, o.object_public_id, o.object_version, o.created_at
                FROM outbox_consumer_deliveries cd
                JOIN outbox_events o ON o.id=cd.outbox_event_id
                WHERE cd.consumer_name IN ('search_projector','stats_projector')
                  AND cd.status<>'succeeded'
             )
             SELECT jsonb_build_object('id',d.public_id,'case_id',d.case_public_id,'display_label',COALESCE(NULLIF(d.case_display_label,''),d.summary_payload->>'display_label',''),
               'target_scholar_id',d.target_scholar_public_id,'target_scholar_name',d.target_scholar_name,
               'decision_kind',d.decision_kind,'decided_by_kind',d.decided_by_kind,
               'actor',a.display_name,'actor_id',a.public_id,'model',d.model_name,'prompt_tokens',d.prompt_tokens,'completion_tokens',d.completion_tokens,
               'confidence',d.confidence,'rationale',d.rationale,'created_at',d.created_at,'undone',d.undone_by_decision_id IS NOT NULL,
               'target_summary',d.summary_payload-'last_contribution_id','projection_status',CASE WHEN EXISTS(
                 SELECT FROM governance_decision_effects e
                 LEFT JOIN achievements work ON e.target_kind='contribution' AND work.id=(e.after_snapshot->>'achievement_id')::bigint
                 JOIN pending_outbox o ON (e.target_kind='scholar' AND o.object_kind='scholar' AND o.object_public_id=e.target_public_id AND o.object_version=e.after_version)
                     OR (o.object_kind='achievement' AND o.object_public_id=work.public_id AND o.created_at=d.created_at)
                 WHERE e.decision_id=d.id)
                 THEN 'syncing' ELSE 'synced' END)
             FROM page d LEFT JOIN accounts a ON a.id=d.actor_account_id
             ORDER BY {order}"
        )
    } else {
        format!(
            "WITH page AS MATERIALIZED (
                SELECT * FROM governance_decisions d
                {where_sql}
                ORDER BY {order} LIMIT ${limit_idx} OFFSET ${offset_idx}
             ), pending_outbox AS MATERIALIZED (
                SELECT DISTINCT o.object_kind, o.object_public_id, o.object_version, o.created_at
                FROM outbox_consumer_deliveries cd
                JOIN outbox_events o ON o.id=cd.outbox_event_id
                WHERE cd.consumer_name IN ('search_projector','stats_projector')
                  AND cd.status<>'succeeded'
             )
             SELECT jsonb_build_object('id',d.public_id,'case_id',g.public_id,'display_label',COALESCE(NULLIF(g.display_label,''),d.summary_payload->>'display_label',''),
               'target_scholar_id',ts.public_id,'target_scholar_name',ts.name,
               'decision_kind',d.decision_kind,'decided_by_kind',d.decided_by_kind,
               'actor',a.display_name,'actor_id',a.public_id,'model',d.model_name,'prompt_tokens',d.prompt_tokens,'completion_tokens',d.completion_tokens,
               'confidence',d.confidence,'rationale',d.rationale,'created_at',d.created_at,'undone',d.undone_by_decision_id IS NOT NULL,
               'target_summary',d.summary_payload-'last_contribution_id','projection_status',CASE WHEN EXISTS(
                 SELECT FROM governance_decision_effects e
                 LEFT JOIN achievements work ON e.target_kind='contribution' AND work.id=(e.after_snapshot->>'achievement_id')::bigint
                 JOIN pending_outbox o ON (e.target_kind='scholar' AND o.object_kind='scholar' AND o.object_public_id=e.target_public_id AND o.object_version=e.after_version)
                     OR (o.object_kind='achievement' AND o.object_public_id=work.public_id AND o.created_at=d.created_at)
                 WHERE e.decision_id=d.id)
                 THEN 'syncing' ELSE 'synced' END)
             FROM page d LEFT JOIN accounts a ON a.id=d.actor_account_id LEFT JOIN governance_cases g ON g.id=d.case_id
             LEFT JOIN scholars ts ON ts.public_id = COALESCE(
               NULLIF(d.summary_payload->>'survivor_id','')::uuid,
               NULLIF(d.summary_payload->>'scholar_id','')::uuid
             ) ORDER BY {order}"
        )
    };
    let mut query = sqlx::query_scalar::<_, Value>(&page_sql);
    if let Some(ref v) = q.decided_by_kind {
        query = query.bind(v);
    }
    if let Some(ref v) = q.decision_kind {
        query = query.bind(v);
    }
    if let Some(ref pat) = pattern {
        query = query.bind(pat);
    }
    let items: Vec<Value> = query
        .bind(limit)
        .bind(offset)
        .fetch_all(&s.pool)
        .await
        .map_err(db)?;
    ok(json!({"items":items,"total":total,"limit":limit,"offset":offset}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Undo {
    add_exclusion: bool,
    reason: Option<String>,
}
pub(crate) async fn undo_decision(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    payload: Result<Json<Undo>, JsonRejection>,
) -> Reply {
    let actor = authorize(&s, r, &h, true, true).await?;
    let Json(d) = payload.map_err(map_json_rejection)?;
    let mut tx = s.pool.begin().await.map_err(db)?;
    match undo::undo_decision_tx(
        &mut tx,
        id,
        actor,
        d.add_exclusion,
        d.reason.as_deref().unwrap_or("管理员撤销"),
    )
    .await?
    {
        UndoResult::Blocked { conflicts } => {
            tx.rollback().await.map_err(db)?;
            let conflict_codes: Vec<_> = conflicts.iter().map(|e| format!("{e:?}")).collect();
            Ok((
                StatusCode::CONFLICT,
                Json(json!({
                    "code": "UNDO_CONFLICT",
                    "message": format!("该决定存在后续依赖冲突（{}），已阻止盲撤", conflict_codes.join("、")),
                    "conflicts": conflict_codes,
                })),
            ))
        }
        UndoResult::Undone {
            undo_decision_id,
            restored_contributions,
            restored_scholars,
            affected_achievements,
        } => {
            let people: Vec<i64> =
                sqlx::query_scalar("SELECT id FROM scholars WHERE public_id=ANY($1)")
                    .bind(&restored_scholars)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db)?;
            indexer::changed_people(&mut tx, &people)
                .await
                .map_err(db)?;
            let works: Vec<i64> =
                sqlx::query_scalar("SELECT id FROM achievements WHERE public_id=ANY($1)")
                    .bind(&affected_achievements)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db)?;
            indexer::wake_works(&mut tx, &works).await.map_err(db)?;
            let bucket:Option<(Option<i64>,String)>=sqlx::query_as("UPDATE governance_cases g SET state=CASE WHEN g.case_kind='scholar_pair' THEN 'needs_human_review' ELSE 'awaiting_evidence' END,waiting_reason='undo',
               attempts=0,evidence_version=evidence_version+1,updated_at=now() FROM governance_decisions d WHERE d.public_id=$1 AND g.last_decision_id=d.id
               RETURNING g.organization_id,g.name_key").bind(id).fetch_optional(&mut *tx).await.map_err(db)?;
            if let Some((org, key)) = bucket {
                indexer::enqueue_dirty_bucket(&mut tx, org, &key, "undo")
                    .await
                    .map_err(db)?;
            }
            tx.commit().await.map_err(db)?;
            invalidate_overview_cache();
            ok(
                json!({"undo_decision_id":undo_decision_id,"restored_contributions":restored_contributions,
                "restored_scholars":restored_scholars,"affected_achievements":affected_achievements}),
            )
        }
    }
}

pub(crate) const SUGGESTIONS:&str="WITH RECURSIVE owned AS (
    SELECT s.id,s.public_id,s.data_scope,b.id binding FROM ownership_bindings b JOIN scholars s ON s.id=b.scholar_id
    WHERE b.account_id=$1 AND b.status='active' AND s.publication_status IN ('published','candidate')
), scopes(scholar_id,org) AS (
    SELECT m.scholar_id,m.organization_id FROM scholar_org_memberships m JOIN owned s ON s.id=m.scholar_id
    UNION SELECT p.scholar_id,r.child_org_id FROM scopes p JOIN organization_relations r ON r.parent_org_id=p.org
), eligible AS (
    SELECT DISTINCT g.id case_id,s.public_id scholar,s.binding FROM owned s JOIN scopes p ON p.scholar_id=s.id
    JOIN scholar_name_keys k ON k.scholar_id=s.id AND k.key_kind IN ('canonical','initial') JOIN governance_cases g ON (g.organization_id=p.org OR g.candidate_payload->'orgs' @> jsonb_build_array(p.org)) AND (g.name_key=k.name_key OR g.candidate_payload->'name_keys' ? k.name_key::text)
    WHERE g.case_kind='contribution_micro_cluster' AND g.state IN ('awaiting_evidence','needs_human_review')
      AND ($2::uuid IS NULL OR g.public_id=$2)
      AND g.candidate_payload->'ids' ? s.public_id::text
      AND EXISTS(SELECT FROM governance_case_members m WHERE m.case_id=g.id AND m.member_kind='contribution')
      AND NOT EXISTS(SELECT FROM governance_case_members m LEFT JOIN contributions c ON c.id=m.member_id
        LEFT JOIN achievements a ON a.id=c.achievement_id WHERE m.case_id=g.id AND
        (c.status IS DISTINCT FROM 'unresolved' OR a.publication_status<>'published' OR a.data_scope<>s.data_scope
         OR EXISTS(SELECT FROM contributions x WHERE x.achievement_id=c.achievement_id AND x.scholar_id=s.id AND x.status='confirmed')
         OR EXISTS(SELECT FROM disambiguation_exclusions e WHERE e.primary_scholar_id=s.id AND (e.contribution_id=c.id
           OR (e.pair_kind='contribution_link' AND (e.organization_id IS NULL OR e.organization_id=p.org)
           AND lower(btrim(e.raw_name))=lower(btrim(c.raw_name)))))))
)";
pub(crate) async fn suggested(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
) -> Reply {
    let actor = authorize(&s, r, &h, false, false).await?;
    let items:Vec<Value>=sqlx::query_scalar(&format!("{SUGGESTIONS} SELECT jsonb_build_object('id',g.public_id,
       'scholar_id',e.scholar,'name',g.display_label,'organization_name',o.canonical_name,'works',{WORKS})
       FROM eligible e JOIN governance_cases g ON g.id=e.case_id JOIN organizations o ON o.id=g.organization_id ORDER BY g.priority_score DESC,g.id LIMIT 100"))
        .bind(actor).bind(None::<Uuid>).fetch_all(&s.pool).await.map_err(db)?;
    ok(json!({"items":items}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Response {
    action: String,
    scholar_id: Option<Uuid>,
}
pub(crate) async fn respond(
    State(s): State<AppState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    payload: Result<Json<Response>, JsonRejection>,
) -> Reply {
    let actor = authorize(&s, r, &h, false, true).await?;
    let Json(d) = payload.map_err(map_json_rejection)?;
    let (action, reason) = match d.action.as_str() {
        "confirm" => ("link", "学者本人确认"),
        "reject" => ("reject", "学者本人排除"),
        _ => return Err(invalid_input("请选择确认或排除")),
    };
    let mut tx = s.pool.begin().await.map_err(db)?;
    let c = apply::lock(&mut tx, id).await?;
    let ids:Vec<Uuid>=sqlx::query_scalar(&format!("{SUGGESTIONS} SELECT e.scholar FROM eligible e JOIN ownership_bindings b ON b.id=e.binding
        WHERE b.status='active' AND b.account_id=$1 AND ($3::uuid IS NULL OR e.scholar=$3) FOR UPDATE OF b"))
        .bind(actor).bind(id).bind(d.scholar_id).fetch_all(&mut *tx).await.map_err(db)?;
    let [target] = ids.as_slice() else {
        return Err(conflict());
    };
    let result = apply::decide_case_tx(
        &mut tx,
        &c,
        action,
        "scholar_self",
        actor,
        Some(*target),
        reason,
    )
    .await?;
    tx.commit().await.map_err(db)?;
    invalidate_overview_cache();
    ok(result)
}

#[cfg(test)]
mod tests {
    use super::build_decision_filter;

    #[test]
    fn decision_filter_emits_partial_index_friendly_predicates() {
        let (where_sql, next) = build_decision_filter(&None, &None, Some(false), false);
        assert_eq!(where_sql, "WHERE d.undone_by_decision_id IS NULL");
        assert_eq!(next, 1);

        let (where_sql, next) = build_decision_filter(
            &Some("ai".into()),
            &Some("merge_scholar".into()),
            Some(false),
            true,
        );
        assert!(where_sql.starts_with(
            "WHERE d.decided_by_kind=$1 AND d.decision_kind=$2 AND d.undone_by_decision_id IS NULL AND ("
        ));
        assert!(where_sql.contains("ILIKE $3"));
        assert_eq!(next, 4);

        let (where_sql, next) = build_decision_filter(&None, &None, None, false);
        assert_eq!(where_sql, "");
        assert_eq!(next, 1);
    }
}
