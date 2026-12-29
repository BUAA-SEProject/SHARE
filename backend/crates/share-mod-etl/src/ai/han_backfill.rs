//! 存量学者中文名规范化回填、姓名键重算与专利合著案件重入队，以及可撤销的姓名富化共享事务。
use super::{
    indexer::{self, CREDIT_ORGS},
    name_key::{self, NameKeyKind},
};
use crate::scholar_tx::{
    Result, Target, db, emit_change, finish_effects, normalize_name, record_decision, record_effect,
};
use serde::Serialize;
use serde_json::{Value, json};
use share_domain::outbox_events::PRIORITY_NORMAL;
use sqlx::PgPool;
use std::collections::{BTreeSet, HashMap, HashSet};
use uuid::Uuid;

const MAX_ALIASES: usize = 20;
const SAMPLE_PROMOTIONS_CAP: usize = 30;
const SAMPLE_SKIPPED_CAP: usize = 20;
const SAMPLE_BUCKETS_CAP: usize = 30;

#[derive(Debug, Default, Serialize)]
pub struct BackfillHanSummary {
    pub apply: bool,
    pub candidates_scanned: usize,
    pub promoted: usize,
    pub skipped_conflict_or_ambiguous: usize,
    pub skipped_already_clean: usize,
    pub name_keys_refreshed: usize,
    pub contributions_rekeyed: usize,
    pub buckets_enqueued: u64,
    pub sample_promotions: Vec<String>,
    pub sample_skipped: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct RequeuePatentSummary {
    pub apply: bool,
    pub cases_matched: usize,
    pub distinct_buckets: usize,
    pub buckets_enqueued: u64,
    pub sample_buckets: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct LockedScholar {
    id: i64,
    public_id: Uuid,
    name: String,
    aliases: Vec<String>,
    publication_status: String,
    bound: bool,
    disputed: bool,
}

async fn lock_editable_scholar(
    tx: &mut share_storage::PgTx<'_>,
    scholar_id: i64,
) -> Result<Option<LockedScholar>> {
    let row: Option<LockedScholar> = sqlx::query_as(
        "SELECT s.id, s.public_id, s.name, s.aliases, s.publication_status,
                EXISTS(SELECT 1 FROM ownership_bindings ob WHERE ob.scholar_id = s.id AND ob.status = 'active') AS bound,
                EXISTS(SELECT 1 FROM ownership_disputes od WHERE od.scholar_id = s.id AND od.status = 'open')
                  OR EXISTS(SELECT 1 FROM claim_applications ca
                            WHERE ca.scholar_id = s.id
                              AND ca.claim_status IN ('submitted', 'verifying', 'needs_supplement', 'pending_review')) AS disputed
         FROM scholars s
         WHERE s.id = $1
         FOR UPDATE",
    )
    .bind(scholar_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)?;

    Ok(row.filter(|s| {
        matches!(s.publication_status.as_str(), "published" | "candidate") && !s.bound && !s.disputed
    }))
}

fn is_spaced_same_han(candidate: &str, target_han_simplified: &str) -> bool {
    let trimmed = candidate.trim();
    trimmed.chars().any(char::is_whitespace)
        && name_key::pure_han_name(trimmed)
            .is_some_and(|h| name_key::to_simplified_han(&h) == target_han_simplified)
}

/// 构造提升中文主名后的规范别名列表（上限 20，按 `normalize_name` 去重，永不重复新简体主名）：
/// - 剔除与新简体主名等价的旧项、与双语混排旧主名完全同形的脏副本，以及带空格反序同字中文；
/// - 旧主名降级为别名：双语混排优先剥离出纯拉丁名，否则保留原主名（带空格反序同字中文不降级）；
/// - 追加繁体等 `extra_aliases` 并严格截断至 `<= 20`。
pub(super) fn build_promoted_han_aliases(
    cur_name: &str,
    cur_aliases: &[String],
    new_han_simplified: &str,
    extra_aliases: &[String],
) -> Vec<String> {
    let target_norm = normalize_name(new_han_simplified);
    let cur_norm = normalize_name(cur_name);
    let bilingual_clean = name_key::clean_latin_from_bilingual(cur_name);

    let demoted = if let Some(latin) = &bilingual_clean {
        let trimmed = latin.trim();
        (!trimmed.is_empty() && normalize_name(trimmed) != target_norm).then(|| trimmed.to_owned())
    } else {
        let trimmed = cur_name.trim();
        (!trimmed.is_empty()
            && normalize_name(trimmed) != target_norm
            && !is_spaced_same_han(trimmed, new_han_simplified))
        .then(|| trimmed.to_owned())
    };

    let mut seen = HashSet::from([target_norm]);
    let mut kept_existing = Vec::with_capacity(cur_aliases.len());
    for alias in cur_aliases {
        let trimmed = alias.trim();
        if trimmed.is_empty() {
            continue;
        }
        let norm = normalize_name(trimmed);
        if bilingual_clean.is_some() && norm == cur_norm {
            continue;
        }
        if is_spaced_same_han(trimmed, new_han_simplified) {
            continue;
        }
        if seen.insert(norm) {
            kept_existing.push(trimmed.to_owned());
        }
    }

    let demoted_needed = demoted
        .as_ref()
        .is_some_and(|d| !seen.contains(&normalize_name(d)));
    if demoted_needed
        && kept_existing.len() >= MAX_ALIASES
        && let Some(removed) = kept_existing.pop()
    {
        seen.remove(&normalize_name(&removed));
    }

    let mut next_aliases = kept_existing;
    if let Some(d) = demoted
        && next_aliases.len() < MAX_ALIASES
        && seen.insert(normalize_name(&d))
    {
        next_aliases.push(d);
    }
    for extra in extra_aliases {
        if next_aliases.len() >= MAX_ALIASES {
            break;
        }
        let trimmed = extra.trim();
        if !trimmed.is_empty()
            && !is_spaced_same_han(trimmed, new_han_simplified)
            && seen.insert(normalize_name(trimmed))
        {
            next_aliases.push(trimmed.to_owned());
        }
    }
    next_aliases.truncate(MAX_ALIASES);
    next_aliases
}

/// 判定候选拉丁全名是否为非缩写的规范全名（无汉字、Canonical 键，且姓与名均至少含一个 >=2 字母词元，排除 `Y. M. Ban` 双首字母伪全名）。
pub(super) fn is_expandable_canonical_latin(candidate: &str) -> bool {
    let clean = name_key::clean_raw_name(candidate);
    if clean.is_empty()
        || clean.chars().count() > 200
        || clean.chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}'))
    {
        return false;
    }
    let parsed = name_key::parse_name(&clean);
    if parsed.kind != NameKeyKind::Canonical || parsed.canonical_key.starts_with("literal:") {
        return false;
    }
    let multi_char_tokens = clean
        .split(|c: char| !c.is_alphabetic())
        .filter(|tok| tok.chars().count() >= 2)
        .count();
    multi_char_tokens >= 2
}

fn merge_summary(base: Value, extra: Value) -> Value {
    let mut summary = base;
    if let (Value::Object(map), Value::Object(extra_map)) = (&mut summary, extra) {
        for (k, v) in extra_map {
            map.entry(k).or_insert(v);
        }
    }
    summary
}

/// 原子化将学者主名提升为规范简体中文名（记录可撤销 `enrich_name` 决策、更新 Outbox 与派生姓名键，并在提交后入队增量脏桶）。
/// 若学者已处于目标简体名或不满足事务内护栏，安全返回 `Ok(None)`。
pub(super) async fn promote_scholar_name_tx(
    pool: &PgPool,
    scholar_id: i64,
    new_han_simplified: &str,
    extra_aliases: &[String],
    rationale: &str,
    summary_extra: Value,
) -> Result<Option<u64>> {
    let target_han = new_han_simplified.trim();
    if name_key::pure_han_name(target_han).as_deref() != Some(target_han)
        || name_key::to_simplified_han(target_han) != target_han
    {
        return Ok(None);
    }

    let mut tx = pool.begin().await.map_err(db)?;
    let Some(scholar) = lock_editable_scholar(&mut tx, scholar_id).await? else {
        return Ok(None);
    };
    let cur_trimmed = scholar.name.trim();
    if cur_trimmed == target_han || !name_key::pure_han_compatible(cur_trimmed, target_han) {
        return Ok(None);
    }

    // 事务内复核已确认署名与现有别名无任何汉字冲突。
    let confirmed_han: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT raw_name
         FROM contributions
         WHERE scholar_id = $1
           AND status = 'confirmed'
           AND (raw_name ~ ('[' || chr(13312) || '-' || chr(40959) || ']') OR raw_name LIKE '%&#%')",
    )
    .bind(scholar.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    let check_iter = std::iter::once(target_han)
        .chain(std::iter::once(cur_trimmed))
        .chain(scholar.aliases.iter().map(String::as_str))
        .chain(confirmed_han.iter().map(String::as_str));
    let Some((verified_han, db_variants)) = name_key::unique_han_name(cur_trimmed, check_iter)
    else {
        return Ok(None);
    };
    if verified_han != target_han {
        return Ok(None);
    }

    let mut all_extras: Vec<String> = extra_aliases.to_vec();
    for v in db_variants {
        if !all_extras.contains(&v) {
            all_extras.push(v);
        }
    }
    let next_aliases =
        build_promoted_han_aliases(&scholar.name, &scholar.aliases, target_han, &all_extras);

    let summary = merge_summary(
        json!({
            "scholar_id": scholar.public_id,
            "before_name": scholar.name,
            "name": target_han,
            "display_label": target_han,
        }),
        summary_extra,
    );
    let (decision_id, _) = record_decision(
        &mut tx,
        "enrich_name",
        "rule",
        None,
        None,
        rationale,
        summary,
        "v5",
    )
    .await?;
    record_effect(
        &mut tx,
        decision_id,
        "scholar",
        "enrich_name",
        &[scholar.public_id],
    )
    .await?;
    sqlx::query(
        "UPDATE scholars
         SET name = $2,
             normalized_name = $3,
             aliases = $4,
             version = version + 1,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(scholar.id)
    .bind(target_han)
    .bind(normalize_name(target_han))
    .bind(&next_aliases)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    finish_effects(&mut tx, decision_id).await?;
    emit_change(
        &mut tx,
        Target::Scholar,
        scholar.public_id,
        PRIORITY_NORMAL,
        false,
        None,
    )
    .await?;
    let delta_buckets = indexer::refresh_people_and_collect_delta(&mut tx, &[scholar.id])
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;

    let enqueued = if delta_buckets.is_empty() {
        0
    } else {
        indexer::enqueue_many_pool(pool, &delta_buckets, "scholar")
            .await
            .map_err(db)?
    };
    Ok(Some(enqueued))
}

/// 原子化将 ORCID 核实的纯首字母缩写主名（如 `Y. Ban`）展开为规范拉丁全名（如 `Yong Ban`），
/// 原缩写降级入 `aliases`，从而立即在 `scholar_name_keys` 建立 `full:*` 规范键并唤醒同校全名/缩写脏桶。
pub(super) async fn promote_initial_to_full_latin_tx(
    pool: &PgPool,
    scholar_id: i64,
    expanded_latin: &str,
    rationale: &str,
    summary_extra: Value,
) -> Result<Option<u64>> {
    let expanded = name_key::clean_raw_name(expanded_latin);
    if !is_expandable_canonical_latin(&expanded) {
        return Ok(None);
    }

    let mut tx = pool.begin().await.map_err(db)?;
    let Some(scholar) = lock_editable_scholar(&mut tx, scholar_id).await? else {
        return Ok(None);
    };
    let cur_trimmed = scholar.name.trim();
    if name_key::parse_name(cur_trimmed).kind != NameKeyKind::Initial
        || !name_key::names_orcid_compatible(cur_trimmed, &expanded)
        || !name_key::scholar_credit_name_compatible(cur_trimmed, &scholar.aliases, &expanded)
    {
        return Ok(None);
    }

    let confirmed_names: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT raw_name FROM contributions WHERE scholar_id = $1 AND status = 'confirmed'",
    )
    .bind(scholar.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    if confirmed_names
        .iter()
        .any(|raw| name_key::names_hard_conflict(raw, &expanded))
    {
        return Ok(None);
    }

    let mut seen = HashSet::from([normalize_name(&expanded)]);
    let mut next_aliases = Vec::with_capacity(scholar.aliases.len() + 1);
    for alias in &scholar.aliases {
        let trimmed = alias.trim();
        if !trimmed.is_empty() && seen.insert(normalize_name(trimmed)) {
            next_aliases.push(trimmed.to_owned());
        }
    }
    if !cur_trimmed.is_empty() && seen.insert(normalize_name(cur_trimmed)) {
        next_aliases.push(cur_trimmed.to_owned());
    }
    if next_aliases.len() > MAX_ALIASES {
        return Ok(None);
    }

    let summary = merge_summary(
        json!({
            "scholar_id": scholar.public_id,
            "before_name": scholar.name,
            "name": expanded,
            "expanded_latin": expanded,
            "display_label": expanded,
        }),
        summary_extra,
    );
    let (decision_id, _) = record_decision(
        &mut tx,
        "enrich_name",
        "rule",
        None,
        None,
        rationale,
        summary,
        "v5",
    )
    .await?;
    record_effect(
        &mut tx,
        decision_id,
        "scholar",
        "enrich_name",
        &[scholar.public_id],
    )
    .await?;
    sqlx::query(
        "UPDATE scholars
         SET name = $2,
             normalized_name = $3,
             aliases = $4,
             version = version + 1,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(scholar.id)
    .bind(&expanded)
    .bind(normalize_name(&expanded))
    .bind(&next_aliases)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    finish_effects(&mut tx, decision_id).await?;
    emit_change(
        &mut tx,
        Target::Scholar,
        scholar.public_id,
        PRIORITY_NORMAL,
        false,
        None,
    )
    .await?;
    let delta_buckets = indexer::refresh_people_and_collect_delta(&mut tx, &[scholar.id])
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;

    let enqueued = if delta_buckets.is_empty() {
        0
    } else {
        indexer::enqueue_many_pool(pool, &delta_buckets, "scholar")
            .await
            .map_err(db)?
    };
    Ok(Some(enqueued))
}

async fn collect_rekeyed_credit_buckets(
    pool: &PgPool,
    ids: &[i64],
) -> Result<Vec<(Option<i64>, String)>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    sqlx::query_as(&format!(
        "WITH RECURSIVE pending AS MATERIALIZED (
            SELECT c.id, c.canonical_name_key k, c.source_author_key, c.evidence, a.data_scope,
                   ({CREDIT_ORGS})::bigint[] orgs
            FROM contributions c
            JOIN achievements a ON a.id = c.achievement_id
            WHERE c.id = ANY($1)
              AND c.status = 'unresolved'
              AND c.scholar_id IS NULL
              AND a.publication_status IN ('published', 'pending_review')
        ),
        credit_orgs(cid, org) AS (
            SELECT p.id, unnest(p.orgs) FROM pending p
            UNION
            SELECT co.cid, r.parent_org_id
            FROM credit_orgs co
            JOIN organization_relations r ON r.child_org_id = co.org
        )
        SELECT DISTINCT p.orgs[1], p.k
        FROM pending p
        WHERE (p.source_author_key IS NOT NULL AND EXISTS(
                SELECT 1 FROM scholar_source_mappings sm WHERE sm.external_author_key = p.source_author_key))
           OR (p.evidence->0->>'orcid_verified' = 'true' AND p.evidence->0->>'orcid' IS NOT NULL AND EXISTS(
                SELECT 1 FROM scholars s
                WHERE s.data_scope = p.data_scope
                  AND s.orcid = p.evidence->0->>'orcid'
                  AND s.publication_status IN ('published', 'candidate')))
           OR (cardinality(p.orgs) > 0 AND EXISTS(
                SELECT 1 FROM credit_orgs co
                JOIN scholar_name_keys k ON k.name_key = p.k AND k.key_kind IN ('canonical', 'initial')
                JOIN scholar_org_memberships m ON m.organization_id = co.org AND m.scholar_id = k.scholar_id
                WHERE co.cid = p.id))
           OR (cardinality(p.orgs) > 0 AND p.k LIKE 'initial:%' AND EXISTS(
                SELECT 1 FROM credit_orgs co
                JOIN scholar_name_keys k ON k.name_key LIKE 'full:' || substring(p.k from 9) || '%'
                                        AND k.key_kind IN ('canonical', 'initial')
                JOIN scholar_org_memberships m ON m.organization_id = co.org AND m.scholar_id = k.scholar_id
                WHERE co.cid = p.id))"
    ))
    .bind(ids)
    .fetch_all(pool)
    .await
    .map_err(db)
}

/// 存量学者中文名规范化回填与 `lv`/`lyu`/`nv`/空格中文姓名键重算。
pub async fn run_backfill_han_names(pool: &PgPool, apply: bool) -> Result<BackfillHanSummary> {
    let mut summary = BackfillHanSummary {
        apply,
        ..Default::default()
    };

    // 1. 一次集合查询定位主名、别名或已确认署名中含汉字（或 HTML 字符实体）的可编辑存量学者。
    let candidate_ids: Vec<i64> = sqlx::query_scalar(
        "WITH han_scholars AS (
            SELECT s.id
            FROM scholars s
            WHERE s.data_scope = 'real'
              AND s.publication_status IN ('published', 'candidate')
              AND (
                  s.name ~ ('[' || chr(13312) || '-' || chr(40959) || ']')
                  OR s.name LIKE '%&#%'
                  OR array_to_string(s.aliases, ' ') ~ ('[' || chr(13312) || '-' || chr(40959) || ']')
                  OR array_to_string(s.aliases, ' ') LIKE '%&#%'
              )
            UNION
            SELECT c.scholar_id
            FROM contributions c
            JOIN scholars s ON s.id = c.scholar_id
            WHERE c.status = 'confirmed'
              AND c.scholar_id IS NOT NULL
              AND s.data_scope = 'real'
              AND s.publication_status IN ('published', 'candidate')
              AND (
                  c.raw_name ~ ('[' || chr(13312) || '-' || chr(40959) || ']')
                  OR c.raw_name LIKE '%&#%'
              )
        )
        SELECT s.id
        FROM han_scholars hs
        JOIN scholars s ON s.id = hs.id
        WHERE NOT EXISTS (SELECT 1 FROM ownership_bindings ob WHERE ob.scholar_id = s.id AND ob.status = 'active')
          AND NOT EXISTS (SELECT 1 FROM ownership_disputes od WHERE od.scholar_id = s.id AND od.status = 'open')
          AND NOT EXISTS (SELECT 1 FROM claim_applications ca
                          WHERE ca.scholar_id = s.id
                            AND ca.claim_status IN ('submitted', 'verifying', 'needs_supplement', 'pending_review'))
        ORDER BY s.id",
    )
    .fetch_all(pool)
    .await
    .map_err(db)?;

