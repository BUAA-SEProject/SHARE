//! 存量污染治理工具：按新姓名兼容护栏审计并倒序无损撤销误并/误归属、重刷污染姓名键并清理无效脏桶。
use super::{
    indexer::{self, CREDIT_ORGS},
    name_key::{
        effective_full_names_review_worthy, names_hard_conflict, names_orcid_review_worthy,
        scholar_credit_name_compatible, scholars_name_compatible,
    },
};
use crate::scholar_tx::{
    Result, db, invalid,
    undo::{UndoResult, undo_decision_tx},
};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use std::collections::{BTreeSet, HashMap, VecDeque};
use uuid::Uuid;

#[derive(Debug, Default, Serialize)]
pub struct RepairSample {
    pub id: i64,
    pub kind: String,
    pub decided_by: String,
    pub pair: String,
    pub rationale: String,
}

#[derive(Debug, Default, Serialize)]
pub struct RepairSummary {
    pub apply: bool,
    pub bad_seed_merges: usize,
    pub bad_seed_links: usize,
    pub collateral_decisions: usize,
    pub skipped_human_collateral: usize,
    pub total_to_undo: usize,
    pub undone_ok: usize,
    pub undone_blocked: usize,
    pub blocked_samples: Vec<String>,
    pub restored_contributions: usize,
    pub restored_scholars: usize,
    pub polluted_scholars_targeted: usize,
    pub name_keys_before: i64,
    pub name_keys_after: i64,
    pub dirty_buckets_before: i64,
    pub dirty_buckets_pruned: u64,
    pub dirty_buckets_after: i64,
    pub collateral_scholars_requeued: usize,
    pub restored_works_requeued: usize,
    pub sample_bad_merges: Vec<RepairSample>,
    pub sample_bad_links: Vec<RepairSample>,
}

#[derive(sqlx::FromRow)]
struct MergeRow {
    id: i64,
    public_id: Uuid,
    decided_by_kind: String,
    rationale: String,
    snaps: Vec<Value>,
}

#[derive(sqlx::FromRow)]
struct LinkRow {
    id: i64,
    public_id: Uuid,
    decided_by_kind: String,
    rationale: String,
    scholar_name: Option<String>,
    scholar_aliases: Value,
    raw_names: Vec<String>,
}

