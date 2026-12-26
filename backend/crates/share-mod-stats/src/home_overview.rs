use axum::{Extension, Json, Router, extract::State, routing::get};
use chrono::Utc;
use serde_json::{Value, json};
use share_core::{AppError, AppState};
use sqlx::PgPool;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, RwLock};

use crate::{collaboration_store::db_error, keyword_insights, team_atlas::atlas_key};

const TTL: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Cache {
    current: RwLock<Option<(i64, Instant, Value)>>,
    refreshing: Arc<Mutex<()>>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/public/home-overview", get(overview))
        .layer(Extension(Arc::new(Cache::default())))
}

async fn overview(
    State(state): State<AppState>,
    Extension(cache): Extension<Arc<Cache>>,
) -> Result<Json<Value>, AppError> {
    // 下架后立即换代，旧的学者、成果和星图不能继续参与后台刷新期间的展示。
    let visibility = sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(max(id),0) FROM outbox_events WHERE priority=1
         AND object_kind IN ('achievement','scholar') AND event_type<>'SCHOLAR_MERGED'",
    )
    .fetch_one(&state.pool);
    let (visibility, version) = tokio::join!(
        visibility,
        keyword_insights::generation(&state.pool, "real")
    );
    let visibility = visibility.map_err(db_error)?;
    let ready = match version {
        Ok(version) => version.is_some(),
        Err(error) => {
            tracing::warn!(%error, "首页统计暂不可用，只展示当前可见的内容");
            return Ok(Json(build(&state.pool, visibility, None).await.0));
        }
    };
    if let Some((v, at, body)) = &*cache.current.read().await
        && *v == visibility
    {
        if at.elapsed() >= TTL
            && let Ok(guard) = cache.refreshing.clone().try_lock_owned()
        {
            let cache = cache.clone();

            tokio::spawn(async move {
                let _guard = guard;
                if let (body, true) = build(&state.pool, visibility, Some(ready)).await {
                    *cache.current.write().await = Some((visibility, Instant::now(), body));
                }
            });
        }
        return Ok(Json(body.clone()));
    }
    let _guard = cache.refreshing.lock().await;
    if let Some((v, _, body)) = &*cache.current.read().await
        && *v == visibility
    {
        return Ok(Json(body.clone()));
    }
    let (body, cacheable) = build(&state.pool, visibility, Some(ready)).await;
    if cacheable {
        *cache.current.write().await = Some((visibility, Instant::now(), body.clone()));
    }
    Ok(Json(body))
}

// 窗口计数和前八名共用一次聚合，两个榜单与学者计数并发执行。
async fn ranking(pool: &PgPool, sql: &str) -> Result<(i64, Vec<Value>), sqlx::Error> {
    let rows = sqlx::query_as::<_, (Value, i64)>(sql)
        .fetch_all(pool)
        .await?;
    let count = rows.first().map_or(0, |row| row.1);
    Ok((count, rows.into_iter().map(|row| row.0).collect()))
}

async fn achievement_totals(pool: &PgPool) -> Result<Value, sqlx::Error> {
    if let Some(totals) = sqlx::query_scalar(TOTALS).fetch_optional(pool).await? {
        return Ok(totals);
    }
    tracing::warn!("真实数据年度汇总为空，首页改用公开成果明细计数");
    sqlx::query_scalar(LIVE_TOTALS).fetch_one(pool).await
}