    for chunk in candidate_ids.chunks(512) {
        let people: Vec<(i64, String, Vec<String>)> = sqlx::query_as(
            "SELECT id, name, aliases
             FROM scholars
             WHERE id = ANY($1)
               AND publication_status IN ('published', 'candidate')
             ORDER BY id",
        )
        .bind(chunk)
        .fetch_all(pool)
        .await
        .map_err(db)?;

        let contrib_rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT DISTINCT scholar_id, raw_name
             FROM contributions
             WHERE scholar_id = ANY($1)
               AND status = 'confirmed'
               AND (raw_name ~ ('[' || chr(13312) || '-' || chr(40959) || ']') OR raw_name LIKE '%&#%')",
        )
        .bind(chunk)
        .fetch_all(pool)
        .await
        .map_err(db)?;
        let mut by_scholar: HashMap<i64, Vec<String>> = HashMap::with_capacity(people.len());
        for (sid, raw) in contrib_rows {
            by_scholar.entry(sid).or_default().push(raw);
        }

        for (sid, cur_name, cur_aliases) in people {
            summary.candidates_scanned += 1;
            let confirmed = by_scholar.remove(&sid).unwrap_or_default();
            let cur_trimmed = cur_name.trim();
            let all_names = std::iter::once(cur_trimmed)
                .chain(cur_aliases.iter().map(String::as_str))
                .chain(confirmed.iter().map(String::as_str));

            match name_key::unique_han_name(cur_trimmed, all_names) {
                Some((han_simplified, variants)) => {
                    if han_simplified == cur_trimmed {
                        summary.skipped_already_clean += 1;
                        continue;
                    }
                    if !name_key::pure_han_compatible(cur_trimmed, &han_simplified) {
                        summary.skipped_conflict_or_ambiguous += 1;
                        if summary.sample_skipped.len() < SAMPLE_SKIPPED_CAP {
                            summary
                                .sample_skipped
                                .push(format!("{sid}:{cur_trimmed} (incompatible_simplified)"));
                        }
                        continue;
                    }
                    if apply {
                        match promote_scholar_name_tx(
                            pool,
                            sid,
                            &han_simplified,
                            &variants,
                            "存量学者中文名规范化回填",
                            json!({"source": "in_db_backfill", "variants": variants}),
                        )
                        .await?
                        {
                            Some(enqueued) => {
                                summary.promoted += 1;
                                summary.buckets_enqueued += enqueued;
                                if summary.sample_promotions.len() < SAMPLE_PROMOTIONS_CAP {
                                    summary
                                        .sample_promotions
                                        .push(format!("{cur_trimmed} -> {han_simplified}"));
                                }
                            }
                            None => {
                                summary.skipped_conflict_or_ambiguous += 1;
                                if summary.sample_skipped.len() < SAMPLE_SKIPPED_CAP {
                                    summary
                                        .sample_skipped
                                        .push(format!("{sid}:{cur_trimmed} (tx_guard_skipped)"));
                                }
                            }
                        }
                    } else {
                        summary.promoted += 1;
                        if summary.sample_promotions.len() < SAMPLE_PROMOTIONS_CAP {
                            summary
                                .sample_promotions
                                .push(format!("{cur_trimmed} -> {han_simplified}"));
                        }
                    }
                }
                None => {
                    summary.skipped_conflict_or_ambiguous += 1;
                    if summary.sample_skipped.len() < SAMPLE_SKIPPED_CAP {
                        summary
                            .sample_skipped
                            .push(format!("{sid}:{cur_trimmed} (conflict_or_ambiguous_han)"));
                    }
                }
            }
        }
    }

    // 2A. 刷新仍携带旧 lv/lyu/nv/ü 键或空格汉字 literal 键的活跃学者。
    let stale_scholars: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT s.id
         FROM scholar_name_keys k
         JOIN scholars s ON s.id = k.scholar_id
         WHERE s.publication_status IN ('published', 'candidate')
           AND (
               (k.name_key NOT LIKE 'literal:%' AND (
                   k.name_key LIKE '%lv%'
                   OR k.name_key LIKE '%lyu%'
                   OR k.name_key LIKE '%nv%'
                   OR k.name_key LIKE '%ü%'
               ))
               OR (
                   k.name_key LIKE 'literal:%'
                   AND (
                       k.name_key ~ ('[' || chr(13312) || '-' || chr(40959) || ']')
                       OR s.name ~ ('[' || chr(13312) || '-' || chr(40959) || '].*[[:space:]].*[' || chr(13312) || '-' || chr(40959) || ']')
                   )
               )
           )
         ORDER BY s.id",
    )
    .fetch_all(pool)
    .await
    .map_err(db)?;

    if apply {
        for chunk in stale_scholars.chunks(512) {
            let mut tx = pool.begin().await.map_err(db)?;
            let delta = indexer::refresh_people_and_collect_delta(&mut tx, chunk)
                .await
                .map_err(db)?;
            tx.commit().await.map_err(db)?;
            summary.name_keys_refreshed += chunk.len();
            if !delta.is_empty() {
                summary.buckets_enqueued += indexer::enqueue_many_pool(pool, &delta, "scholar")
                    .await
                    .map_err(db)?;
            }
        }
    } else {
        summary.name_keys_refreshed = stale_scholars.len();
    }

    // 2B. 重算未归属署名中涉及 lv/lyu/nv/ü 或带空格汉字的 canonical_name_key，并按批在提交后立即唤醒脏桶。
    let mut cursor = 0i64;
    loop {
        let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as(
            "SELECT c.id, c.raw_name, c.canonical_name_key
             FROM contributions c
             WHERE c.id > $1
               AND c.status = 'unresolved'
               AND c.scholar_id IS NULL
               AND (
                   (c.canonical_name_key IS NOT NULL AND c.canonical_name_key NOT LIKE 'literal:%' AND (
                       c.canonical_name_key LIKE '%lv%'
                       OR c.canonical_name_key LIKE '%lyu%'
                       OR c.canonical_name_key LIKE '%nv%'
                       OR c.canonical_name_key LIKE '%ü%'
                   ))
                   OR c.raw_name ~ ('[' || chr(13312) || '-' || chr(40959) || '].*[[:space:]].*[' || chr(13312) || '-' || chr(40959) || ']')
               )
             ORDER BY c.id
             LIMIT 4096",
        )
        .bind(cursor)
        .fetch_all(pool)
        .await
        .map_err(db)?;

        let Some(last) = rows.last() else {
            break;
        };
        cursor = last.0;

        let mut changed_ids = Vec::new();
        let mut changed_keys = Vec::new();
        for (cid, raw_name, old_key) in rows {
            let new_key = name_key::parse_name(&raw_name).canonical_key;
            if old_key.as_deref() != Some(new_key.as_str()) {
                summary.contributions_rekeyed += 1;
                changed_ids.push(cid);
                changed_keys.push(new_key);
            }
        }
        if apply && !changed_ids.is_empty() {
            sqlx::query(
                "UPDATE contributions c
                 SET canonical_name_key = u.k
                 FROM unnest($1::bigint[], $2::text[]) u(id, k)
                 WHERE c.id = u.id
                   AND c.status = 'unresolved'
                   AND c.scholar_id IS NULL
                   AND c.canonical_name_key IS DISTINCT FROM u.k",
            )
            .bind(&changed_ids)
            .bind(&changed_keys)
            .execute(pool)
            .await
            .map_err(db)?;

            let mut batch_buckets = collect_rekeyed_credit_buckets(pool, &changed_ids).await?;
            batch_buckets.sort_unstable();
            batch_buckets.dedup();
            if !batch_buckets.is_empty() {
                summary.buckets_enqueued +=
                    indexer::enqueue_many_pool(pool, &batch_buckets, "contribution")
                        .await
                        .map_err(db)?;
            }
        }
    }

    Ok(summary)
}