fn json_aliases(v: &Value) -> Vec<String> {
    v["aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// 初步筛选候选误并；对可能是 Layer-0 同 ORCID AI 拼写复核的条目返回 `(pair, needs_orcid_verify)`。
fn classify_merge_candidate(row: &MergeRow) -> Option<(String, bool)> {
    if row.snaps.len() != 2 {
        return None;
    }
    let n0 = row.snaps[0]["name"].as_str()?;
    let n1 = row.snaps[1]["name"].as_str()?;
    let a0 = json_aliases(&row.snaps[0]);
    let a1 = json_aliases(&row.snaps[1]);
    if scholars_name_compatible(n0, &a0, n1, &a1) {
        return None;
    }
    let pair = format!("{n0} / {n1}");
    let han_conflict = std::iter::once(n0)
        .chain(a0.iter().map(String::as_str))
        .any(|x| {
            std::iter::once(n1)
                .chain(a1.iter().map(String::as_str))
                .any(|y| names_hard_conflict(x, y))
        });
    let maybe_layer0_ai_spelling = !han_conflict
        && row.decided_by_kind == "ai"
        && !row.rationale.contains("多ORCID")
        && names_orcid_review_worthy(n0, n1)
        && effective_full_names_review_worthy(n0, &a0, n1, &a1);
    Some((pair, maybe_layer0_ai_spelling))
}

/// 精确核验某条候选合并是否真为 Layer-0 同 ORCID AI 拼写复核：
/// 由于 `ux_scholars_scope_orcid` 禁止两名学者同时在 `scholars.orcid` 存同一值，
/// 必须综合核对 `before_snapshot->>'orcid'`、幸存者 `after_snapshot->>'orcid'` 与被迁移署名的观测 ORCID。
async fn is_verified_layer0_same_orcid_merge(pool: &PgPool, row: &MergeRow) -> Result<bool> {
    let mut orcids: BTreeSet<String> = BTreeSet::new();
    let mut s_before_orcid = [None, None];
    let mut s_after_orcid = [None, None];
    for (idx, snap) in row.snaps.iter().take(2).enumerate() {
        if let Some(o) = snap["orcid"]
            .as_str()
            .and_then(crate::paper::normalize_orcid)
        {
            s_before_orcid[idx] = Some(o.clone());
            orcids.insert(o);
        }
        if let Some(o) = snap["after_orcid"]
            .as_str()
            .and_then(crate::paper::normalize_orcid)
        {
            s_after_orcid[idx] = Some(o.clone());
            orcids.insert(o);
        }
    }
    // 查询本次合并涉及的被迁移署名观测 ORCID，以及幸存者自身的确认署名观测 ORCID。
    let moved_orcids: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT e.before_snapshot->'evidence'->0->>'orcid'
         FROM governance_decision_effects e
         WHERE e.decision_id = $1
           AND e.target_kind = 'contribution'
           AND e.before_snapshot->'evidence'->0->>'orcid' IS NOT NULL",
    )
    .bind(row.id)
    .fetch_all(pool)
    .await
    .map_err(db)?;
    let mut moved_norm: BTreeSet<String> = BTreeSet::new();
    for raw in moved_orcids {
        if let Some(o) = crate::paper::normalize_orcid(&raw) {
            moved_norm.insert(o.clone());
            orcids.insert(o);
        }
    }
    // 若双方合计 ORCID 不唯一（0 个或 >=2 个），绝不是 Layer-0 同 ORCID 拼写合并。
    if orcids.len() != 1 {
        return Ok(false);
    }
    let only_orcid = orcids.iter().next().unwrap();
    let survivor_idx = if row.snaps[0]["merged_into_id"].is_null() {
        0
    } else {
        1
    };
    let absorbed_idx = 1 - survivor_idx;
    let absorbed_has =
        s_before_orcid[absorbed_idx].as_deref() == Some(only_orcid.as_str()) || moved_norm.contains(only_orcid);
    if !absorbed_has {
        return Ok(false);
    }
    if s_before_orcid[survivor_idx].as_deref() == Some(only_orcid.as_str()) {
        return Ok(true);
    }
    // 幸存者合并前 orcid 列为空时，检查其自身未被迁移的已确认署名是否也观测到了同一 ORCID。
    let Some(survivor_id) = row.snaps[survivor_idx]["id"].as_i64() else {
        return Ok(false);
    };
    let survivor_own_orcids: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT c.evidence->0->>'orcid'
         FROM contributions c
         WHERE c.scholar_id = $1
           AND c.status = 'confirmed'
           AND c.evidence->0->>'orcid' IS NOT NULL
           AND NOT EXISTS (
               SELECT 1 FROM governance_decision_effects e
               WHERE e.decision_id = $2 AND e.target_kind = 'contribution' AND e.target_id = c.id
           )",
    )
    .bind(survivor_id)
    .bind(row.id)
    .fetch_all(pool)
    .await
    .map_err(db)?;
    Ok(survivor_own_orcids
        .iter()
        .filter_map(|v| crate::paper::normalize_orcid(v))
        .any(|o| o == *only_orcid))
}

fn is_bad_link(row: &LinkRow) -> Option<String> {
    let scholar_name = row.scholar_name.as_deref()?;
    let scholar_aliases: Vec<String> = row
        .scholar_aliases
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    for raw in &row.raw_names {
        if !scholar_credit_name_compatible(scholar_name, &scholar_aliases, raw) {
            // 来源映射唯一且无纯汉字冲突、仅属 1 字符拼写差/中英混排时宽容放行。
            if row.rationale == "来源映射唯一"
                && !names_hard_conflict(scholar_name, raw)
                && names_orcid_review_worthy(scholar_name, raw)
            {
                continue;
            }
            return Some(format!("{scholar_name} <- {raw}"));
        }
    }
    None
}