async fn build(pool: &PgPool, visibility: i64, ready: Option<bool>) -> (Value, bool) {
    let summaries = async {
        let ready = ready?;
        Some(tokio::join!(
            achievement_totals(pool),
            ranking(pool, TOPICS),
            ranking(pool, ORGANIZATIONS),
            keyword_insights::rising(pool, ready),
        ))
    };
    let (summaries, scholars, people, recent, teams) = tokio::join!(
        summaries,
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM scholars WHERE publication_status='published' AND data_scope='real'").fetch_one(pool),
        sqlx::query_scalar::<_, Value>(SCHOLARS).fetch_all(pool),
        sqlx::query_scalar::<_, Value>(RECENT).fetch_all(pool),
        sqlx::query_scalar::<_, Value>(TEAMS)
            .bind(atlas_key(None))
            .bind(visibility)
            .fetch_optional(pool)
    );
    let empty_totals = || json!({"achievements":0,"papers":0,"patents":0,"projects":0,"awards":0,"year_min":null,"year_max":null});
    let (totals, topics, orgs, rising) = summaries.unwrap_or_else(|| {
        (
            Ok(empty_totals()),
            Ok((0, vec![])),
            Ok((0, vec![])),
            Ok(json!([])),
        )
    });
    let cacheable = ready.is_some()
        && totals.is_ok()
        && scholars.is_ok()
        && topics.is_ok()
        && orgs.is_ok()
        && rising.is_ok();
    let mut totals = totals.unwrap_or_else(|error| {
        tracing::warn!(%error, "首页成果计数失败");
        empty_totals()
    });
    let (topic_count, mut topics) = topics
        .inspect_err(|error| tracing::warn!(%error, "首页学科榜查询失败"))
        .unwrap_or_default();
    let (org_count, orgs) = orgs
        .inspect_err(|error| tracing::warn!(%error, "首页机构榜查询失败"))
        .unwrap_or_default();
    totals["scholars"] = json!(
        scholars
            .inspect_err(|error| tracing::warn!(%error, "首页学者计数失败"))
            .unwrap_or_default()
    );
    totals["topics"] = json!(topic_count);
    totals["organizations"] = json!(org_count);
    let n = totals["achievements"].as_f64().unwrap_or_default();
    for topic in &mut topics {
        topic["share"] = json!(topic["count"].as_f64().unwrap_or_default() / n.max(1.0));
    }
    let snapshot = teams
        .inspect_err(|error| tracing::warn!(%error, "首页团队快照查询失败"))
        .unwrap_or_default()
        .unwrap_or_else(|| json!({"total_teams":0,"total_edges":0,"sample_teams":[]}));
    totals["teams"] = snapshot["total_teams"].clone();
    totals["team_edges"] = snapshot["total_edges"].clone();
    let rising = rising.unwrap_or_else(|error| {
        tracing::warn!(%error, "首页上升热词查询失败");
        json!([])
    });
    let people = people
        .inspect_err(|error| tracing::warn!(%error, "首页推荐学者查询失败"))
        .unwrap_or_default();
    let recent = recent
        .inspect_err(|error| tracing::warn!(%error, "首页近期成果查询失败"))
        .unwrap_or_default();
    (
        json!({
            "totals": totals, "top_topics": topics, "top_organizations": orgs,
            "rising_keywords": rising, "featured_scholars": people, "recent_achievements": recent,
            "collaboration_snapshot": snapshot, "generated_at": Utc::now()
        }),
        cacheable,
    )
}

const TOTALS: &str = "
SELECT jsonb_build_object(
    'achievements',sum(year_total),
    'papers',COALESCE(sum(year_total) FILTER(WHERE achievement_type='paper'),0),
    'patents',COALESCE(sum(year_total) FILTER(WHERE achievement_type='patent'),0),
    'projects',COALESCE(sum(year_total) FILTER(WHERE achievement_type='project'),0),
    'awards',COALESCE(sum(year_total) FILTER(WHERE achievement_type='award'),0),
    'year_min',min(NULLIF(stat_year,0)),'year_max',max(NULLIF(stat_year,0)))
FROM stat_yearly_totals WHERE data_scope='real' HAVING count(*)>0";

const LIVE_TOTALS: &str = "
SELECT jsonb_build_object(
    'achievements',count(*),'papers',count(*) FILTER(WHERE type='paper'),
    'patents',count(*) FILTER(WHERE type='patent'),'projects',count(*) FILTER(WHERE type='project'),
    'awards',count(*) FILTER(WHERE type='award'),'year_min',min(statistical_year),'year_max',max(statistical_year))
FROM achievements WHERE publication_status='published' AND data_scope='real'";

const TOPICS: &str = "
SELECT jsonb_build_object('topic_id',t.public_id,'name',t.name,'count',sum(y.achievement_count)),count(*) OVER ()
FROM stat_topic_yearly y JOIN topics t ON t.id=y.topic_id
WHERE y.data_scope='real' AND t.system='topic' AND t.active AND t.parent_id IS NULL
GROUP BY t.id ORDER BY sum(y.achievement_count) DESC,t.public_id LIMIT 8";

const ORGANIZATIONS: &str = "
SELECT jsonb_build_object('organization_id',o.public_id,'name',o.canonical_name,
    'count',n,'rank',rank() OVER (ORDER BY n DESC)),count(*) OVER ()