/// 扫描 `awaiting_evidence` 微簇案件中因共同作者已确认（如 AI 已归属同专利合作者，且该合作者在候选学者可信合作网中）
/// 而新解锁确定性合著证据的桶并批量重入队。
pub async fn run_requeue_patent_cases(pool: &PgPool, apply: bool) -> Result<RequeuePatentSummary> {
    let matched_rows: Vec<(i64, i64, String)> = sqlx::query_as(
        "WITH cand_cases AS MATERIALIZED (
            SELECT gc.id AS case_id,
                   gc.organization_id,
                   gc.name_key,
                   (sc->>'id')::uuid AS cand_public_id
            FROM governance_cases gc
            CROSS JOIN LATERAL jsonb_array_elements(COALESCE(gc.candidate_payload->'scores', '[]'::jsonb)) sc
            WHERE gc.state = 'awaiting_evidence'
              AND gc.case_kind = 'contribution_micro_cluster'
              AND gc.organization_id IS NOT NULL
              AND gc.name_key <> ''
              AND COALESCE((sc->>'confirmed')::int, 0) = 0
              AND (sc->>'id') IS NOT NULL
        )
        SELECT DISTINCT cc.case_id, cc.organization_id, cc.name_key
        FROM cand_cases cc
        JOIN scholars s
          ON s.public_id = cc.cand_public_id
         AND s.publication_status IN ('published', 'candidate')
        JOIN governance_case_members m
          ON m.case_id = cc.case_id
         AND m.member_kind = 'contribution'
        JOIN contributions cp
          ON cp.id = m.member_id
         AND cp.status = 'unresolved'
         AND cp.scholar_id IS NULL
        JOIN contributions co_p
          ON co_p.achievement_id = cp.achievement_id
         AND co_p.id <> cp.id
         AND co_p.status = 'confirmed'
         AND co_p.scholar_id IS NOT NULL
         AND co_p.scholar_id <> s.id
        WHERE EXISTS (
            SELECT 1
            FROM contributions cs
            JOIN contributions c_other
              ON c_other.achievement_id = cs.achievement_id
             AND c_other.scholar_id = co_p.scholar_id
            WHERE cs.scholar_id = s.id
              AND cs.status = 'confirmed'
              AND cs.decision_source IN ('source', 'human', 'scholar_self')
              AND c_other.status = 'confirmed'
              AND c_other.decision_source IN ('source', 'human', 'scholar_self')
        )
        ORDER BY cc.organization_id, cc.name_key, cc.case_id",
    )
    .fetch_all(pool)
    .await
    .map_err(db)?;

    let mut distinct_cases = HashSet::with_capacity(matched_rows.len());
    let mut bucket_set: BTreeSet<(Option<i64>, String)> = BTreeSet::new();
    for (case_id, org_id, name_key) in matched_rows {
        distinct_cases.insert(case_id);
        bucket_set.insert((Some(org_id), name_key));
    }

    let buckets: Vec<(Option<i64>, String)> = bucket_set.into_iter().collect();
    let sample_buckets: Vec<String> = buckets
        .iter()
        .take(SAMPLE_BUCKETS_CAP)
        .map(|(org, key)| format!("org={} key={key}", org.unwrap_or(0)))
        .collect();

    let buckets_enqueued = if apply && !buckets.is_empty() {
        indexer::enqueue_many_pool(pool, &buckets, "patent_coauthor_requeue")
            .await
            .map_err(db)?
    } else {
        0
    };

    Ok(RequeuePatentSummary {
        apply,
        cases_matched: distinct_cases.len(),
        distinct_buckets: buckets.len(),
        buckets_enqueued,
        sample_buckets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promoted_han_aliases_cleans_bilingual_skips_spaced_and_caps_at_20() {
        let aliases = build_promoted_han_aliases(
            "Xiao-Feng 晓锋 Wang 王",
            &[
                "Xiao-Feng 晓锋 Wang 王".into(),
                "Xiaofeng Wang".into(),
                "王晓锋".into(),
            ],
            "王晓锋",
            &["王曉鋒".into()],
        );
        assert_eq!(aliases, vec!["Xiaofeng Wang", "Xiao-Feng Wang", "王曉鋒"]);

        // 带空格反序同字中文主名提升后不产生脏反序别名
        let spaced = build_promoted_han_aliases("大博 关", &["大博 关".into()], "关大博", &[]);
        assert!(spaced.is_empty());

        // 繁体主名提升为简体后自动保留原繁体进 aliases 且不重复
        let trad = build_promoted_han_aliases(
            "黃琪",
            &["Qi Huang".into()],
            "黄琪",
            &["黃琪".into()],
        );
        assert_eq!(trad, vec!["Qi Huang", "黃琪"]);

        // 已有 20 条历史别名时仍保住原拉丁主名且绝不超出 20 上限
        let full_twenty: Vec<String> = (1..=20).map(|i| format!("Alias {i}")).collect();
        let capped = build_promoted_han_aliases(
            "Xiaojun Huang",
            &full_twenty,
            "黄晓军",
            &["黃曉軍".into()],
        );
        assert_eq!(capped.len(), MAX_ALIASES);
        assert!(capped.contains(&"Xiaojun Huang".to_owned()));
        assert!(!capped.contains(&"黄晓军".to_owned()));
    }

    #[test]
    fn expandable_canonical_latin_rejects_single_and_double_initials_and_han() {
        assert!(is_expandable_canonical_latin("Yong Ban"));
        assert!(is_expandable_canonical_latin("Yong M. Ban"));
        assert!(is_expandable_canonical_latin("Xiao-Feng Wang"));
        assert!(!is_expandable_canonical_latin("Y. Ban"));
        assert!(!is_expandable_canonical_latin("Y. M. Ban"));
        assert!(!is_expandable_canonical_latin("Ban, Y. M."));
        assert!(!is_expandable_canonical_latin("班勇"));
        assert!(!is_expandable_canonical_latin("Yong 勇 Ban 班"));
    }
}