fn alive_dirty_buckets_cte() -> String {
    // 一次性按 Hash 聚合预计算活跃桶，彻底消除对大校/全表的相关子查询 LIKE 扫描。
    format!(
        "WITH RECURSIVE org_scope(root_org, org) AS (
            SELECT DISTINCT organization_id, organization_id
            FROM governance_dirty_buckets WHERE organization_id IS NOT NULL
            UNION
            SELECT s.root_org, r.child_org_id
            FROM org_scope s JOIN organization_relations r ON r.parent_org_id = s.org
        ),
        bucket_orgs AS MATERIALIZED (
            SELECT DISTINCT organization_id AS org
            FROM governance_dirty_buckets WHERE organization_id IS NOT NULL
        ),
        org_keys AS MATERIALIZED (
            SELECT m.organization_id AS org, k.scholar_id, k.name_key, k.key_kind
            FROM bucket_orgs bo
            JOIN scholar_org_memberships m ON m.organization_id = bo.org
            JOIN scholar_name_keys k ON k.scholar_id = m.scholar_id
            WHERE k.key_kind IN ('canonical', 'initial')
        ),
        exact_multi AS (
            SELECT org, name_key
            FROM org_keys
            WHERE name_key NOT LIKE 'initial:%'
            GROUP BY org, name_key
            HAVING count(DISTINCT scholar_id) >= 2
        ),
        init_projected AS (
            SELECT org, scholar_id, name_key AS init_k, true AS is_init
            FROM org_keys
            WHERE key_kind = 'initial' AND name_key LIKE 'initial:%'
            UNION ALL
            SELECT org, scholar_id,
                   'initial:' || split_part(substring(name_key from 6), '|', 1) || '|' ||
                   left(split_part(substring(name_key from 6), '|', 2), 1) AS init_k,
                   false AS is_init
            FROM org_keys
            WHERE key_kind = 'canonical' AND name_key LIKE 'full:%|%'
              AND length(split_part(substring(name_key from 6), '|', 2)) >= 1
        ),
        init_multi AS (
            SELECT org, init_k AS name_key
            FROM init_projected
            GROUP BY org, init_k
            HAVING bool_or(is_init) AND count(DISTINCT scholar_id) >= 2
        ),
        bucket_keys AS MATERIALIZED (
            SELECT DISTINCT name_key FROM governance_dirty_buckets
        ),
        live_credit_buckets AS (
            SELECT DISTINCT os.root_org AS org, c.canonical_name_key AS name_key
            FROM bucket_keys bk
            JOIN contributions c ON c.canonical_name_key = bk.name_key
            JOIN achievements a ON a.id = c.achievement_id
            CROSS JOIN LATERAL (SELECT ({CREDIT_ORGS})::bigint[] orgs) co
            JOIN org_scope os ON os.org = ANY(co.orgs)
            WHERE c.status = 'unresolved' AND c.scholar_id IS NULL
              AND a.publication_status IN ('published', 'pending_review')
        ),
        alive AS (
            SELECT b.id FROM governance_dirty_buckets b
            WHERE b.organization_id IS NULL
               OR EXISTS (SELECT 1 FROM exact_multi em WHERE em.org = b.organization_id AND em.name_key = b.name_key)
               OR EXISTS (SELECT 1 FROM init_multi im WHERE im.org = b.organization_id AND im.name_key = b.name_key)
               OR EXISTS (SELECT 1 FROM live_credit_buckets lc WHERE lc.org = b.organization_id AND lc.name_key = b.name_key)
        )"
    )
}

async fn count_dead_dirty_buckets(pool: &PgPool) -> Result<i64> {
    let sql = format!(
        "{} SELECT count(*) FROM governance_dirty_buckets b
         WHERE NOT EXISTS (SELECT 1 FROM alive a WHERE a.id = b.id)",
        alive_dirty_buckets_cte()
    );
    sqlx::query_scalar(&sql).fetch_one(pool).await.map_err(db)
}

async fn prune_dead_dirty_buckets(pool: &PgPool) -> Result<u64> {
    let sql = format!(
        "{} DELETE FROM governance_dirty_buckets b
         WHERE NOT EXISTS (SELECT 1 FROM alive a WHERE a.id = b.id)",
        alive_dirty_buckets_cte()
    );
    let deleted = sqlx::query(&sql)
        .execute(pool)
        .await
        .map_err(db)?
        .rows_affected();
    // 一次性重算剩余脏桶的 priority_tier，避免原脏键把桶卡在错误的低优先级。
    sqlx::query(
        "WITH counts AS (
            SELECT b.id, count(DISTINCT m.scholar_id) AS scholar_cnt
            FROM governance_dirty_buckets b
            LEFT JOIN scholar_name_keys n ON n.name_key = b.name_key
            LEFT JOIN scholar_org_memberships m
              ON m.scholar_id = n.scholar_id AND m.organization_id = b.organization_id
            GROUP BY b.id
        )
        UPDATE governance_dirty_buckets b
        SET priority_tier = CASE
            WHEN b.organization_id IS NULL THEN 4
            WHEN b.name_key LIKE 'initial:%' THEN 3
            WHEN c.scholar_cnt <= 1 THEN 0
            WHEN c.scholar_cnt <= 10 THEN 1
            ELSE 2
        END
        FROM counts c
        WHERE b.id = c.id",
    )
    .execute(pool)
    .await
    .map_err(db)?;
    Ok(deleted)
}