FROM (SELECT organization_id,sum(achievement_count) AS n FROM stat_org_yearly
      WHERE data_scope='real' AND organization_id<>0 AND organization_role<>'applicant'
      GROUP BY organization_id) y JOIN organizations o ON o.id=y.organization_id
WHERE o.status='active' ORDER BY n DESC,o.public_id LIMIT 8";

// 按近期公开论文中的活跃度选人。每名学者只保留一篇有机构证据的代表作。
const SCHOLARS: &str = "
WITH papers AS MATERIALIZED (
    SELECT id,public_id,title,statistical_year FROM achievements
    WHERE publication_status='published' AND data_scope='real' AND type='paper'
    ORDER BY statistical_year DESC NULLS LAST,public_id LIMIT 2000
), authors AS (
    SELECT DISTINCT ON (c.scholar_id,p.id) c.scholar_id,p.id,p.public_id,p.title,p.statistical_year,o.canonical_name
    FROM papers p JOIN contributions c ON c.achievement_id=p.id
    JOIN organizations o ON o.id=c.affiliation_org_id
    WHERE c.status='confirmed' AND c.role_code='author' AND o.status='active'
    ORDER BY c.scholar_id,p.id,c.id
), active AS (
    SELECT DISTINCT ON (scholar_id) *,count(*) OVER (PARTITION BY scholar_id) AS activity
    FROM authors ORDER BY scholar_id,statistical_year DESC NULLS LAST,public_id
)
SELECT jsonb_build_object('id',s.public_id,'name',s.name,'aliases',s.aliases,
    'affiliation',a.canonical_name,'representative_work_id',a.public_id,'representative_work_title',a.title,
    'claim_state',CASE WHEN EXISTS(SELECT FROM ownership_bindings b WHERE b.scholar_id=s.id AND b.status='active')
                       THEN 'claimed' ELSE 'unclaimed' END)
FROM active a JOIN scholars s ON s.id=a.scholar_id
WHERE s.publication_status='published' AND s.data_scope='real'
ORDER BY a.activity DESC,(s.name ~ '[一-龥]' OR cardinality(s.aliases)>0) DESC,s.public_id LIMIT 6";

const RECENT: &str = "
WITH candidates AS (
    SELECT a.*,row_number() OVER (PARTITION BY a.type ORDER BY statistical_year DESC NULLS LAST,public_id) AS pos
    FROM (VALUES ('paper'),('patent'),('project'),('award')) kinds(kind)
    CROSS JOIN LATERAL (
        SELECT id,public_id,type,title,statistical_year,venue,type_details FROM achievements
        WHERE data_scope='real' AND publication_status='published' AND type=kinds.kind
        ORDER BY statistical_year DESC NULLS LAST,public_id LIMIT 6
    ) a
), chosen AS (
    SELECT * FROM candidates ORDER BY (pos<=CASE WHEN type IN ('paper','patent') THEN 2 ELSE 1 END) DESC,
        statistical_year DESC NULLS LAST,public_id LIMIT 6
)
SELECT jsonb_build_object('id',a.public_id,'type',a.type,'title',a.title,'statistical_year',a.statistical_year,
    'authors_display',ARRAY(SELECT raw_name FROM contributions WHERE achievement_id=a.id ORDER BY author_order NULLS LAST,id),
    'organization_name',(SELECT COALESCE(o.canonical_name,ao.raw_organization_name)
        FROM achievement_organizations ao LEFT JOIN organizations o ON o.id=ao.organization_id
        WHERE ao.achievement_id=a.id ORDER BY o.id IS NULL,ao.confirmed DESC,ao.id LIMIT 1),
    'venue_or_meta',COALESCE(a.venue,a.type_details->>'funder',a.type_details->>'award_system',a.type_details->>'patent_kind'))
FROM chosen a ORDER BY statistical_year DESC NULLS LAST,public_id";

const TEAMS: &str = "
SELECT jsonb_build_object('total_teams',total_teams,'total_edges',COALESCE(total_edges, (payload->>'total_edges')::bigint, 0),
    'sample_teams',(SELECT COALESCE(jsonb_agg(sample),'[]') FROM (
        SELECT team_id,title AS label,(card->>'member_count')::integer AS member_count,primary_org_name,primary_topic_name
        FROM coauthor_teams WHERE atlas_key=$1 ORDER BY rank_pos LIMIT 6
    ) sample))
FROM coauthor_team_atlas WHERE atlas_key=$1 AND visibility_ver=$2";