pub async fn run_repair(pool: &PgPool, apply: bool) -> Result<RepairSummary> {
    if apply {
        let enabled: bool =
            sqlx::query_scalar("SELECT auto_enabled FROM ai_governance_policy WHERE id=1")
                .fetch_one(pool)
                .await
                .map_err(db)?;
        if enabled {
            return Err(invalid(
                "请先将 ai_governance_policy.auto_enabled 设为 false 暂停自动治理后再执行 --apply",
            ));
        }
    }

    let mut summary = RepairSummary {
        apply,
        name_keys_before: sqlx::query_scalar("SELECT count(*) FROM scholar_name_keys")
            .fetch_one(pool)
            .await
            .map_err(db)?,
        dirty_buckets_before: sqlx::query_scalar("SELECT count(*) FROM governance_dirty_buckets")
            .fetch_one(pool)
            .await
            .map_err(db)?,
        ..Default::default()
    };

    // 1. 仅投影判定所需字段扫描活跃自动 merge_scholar（避免拉取整行 biography 浪费内存）。
    let merges: Vec<MergeRow> = sqlx::query_as(
        "SELECT d.id, d.public_id, d.decided_by_kind, d.rationale,
                array_agg(
                    jsonb_build_object(
                        'id', e.target_id,
                        'name', e.before_snapshot->>'name',
                        'aliases', coalesce(e.before_snapshot->'aliases', '[]'::jsonb),
                        'orcid', e.before_snapshot->>'orcid',
                        'after_orcid', e.after_snapshot->>'orcid',
                        'merged_into_id', e.after_snapshot->'merged_into_id'
                    )
                    ORDER BY e.target_id
                ) AS snaps
         FROM governance_decisions d
         JOIN governance_decision_effects e
           ON e.decision_id = d.id AND e.target_kind = 'scholar'
         WHERE d.undone_by_decision_id IS NULL
           AND d.decision_kind = 'merge_scholar'
           AND d.decided_by_kind IN ('ai', 'rule')
         GROUP BY d.id
         ORDER BY d.id ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(db)?;

    let mut seed_ids: BTreeSet<i64> = BTreeSet::new();
    let mut public_by_id: HashMap<i64, Uuid> = HashMap::new();
    for row in &merges {
        let Some((pair, maybe_layer0_ai_spelling)) = classify_merge_candidate(row) else {
            continue;
        };
        if maybe_layer0_ai_spelling && is_verified_layer0_same_orcid_merge(pool, row).await? {
            continue;
        }
        seed_ids.insert(row.id);
        public_by_id.insert(row.id, row.public_id);
        summary.bad_seed_merges += 1;
        if summary.sample_bad_merges.len() < 40 {
            summary.sample_bad_merges.push(RepairSample {
                id: row.id,
                kind: "merge_scholar".into(),
                decided_by: row.decided_by_kind.clone(),
                pair,
                rationale: row.rationale.clone(),
            });
        }
    }

    let links: Vec<LinkRow> = sqlx::query_as(
        "SELECT d.id, d.public_id, d.decided_by_kind, d.rationale,
                max(e.before_snapshot->>'name') FILTER (WHERE e.target_kind = 'scholar') AS scholar_name,
                coalesce(
                    (array_agg(coalesce(e.before_snapshot->'aliases', '[]'::jsonb))
                        FILTER (WHERE e.target_kind = 'scholar'))[1],
                    '[]'::jsonb
                ) AS scholar_aliases,
                coalesce(
                    array_agg(e.before_snapshot->>'raw_name')
                        FILTER (WHERE e.target_kind = 'contribution' AND e.before_snapshot ? 'raw_name'),
                    ARRAY[]::text[]
                ) AS raw_names
         FROM governance_decisions d
         JOIN governance_decision_effects e
           ON e.decision_id = d.id AND e.target_kind IN ('scholar', 'contribution')
         WHERE d.undone_by_decision_id IS NULL
           AND d.decision_kind = 'link_contributions'
           AND d.decided_by_kind IN ('ai', 'rule')
         GROUP BY d.id
         ORDER BY d.id ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(db)?;

    for row in &links {
        if let Some(pair) = is_bad_link(row) {
            seed_ids.insert(row.id);
            public_by_id.insert(row.id, row.public_id);
            summary.bad_seed_links += 1;
            if summary.sample_bad_links.len() < 40 {
                summary.sample_bad_links.push(RepairSample {
                    id: row.id,
                    kind: "link_contributions".into(),
                    decided_by: row.decided_by_kind.clone(),
                    pair,
                    rationale: row.rationale.clone(),
                });
            }
        }
    }

    // 2. 计算 LIFO 依赖闭包（含 scholar / contribution / exclusion），绝不静默撤销 human / scholar_self 人工决定。
    let mut to_undo: BTreeSet<i64> = seed_ids.clone();
    let mut skipped_human: BTreeSet<i64> = BTreeSet::new();
    if let Some(&min_seed) = seed_ids.first() {
        let edges: Vec<(i64, Uuid, String, String, i64)> = sqlx::query_as(
            "SELECT d.id, d.public_id, d.decided_by_kind, e.target_kind, e.target_id
             FROM governance_decisions d
             JOIN governance_decision_effects e ON e.decision_id = d.id
             WHERE d.id >= $1
               AND d.undone_by_decision_id IS NULL
               AND d.decision_kind IN ('merge_scholar', 'link_contributions')
               AND e.target_kind IN ('scholar', 'contribution', 'exclusion')
             ORDER BY d.id ASC",
        )
        .bind(min_seed)
        .fetch_all(pool)
        .await
        .map_err(db)?;

        let mut by_target: HashMap<(String, i64), Vec<i64>> = HashMap::new();
        let mut by_decision: HashMap<i64, Vec<(String, i64)>> = HashMap::new();
        let mut by_kind: HashMap<i64, String> = HashMap::new();
        for (did, pid, decided_by, kind, tid) in edges {
            public_by_id.entry(did).or_insert(pid);
            by_kind.entry(did).or_insert(decided_by);
            by_target.entry((kind.clone(), tid)).or_default().push(did);
            by_decision.entry(did).or_default().push((kind, tid));
        }

        let mut queue: VecDeque<i64> = seed_ids.iter().copied().collect();
        while let Some(did) = queue.pop_front() {
            if let Some(targets) = by_decision.get(&did) {
                for key in targets {
                    if let Some(related) = by_target.get(key) {
                        for &later in related {
                            if later > did {
                                let auto = by_kind
                                    .get(&later)
                                    .is_some_and(|k| matches!(k.as_str(), "ai" | "rule"));
                                if !auto {
                                    skipped_human.insert(later);
                                    continue;
                                }
                                if to_undo.insert(later) {
                                    queue.push_back(later);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    summary.total_to_undo = to_undo.len();
    summary.collateral_decisions = to_undo.len().saturating_sub(seed_ids.len());
    summary.skipped_human_collateral = skipped_human.len();

    let mut restored_scholar_uuids: BTreeSet<Uuid> = BTreeSet::new();
    let mut collateral_scholar_uuids: BTreeSet<Uuid> = BTreeSet::new();
    let mut affected_work_uuids: BTreeSet<Uuid> = BTreeSet::new();

    if apply && !to_undo.is_empty() {
        let actor: i64 = sqlx::query_scalar(
            "SELECT id FROM accounts WHERE is_admin AND status='active' ORDER BY id LIMIT 1",
        )
        .fetch_optional(pool)
        .await
        .map_err(db)?
        .ok_or_else(|| invalid("找不到可用的管理员账号用于执行撤销"))?;

        for &did in to_undo.iter().rev() {
            let Some(&pid) = public_by_id.get(&did) else {
                continue;
            };
            let is_seed = seed_ids.contains(&did);
            let reason = if is_seed {
                "修复不同全名误并/误归属（严格姓名护栏回滚）"
            } else {
                "为回滚上游误并按依赖倒序暂撤，将在新护栏下重评"
            };
            let mut tx = pool.begin().await.map_err(db)?;
            match undo_decision_tx(&mut tx, pid, actor, false, reason).await? {
                UndoResult::Undone {
                    restored_contributions,
                    restored_scholars,
                    affected_achievements,
                    ..
                } => {
                    tx.commit().await.map_err(db)?;
                    summary.undone_ok += 1;
                    summary.restored_contributions += restored_contributions;
                    for uid in restored_scholars {
                        restored_scholar_uuids.insert(uid);
                        if !is_seed {
                            collateral_scholar_uuids.insert(uid);
                        }
                    }
                    affected_work_uuids.extend(affected_achievements);
                }
                UndoResult::Blocked { conflicts } => {
                    tx.rollback().await.map_err(db)?;
                    summary.undone_blocked += 1;
                    if summary.blocked_samples.len() < 20 {
                        summary
                            .blocked_samples
                            .push(format!("decision#{did}: {conflicts:?}"));
                    }
                }
            }
        }
    }
    summary.restored_scholars = restored_scholar_uuids.len();

    // 3. 重刷所有多键/含 initial:* 键/被撤销恢复的活跃学者的 scholar_name_keys（不触发入队）。
    let mut polluted_ids: BTreeSet<i64> = sqlx::query_scalar(
        "SELECT s.id FROM scholars s
         WHERE s.publication_status IN ('candidate', 'published')
           AND (
               EXISTS (
                   SELECT 1 FROM scholar_name_keys k
                   WHERE k.scholar_id = s.id AND k.key_kind = 'initial'
               )
               OR (
                   SELECT count(*) FROM scholar_name_keys k WHERE k.scholar_id = s.id
               ) > 1
           )
         ORDER BY s.id",
    )
    .fetch_all(pool)
    .await
    .map_err(db)?
    .into_iter()
    .collect();

    if !restored_scholar_uuids.is_empty() {
        let uuids: Vec<Uuid> = restored_scholar_uuids.iter().copied().collect();
        let restored_ids: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM scholars WHERE public_id = ANY($1)")
                .bind(&uuids)
                .fetch_all(pool)
                .await
                .map_err(db)?;
        polluted_ids.extend(restored_ids);
    }

    summary.polluted_scholars_targeted = polluted_ids.len();

    if apply {
        let ids_vec: Vec<i64> = polluted_ids.into_iter().collect();
        for chunk in ids_vec.chunks(512) {
            let mut tx = pool.begin().await.map_err(db)?;
            indexer::refresh(&mut tx, chunk).await.map_err(db)?;
            tx.commit().await.map_err(db)?;
        }

        // 4. 清理失效/噪音脏桶，并重新唤醒：(a) 因依赖暂撤的无辜学者，(b) 撤回后回到 unresolved 的成果署名。
        summary.dirty_buckets_pruned = prune_dead_dirty_buckets(pool).await?;

        if !collateral_scholar_uuids.is_empty() {
            let uuids: Vec<Uuid> = collateral_scholar_uuids.iter().copied().collect();
            let c_ids: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM scholars
                 WHERE public_id = ANY($1) AND publication_status IN ('candidate', 'published')",
            )
            .bind(&uuids)
            .fetch_all(pool)
            .await
            .map_err(db)?;
            summary.collateral_scholars_requeued = c_ids.len();
            for chunk in c_ids.chunks(256) {
                let mut tx = pool.begin().await.map_err(db)?;
                indexer::changed_people(&mut tx, chunk).await.map_err(db)?;
                tx.commit().await.map_err(db)?;
            }
        }

        if !affected_work_uuids.is_empty() {
            let uuids: Vec<Uuid> = affected_work_uuids.iter().copied().collect();
            let work_ids: Vec<i64> =
                sqlx::query_scalar("SELECT id FROM achievements WHERE public_id = ANY($1)")
                    .bind(&uuids)
                    .fetch_all(pool)
                    .await
                    .map_err(db)?;
            summary.restored_works_requeued = work_ids.len();
            for chunk in work_ids.chunks(256) {
                let mut tx = pool.begin().await.map_err(db)?;
                let rows = indexer::index_work_credits_and_collect(&mut tx, chunk)
                    .await
                    .map_err(db)?;
                tx.commit().await.map_err(db)?;
                if !rows.is_empty() {
                    indexer::enqueue_many_pool(pool, &rows, "contribution")
                        .await
                        .map_err(db)?;
                }
            }
        }
    } else {
        summary.dirty_buckets_pruned = count_dead_dirty_buckets(pool).await? as u64;
    }

    summary.name_keys_after = sqlx::query_scalar("SELECT count(*) FROM scholar_name_keys")
        .fetch_one(pool)
        .await
        .map_err(db)?;
    summary.dirty_buckets_after =
        sqlx::query_scalar("SELECT count(*) FROM governance_dirty_buckets")
            .fetch_one(pool)
            .await
            .map_err(db)?;

    Ok(summary)
}
