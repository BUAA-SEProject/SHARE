//! 自动、管理员和学者本人共用同一写入事务。外部请求在进入事务前完成。
use super::{identity_engine::Answer, indexer, name_key, runs};
use crate::scholar_tx::*;
use serde_json::{Value, json};
use share_domain::outbox_events::{PRIORITY_NORMAL, event_type};
use share_storage::PgTx;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(FromRow)]
pub(crate) struct Case {
    pub id: i64,
    pub case_kind: String,
    pub display_label: String,
    pub organization_id: Option<i64>,
    pub name_key: String,
    pub candidate_payload: Value,
}
impl Case {
    fn pair(&self) -> bool {
        self.case_kind == "scholar_pair"
    }
}
pub(super) struct Decision<'a> {
    pub case_id: Option<i64>,
    pub source: &'a str,
    pub actor: Option<i64>,
    pub label: &'a str,
    pub answer: &'a Answer,
}
impl Decision<'_> {
    async fn record(
        &self,
        tx: &mut PgTx<'_>,
        kind: &str,
        summary: Value,
        run: Option<i64>,
    ) -> Result<(i64, Uuid)> {
        let (decision, public) = record_decision(
            tx,
            kind,
            self.source,
            self.actor,
            run,
            &self.answer.reason,
            summary,
            "v5",
        )
        .await?;
        sqlx::query("UPDATE governance_decisions SET case_id=$2,model_name=$3,confidence=$4,prompt_tokens=$5,completion_tokens=$6 WHERE id=$1")
 .bind(decision).bind(self.case_id).bind(&self.answer.model).bind(self.actor.is_none().then_some(self.answer.confidence))
 .bind(self.answer.prompt_tokens).bind(self.answer.completion_tokens).execute(&mut **tx).await.map_err(db)?;
        Ok((decision, public))
    }
}

pub(crate) async fn lock(tx: &mut PgTx<'_>, id: Uuid) -> Result<Case> {
    sqlx::query_as(
        "SELECT * FROM governance_cases WHERE public_id=$1 AND state<>'resolved' FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)?
    .ok_or_else(conflict)
}

#[derive(FromRow)]
struct Credit {
    public_id: Uuid,
    achievement_id: i64,
    version: i64,
    raw_name: String,
    data_scope: String,
    published: bool,
    orcids: Vec<String>,
    occupied: bool,
    excluded: bool,
    blocked: bool,
}
async fn credits(
    tx: &mut PgTx<'_>,
    members: &[(Uuid, i64)],
    target: i64,
    orgs: &[i64],
) -> Result<Vec<Credit>> {
    let rows:Vec<Credit>=sqlx::query_as("SELECT x.public_id,x.raw_name,x.achievement_id,x.version,a.data_scope,a.publication_status='published' published,
       ARRAY(SELECT ev->>'orcid' FROM jsonb_array_elements(x.evidence) ev WHERE ev->>'orcid' IS NOT NULL) orcids,
       EXISTS(SELECT FROM contributions y WHERE y.achievement_id=x.achievement_id AND y.scholar_id=$2 AND y.status='confirmed') occupied,
       EXISTS(SELECT FROM disambiguation_exclusions e WHERE e.primary_scholar_id=$2 AND (e.contribution_id=x.id
         OR (e.pair_kind='contribution_link' AND (e.organization_id=ANY($3) OR e.organization_id IS NULL) AND lower(btrim(e.raw_name))=lower(btrim(x.raw_name))))) excluded,
       EXISTS(SELECT FROM scholar_source_mappings sm WHERE sm.external_author_key=x.source_author_key AND
         (sm.status<>'active' OR sm.scholar_id<>$2) AND (NOT jsonb_path_exists(x.evidence,'$[*].source_record_id') OR EXISTS(
           SELECT FROM source_records r WHERE r.source_id=sm.source_id AND r.achievement_id=x.achievement_id AND
            x.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))))) blocked
       FROM contributions x
       JOIN achievements a ON a.id=x.achievement_id WHERE x.public_id=ANY($1)
       AND a.publication_status IN ('published','pending_review') AND x.status='unresolved' AND x.scholar_id IS NULL
       ORDER BY x.id FOR NO KEY UPDATE OF x,a").bind(members.iter().map(|r|r.0).collect::<Vec<_>>()).bind(target).bind(orgs).fetch_all(&mut **tx).await.map_err(db)?;
    if rows.is_empty()
        || !rows
            .iter()
            .map(|r| (r.public_id, r.version))
            .eq(members.iter().copied())
    {
        return Err(conflict());
    }
    Ok(rows)
}

#[derive(Default, Debug)]
pub(super) struct DeferredIndex {
    pub scholars: Vec<i64>,
    pub works: Vec<i64>,
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct LinkFlags {
    pub allow_polluted_mapping_override: bool,
    pub allow_orcid_name_review: bool,
}

/// 事务内严格复核待归属署名的冲突来源映射确实全部为“已被污染的活跃映射”
/// （目标学者与署名存在 ORCID 冲突，或非同 ORCID 下姓名不兼容）；若含停用/跨范围映射则仍拒绝放行。
async fn polluted_mapping_override_allowed(
    tx: &mut PgTx<'_>,
    credit_public_id: Uuid,
    raw_name: &str,
    credit_orcids: &std::collections::BTreeSet<String>,
    data_scope: &str,
    target_scholar_id: i64,
) -> Result<bool> {
    #[derive(FromRow)]
    struct ConflictMap {
        sm_status: String,
        scholar_scope: String,
        pub_status: String,
        name: String,
        aliases: Vec<String>,
        orcid: Option<String>,
        observed: Vec<String>,
        same_paper_occupied: bool,
    }
    let rows: Vec<ConflictMap> = sqlx::query_as(
        "SELECT sm.status AS sm_status, s.data_scope AS scholar_scope, s.publication_status AS pub_status,
                s.name, s.aliases, s.orcid,
                ARRAY(SELECT DISTINCT c2.evidence->0->>'orcid' FROM contributions c2
                      WHERE c2.scholar_id=s.id AND c2.status='confirmed'
                        AND c2.evidence->0->>'orcid' IS NOT NULL) AS observed,
                EXISTS(SELECT 1 FROM contributions c3
                       WHERE c3.achievement_id=x.achievement_id
                         AND c3.scholar_id=s.id
                         AND c3.status='confirmed') AS same_paper_occupied
         FROM contributions x
         JOIN scholar_source_mappings sm ON sm.external_author_key=x.source_author_key
         JOIN scholars s ON s.id=sm.scholar_id
         WHERE x.public_id=$1
           AND (sm.status<>'active' OR sm.scholar_id<>$2)
           AND (NOT jsonb_path_exists(x.evidence,'$[*].source_record_id') OR EXISTS(
             SELECT FROM source_records r
             WHERE r.source_id=sm.source_id AND r.achievement_id=x.achievement_id
               AND x.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))))",
    )
    .bind(credit_public_id)
    .bind(target_scholar_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    if rows.is_empty() {
        return Ok(true);
    }
    for row in rows {
        if row.sm_status != "active"
            || row.scholar_scope != data_scope
            || !matches!(row.pub_status.as_str(), "published" | "candidate")
        {
            return Ok(false);
        }
        let auth_orcid = row
            .orcid
            .as_deref()
            .and_then(crate::paper::normalize_orcid);
        let s_orcids: std::collections::BTreeSet<String> = row
            .orcid
            .iter()
            .chain(&row.observed)
            .filter_map(|v| crate::paper::normalize_orcid(v))
            .collect();
        let same_auth_orcid = if credit_orcids.len() == 1 {
            let co = credit_orcids.iter().next().unwrap().as_str();
            match auth_orcid.as_deref() {
                Some(mo) => co == mo,
                None => s_orcids.len() == 1 && s_orcids.contains(co),
            }
        } else {
            false
        };
        let orcid_conflict =
            !credit_orcids.is_empty() && !s_orcids.is_empty() && !credit_orcids.is_subset(&s_orcids);
        let name_conflict =
            !name_key::scholar_credit_name_compatible(&row.name, &row.aliases, raw_name);
        if !(orcid_conflict || (name_conflict && (!same_auth_orcid || row.same_paper_occupied))) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
async fn link(
    tx: &mut PgTx<'_>,
    decision: i64,
    run: Option<i64>,
    source: &str,
    (key, target, cur_name): (i64, Uuid, &str),
    rows: &[Credit],
    reviews: &[Uuid],
    flags: LinkFlags,
    defer: Option<&mut DeferredIndex>,
) -> Result<()> {
    let ids: Vec<_> = rows.iter().map(|c| c.public_id).collect();
    record_effect(tx, decision, "scholar", "link", &[target]).await?;
    record_effect(tx, decision, "contribution", "link", &ids).await?;
    record_effect(tx, decision, "review_case", "resolve", reviews).await?;
    let origin = if source == "rule" { "ai" } else { source };
    let works:Vec<i64>=sqlx::query_scalar("UPDATE contributions c SET status='confirmed',scholar_id=s.id,
        decision_source=$3,version=c.version+1,updated_at=now() FROM scholars s WHERE s.public_id=$1 AND c.public_id=ANY($2)
        AND c.status='unresolved' AND c.scholar_id IS NULL RETURNING c.achievement_id")
        .bind(target).bind(&ids).bind(origin).fetch_all(&mut **tx).await.map_err(db)?;
    if works.len() != ids.len() {
        return Err(conflict());
    }
    sqlx::query("UPDATE review_cases SET status='resolved',decision='link',reason=(SELECT rationale FROM governance_decisions WHERE id=$2),version=version+1,resolved_at=now(),
        ai_run_id=$3,resolved_by_kind=CASE WHEN $3::bigint IS NULL THEN 'human' ELSE 'system_ai' END,
        reviewer_account_id=(SELECT actor_account_id FROM governance_decisions WHERE id=$2)
        WHERE public_id=ANY($1)").bind(reviews).bind(decision).bind(run).execute(&mut **tx).await.map_err(db)?;
    let han = if flags.allow_orcid_name_review {
        None
    } else {
        rows.iter()
            .find_map(|r| name_key::extracted_han_name_for_latin(&r.raw_name, cur_name))
    };
    let alias_hint = if flags.allow_orcid_name_review {
        ""
    } else {
        han.as_deref().unwrap_or(&rows[0].raw_name)
    };
    update_linked_scholars(
        tx,
        &[target],
        Some(target),
        rows.iter().any(|r| r.published),
        alias_hint,
    )
    .await?;
    if let Some(han) = han {
        maybe_promote_han_name(tx, key, &han).await?;
    }
    finish_effects(tx, decision).await?;
    let changed:Vec<Uuid>=sqlx::query_scalar("UPDATE achievements SET version=version+1 WHERE id=ANY($1) RETURNING public_id")
        .bind(&works).fetch_all(&mut **tx).await.map_err(db)?;
    let change = identity_change(&[], &[target], &changed);
    emit_change(
        tx,
        Target::Scholar,
        target,
        PRIORITY_NORMAL,
        false,
        Some(&change),
    )
    .await?;
    for id in changed {
        emit_change(
            tx,
            Target::Achievement,
            id,
            PRIORITY_NORMAL,
            false,
            Some(&change),
        )
        .await?;
    }
    if let Some(d) = defer {
        d.scholars.push(key);
        d.works.extend(&works);
    } else {
        indexer::wake_linked_work(tx, key, &works)
            .await
            .map_err(db)?;
    }
    Ok(())
}

fn already_simplified(name: &str) -> bool {
    name_key::pure_han_name(name).is_some_and(|h| name_key::to_simplified_han(&h) == name)
}

/// 已绑定或存在争议的学者保留原主名。
async fn maybe_promote_han_name(tx: &mut PgTx<'_>, scholar_id: i64, han: &str) -> Result<()> {
    let (cur_name, cur_aliases, bound, disputed): (String, Vec<String>, bool, bool) =
        sqlx::query_as(
            "SELECT name, aliases,
             EXISTS(SELECT FROM ownership_bindings WHERE scholar_id=s.id AND status='active'),
             EXISTS(SELECT FROM ownership_disputes WHERE scholar_id=s.id AND status='open')
             FROM scholars s WHERE s.id=$1",
        )
        .bind(scholar_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
    if bound || disputed || already_simplified(&cur_name) {
        return Ok(());
    }
    let confirmed_names: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT raw_name FROM contributions WHERE scholar_id=$1 AND status='confirmed'",
    )
    .bind(scholar_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    let names = confirmed_names
        .iter()
        .chain(&cur_aliases)
        .chain([&cur_name]);
    let Some((simplified, variants)) =
        name_key::unique_han_name(&cur_name, names.map(String::as_str))
    else {
        return Ok(());
    };
    if simplified != name_key::to_simplified_han(han) {
        return Ok(());
    }
    let old_trimmed = cur_name.trim();
    let old =
        name_key::clean_latin_from_bilingual(old_trimmed).unwrap_or_else(|| old_trimmed.to_owned());
    let mut seen = std::collections::HashSet::from([normalize_name(&simplified)]);
    let next_aliases: Vec<_> = cur_aliases
        .into_iter()
        .chain([old])
        .chain(variants)
        .filter(|a| !a.is_empty() && seen.insert(normalize_name(a)))
        .collect();
    if next_aliases.len() > 20 {
        return Ok(());
    }
    sqlx::query(
        "UPDATE scholars SET name=$2,normalized_name=$3,aliases=$4,updated_at=now() WHERE id=$1",
    )
    .bind(scholar_id)
    .bind(&simplified)
    .bind(normalize_name(&simplified))
    .bind(&next_aliases)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    Ok(())
}

async fn exclude(
    tx: &mut PgTx<'_>,
    case: &Case,
    decision: i64,
    targets: &[i64],
    actor: i64,
    reason: &str,
) -> Result<()> {
    let inserted = sqlx::query("WITH inserted AS (
      INSERT INTO disambiguation_exclusions(pair_kind,primary_scholar_id,secondary_scholar_id,contribution_id,reason,decided_by,source_kind)
      SELECT CASE WHEN $3 THEN 'scholar_pair' ELSE 'contribution_target' END,t,
        CASE WHEN $3 THEN m.member_id END,CASE WHEN NOT $3 THEN m.member_id END,$4,$5,
        'human'
        FROM governance_case_members m CROSS JOIN unnest($2::bigint[]) t WHERE m.case_id=$1 AND (NOT $3 OR m.member_id<>t)
        ON CONFLICT DO NOTHING RETURNING *)
      INSERT INTO governance_decision_effects(decision_id,target_kind,target_id,action,after_snapshot)
      SELECT $6,'exclusion',id,'exclude',to_jsonb(i) FROM inserted i")
        .bind(case.id).bind(targets).bind(case.pair()).bind(reason).bind(actor).bind(decision).execute(&mut **tx).await.map_err(db)?;
    if case.pair() && inserted.rows_affected() != 1 {
        return Err(conflict());
    }
    Ok(())
}

async fn people(tx: &mut PgTx<'_>, ids: &[Uuid]) -> Result<Vec<Value>> {
    let rows:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(s)||jsonb_build_object(
 'observed',ARRAY(SELECT DISTINCT evidence->0->>'orcid' FROM contributions WHERE scholar_id=s.id AND status='confirmed' AND evidence->0->>'orcid' IS NOT NULL),
 'bound',EXISTS(SELECT FROM ownership_bindings WHERE scholar_id=s.id AND status='active'))
 FROM scholars s WHERE s.public_id=ANY($1) AND publication_status IN ('published','candidate') ORDER BY s.id FOR NO KEY UPDATE")
 .bind(ids).fetch_all(&mut **tx).await.map_err(db)?;
    if rows.len() != ids.len()
        || rows.is_empty()
        || rows
            .iter()
            .any(|r| r["data_scope"] != rows[0]["data_scope"])
    {
        return Err(conflict());
    }
    Ok(rows)
}
fn orcids(rows: &[Value]) -> std::collections::BTreeSet<String> {
    rows.iter()
        .flat_map(|s| {
            s["observed"]
                .as_array()
                .into_iter()
                .flatten()
                .chain([&s["orcid"]])
        })
        .filter_map(|v| crate::paper::normalize_orcid(v.as_str()?))
        .collect()
}
async fn resolve_related(tx: &mut PgTx<'_>, decision: i64, kind: &str, ids: &[Uuid]) -> Result<()> {
    sqlx::query("UPDATE governance_cases SET state='resolved',waiting_reason=NULL,last_decision_id=$1,updated_at=now()
 WHERE state<>'resolved' AND id IN (SELECT case_id FROM governance_case_members WHERE member_kind=$2 AND member_public_id=ANY($3))")
 .bind(decision).bind(kind).bind(ids).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct RunDelta {
    pub decisions: i32,
    pub linked: i32,
    pub merged: i32,
    pub resolved: i32,
}
impl RunDelta {
    pub fn add(&mut self, other: Self) {
        self.decisions += other.decisions;
        self.linked += other.linked;
        self.merged += other.merged;
        self.resolved += other.resolved;
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct MergeFlags {
    pub allow_overlap: bool,
    pub allow_multi_orcid: bool,
    pub allow_orcid_review: bool,
}

pub(super) async fn apply_merge_tx(
    tx: &mut PgTx<'_>,
    d: &Decision<'_>,
    target: Uuid,
    other: Uuid,
) -> Result<Uuid> {
    Ok(
        apply_merge_tx_with_run(tx, d, target, other, None, MergeFlags::default())
            .await?
            .0,
    )
}

pub(super) async fn apply_merge_tx_with_run(
    tx: &mut PgTx<'_>,
    d: &Decision<'_>,
    target: Uuid,
    other: Uuid,
    run_id: Option<i64>,
    flags: MergeFlags,
) -> Result<(Uuid, RunDelta)> {
    apply_merge_tx_inner(tx, d, target, other, run_id, flags, None).await
}

pub(super) async fn apply_merge_tx_deferred(
    tx: &mut PgTx<'_>,
    d: &Decision<'_>,
    target: Uuid,
    other: Uuid,
    run_id: Option<i64>,
    flags: MergeFlags,
    defer: &mut DeferredIndex,
) -> Result<(Uuid, RunDelta)> {
    apply_merge_tx_inner(tx, d, target, other, run_id, flags, Some(defer)).await
}

async fn apply_merge_tx_inner(
    tx: &mut PgTx<'_>,
    d: &Decision<'_>,
    target: Uuid,
    other: Uuid,
    run_id: Option<i64>,
    flags: MergeFlags,
    defer: Option<&mut DeferredIndex>,
) -> Result<(Uuid, RunDelta)> {
    let mut rows = people(tx, &[target, other]).await?;
    let survivor = rows
        .iter()
        .position(|r| r["public_id"] == json!(target))
        .ok_or_else(conflict)?;
    let mut kept = rows[survivor].clone();
    let key = kept["id"].as_i64().ok_or_else(conflict)?;
    let keys: Vec<_> = rows.iter().map(|r| r["id"].as_i64().unwrap()).collect();
    check_ownership(tx, &keys, key).await?;
    let ids = orcids(&rows);
    if d.actor.is_none() {
        let excluded_pair: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM disambiguation_exclusions WHERE pair_kind IN ('scholar_pair','scholar_merge')
             AND primary_scholar_id=ANY($1) AND secondary_scholar_id=ANY($1))",
        )
        .bind(&keys)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
        let overlap_blocked: bool = if flags.allow_overlap {
            // 允许同 ORCID 经复核折叠同角色重复署名，但若同一成果上角色不同仍阻止自动合并。
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM contributions WHERE scholar_id=ANY($1) AND status='confirmed'
                 GROUP BY achievement_id HAVING count(DISTINCT scholar_id)>1 AND count(DISTINCT role_code)>1)",
            )
            .bind(&keys)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?
        } else {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM contributions WHERE scholar_id=ANY($1) AND status='confirmed'
                 GROUP BY achievement_id HAVING count(DISTINCT scholar_id)>1)",
            )
            .bind(&keys)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?
        };
        let row_aliases = |row: &Value| -> Vec<String> {
            row["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        let (n0, a0) = (rows[0]["name"].as_str().unwrap(), row_aliases(&rows[0]));
        let (n1, a1) = (rows[1]["name"].as_str().unwrap(), row_aliases(&rows[1]));
        let ordered0 = name_key::resolve_spaced_han(n0, n1);
        let ordered1 = name_key::resolve_spaced_han(n1, n0);
        let n0 = ordered0.as_deref().unwrap_or(n0);
        let n1 = ordered1.as_deref().unwrap_or(n1);
        let han_conflict = std::iter::once(n0)
            .chain(a0.iter().map(String::as_str))
            .any(|x| {
                std::iter::once(n1)
                    .chain(a1.iter().map(String::as_str))
                    .any(|y| name_key::names_hard_conflict(x, y))
            });
        let name_blocked = if han_conflict {
            true
        } else if flags.allow_orcid_review && ids.len() == 1 && d.source == "ai" {
            !name_key::names_orcid_review_worthy(n0, n1)
                || !name_key::effective_full_names_review_worthy(n0, &a0, n1, &a1)
        } else {
            !name_key::scholars_name_compatible(n0, &a0, n1, &a1)
        };
        if excluded_pair
            || overlap_blocked
            || (!flags.allow_multi_orcid && ids.len() > 1)
            || aliases(kept["name"].as_str().unwrap(), &rows).len() > 20
            || name_blocked
        {
            return Err(conflict());
        }
    }
    if ids.len() == 1
        && let Some(id) = ids.first()
        && (rows.iter().any(|s| !s["orcid"].is_null())
            || rows
                .iter()
                .all(|s| !orcids(std::slice::from_ref(s)).is_empty()))
    {
        let free:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM scholars WHERE data_scope=$1 AND orcid=$2 AND NOT(id=ANY($3)))")
 .bind(kept["data_scope"].as_str()).bind(id).bind(&keys).fetch_one(&mut **tx).await.map_err(db)?;
        if free {
            kept["orcid"] = json!(id)
        }
    }
    let (run, delta) = if d.actor.is_none() {
        if let Some(id) = run_id {
            (
                Some(id),
                RunDelta {
                    decisions: 1,
                    linked: 0,
                    merged: 1,
                    resolved: 0,
                },
            )
        } else {
            (Some(runs::progress(tx, 0, 1, 0).await?), RunDelta::default())
        }
    } else {
        (None, RunDelta::default())
    };
    if kept["bound"] != true
        && let Some(cur_name) = kept["name"].as_str()
        && !already_simplified(cur_name)
    {
        let confirmed_names: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT raw_name FROM contributions WHERE scholar_id=ANY($1) AND status='confirmed'",
        )
        .bind(&keys)
        .fetch_all(&mut **tx)
        .await
        .map_err(db)?;
        let names = rows.iter().flat_map(|row| {
            row["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .chain([&row["name"]])
                .filter_map(Value::as_str)
        });
        let names = names.chain(confirmed_names.iter().map(String::as_str));
        if let Some((han, variants)) = name_key::unique_han_name(cur_name, names) {
            // merge_people 从这两份档案汇总别名，撤销快照仍从数据库读取。
            for row in &mut rows {
                if let Some(latin) = row["name"]
                    .as_str()
                    .and_then(name_key::clean_latin_from_bilingual)
                {
                    row["name"] = json!(latin);
                }
            }
            rows[survivor]["aliases"]
                .as_array_mut()
                .ok_or_else(conflict)?
                .extend(variants.into_iter().map(Value::String));
            if aliases(&han, &rows).len() > 20 {
                return Err(conflict());
            }
            kept["name"] = json!(han);
        }
    }
    let summary = json!({"survivor_id":target,"absorbed_ids":[other],"name":kept["name"],"display_label":d.label});
    let (decision, public) = d.record(tx, "merge_scholar", summary, run).await?;
    let change = merge_people(tx, &mut kept, key, &keys, &rows, decision).await?;
    publish_change(
        tx,
        Target::Scholar,
        target,
        kept["version"].as_i64().unwrap() + 1,
        event_type::SCHOLAR_MERGED,
        PRIORITY_NORMAL,
        change,
    )
    .await?;
    resolve_related(tx, decision, "scholar", &[other]).await?;
    if let Some(d) = defer {
        d.scholars.extend(&keys);
    } else {
        indexer::changed_people(tx, &keys).await.map_err(db)?;
    }
    Ok((public, delta))
}

pub(super) async fn apply_link_tx(
    tx: &mut PgTx<'_>,
    d: &Decision<'_>,
    target: Uuid,
    members: &[(Uuid, i64)],
    orgs: &[i64],
) -> Result<Uuid> {
    Ok(
        apply_link_tx_with_run(tx, d, target, members, orgs, None, LinkFlags::default())
            .await?
            .0,
    )
}

pub(super) async fn apply_link_tx_with_run(
    tx: &mut PgTx<'_>,
    d: &Decision<'_>,
    target: Uuid,
    members: &[(Uuid, i64)],
    orgs: &[i64],
    run_id: Option<i64>,
    flags: LinkFlags,
) -> Result<(Uuid, RunDelta)> {
    apply_link_tx_inner(tx, d, target, members, orgs, run_id, flags, None).await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_link_tx_deferred(
    tx: &mut PgTx<'_>,
    d: &Decision<'_>,
    target: Uuid,
    members: &[(Uuid, i64)],
    orgs: &[i64],
    run_id: Option<i64>,
    flags: LinkFlags,
    defer: &mut DeferredIndex,
) -> Result<(Uuid, RunDelta)> {
    apply_link_tx_inner(tx, d, target, members, orgs, run_id, flags, Some(defer)).await
}

#[allow(clippy::too_many_arguments)]
async fn apply_link_tx_inner(
    tx: &mut PgTx<'_>,
    d: &Decision<'_>,
    target: Uuid,
    members: &[(Uuid, i64)],
    orgs: &[i64],
    run_id: Option<i64>,
    flags: LinkFlags,
    defer: Option<&mut DeferredIndex>,
) -> Result<(Uuid, RunDelta)> {
    let people = people(tx, &[target]).await?;
    let kept = &people[0];
    let key = kept["id"].as_i64().unwrap();
    if d.actor.is_none() {
        check_ownership(tx, &[key], key).await?;
        if kept["bound"] == true {
            return Err(conflict());
        }
    }
    let rows = credits(tx, members, key, orgs).await?;
    let scholar_orcids = orcids(&people);
    let credit_orcids: std::collections::BTreeSet<String> = rows
        .iter()
        .flat_map(|r| &r.orcids)
        .filter_map(|s| crate::paper::normalize_orcid(s))
        .collect();
    // 经多 ORCID 合并核准的学者可能已持有多个历史观测 ORCID；仅当待归属署名自身含多个 ORCID
    // 或引入与学者已有集合冲突的新 ORCID 时才拦阻，避免误杀无 ORCID 署名。
    let orcid_conflict = credit_orcids.len() > 1
        || (!scholar_orcids.is_empty() && !credit_orcids.is_subset(&scholar_orcids));
    let kept_name = kept["name"].as_str().unwrap();
    let kept_aliases: Vec<String> = kept["aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let kept_auth_orcid = kept["orcid"]
        .as_str()
        .and_then(crate::paper::normalize_orcid);
    let same_auth_orcid = if credit_orcids.len() == 1 {
        let co = credit_orcids.iter().next().unwrap().as_str();
        match kept_auth_orcid.as_deref() {
            Some(mo) => co == mo,
            None => scholar_orcids.len() == 1 && scholar_orcids.contains(co),
        }
    } else {
        false
    };
    let same_orcid_ai_ok = flags.allow_orcid_name_review && d.source == "ai" && same_auth_orcid;
    let mut seen = std::collections::HashSet::new();
    if orcid_conflict {
        return Err(conflict());
    }
    for r in &rows {
        if kept["data_scope"] != r.data_scope
            || r.excluded
            || r.occupied
            || !seen.insert(r.achievement_id)
        {
            return Err(conflict());
        }
        if d.source != "human" {
            if r.blocked {
                let r_orcids: std::collections::BTreeSet<String> = r
                    .orcids
                    .iter()
                    .filter_map(|s| crate::paper::normalize_orcid(s))
                    .collect();
                let override_ok = flags.allow_polluted_mapping_override
                    && polluted_mapping_override_allowed(
                        tx,
                        r.public_id,
                        &r.raw_name,
                        &r_orcids,
                        &r.data_scope,
                        key,
                    )
                    .await?;
                if !override_ok {
                    return Err(conflict());
                }
            }
            let ordered = name_key::resolve_spaced_han(&r.raw_name, kept_name);
            let credit_name = ordered.as_deref().unwrap_or(&r.raw_name);
            if !name_key::scholar_credit_name_compatible(kept_name, &kept_aliases, credit_name) {
                let han_conflict = std::iter::once(kept_name)
                    .chain(kept_aliases.iter().map(String::as_str))
                    .any(|n| name_key::names_hard_conflict(n, credit_name));
                if !(same_orcid_ai_ok && !han_conflict) {
                    return Err(conflict());
                }
            }
        }
    }
    let member_ids: Vec<_> = rows.iter().map(|r| r.public_id).collect();
    let reviews:Vec<Uuid>=sqlx::query_scalar("SELECT public_id FROM review_cases WHERE status='open' AND severity IN ('S1','S2')
 AND case_type='identity_unknown' AND submitter_account_id IS NULL AND target_type='contribution' AND target_public_id=ANY($1) FOR UPDATE")
 .bind(&member_ids).fetch_all(&mut **tx).await.map_err(db)?;
    let (run, delta) = if d.actor.is_none() {
        if let Some(id) = run_id {
            (
                Some(id),
                RunDelta {
                    decisions: 1,
                    linked: rows.len() as i32,
                    merged: 0,
                    resolved: reviews.len() as i32,
                },
            )
        } else {
            (
                Some(runs::progress(tx, rows.len() as i32, 0, reviews.len() as i32).await?),
                RunDelta::default(),
            )
        }
    } else {
        (None, RunDelta::default())
    };
    let summary = json!({"scholar_id":target,"name":kept["name"],"contribution_ids":member_ids,"display_label":d.label});
    let (decision, public) = d.record(tx, "link_contributions", summary, run).await?;
    link(
        tx,
        decision,
        run,
        d.source,
        (key, target, kept_name),
        &rows,
        &reviews,
        flags,
        defer,
    )
    .await?;
    resolve_related(tx, decision, "contribution", &member_ids).await?;
    Ok((public, delta))
}

pub(crate) async fn decide_case_tx(
    tx: &mut PgTx<'_>,
    c: &Case,
    action: &str,
    source: &str,
    actor: i64,
    target: Option<Uuid>,
    reason: &str,
) -> Result<Value> {
    if action == "defer" {
        sqlx::query("UPDATE governance_cases SET state=CASE WHEN case_kind='scholar_pair' THEN 'needs_human_review' ELSE 'awaiting_evidence' END,
 candidate_payload=jsonb_set(candidate_payload,'{defer_reason}',to_jsonb($2::text)),updated_at=now() WHERE id=$1")
 .bind(c.id).bind(reason).execute(&mut **tx).await.map_err(db)?;
        return Ok(json!({"state":if c.pair(){"needs_human_review"}else{"awaiting_evidence"}}));
    }
    let ids: Vec<Uuid> =
        serde_json::from_value(c.candidate_payload["ids"].clone()).map_err(|_| conflict())?;
    let members: Vec<(Uuid, i64)> =
        serde_json::from_value(c.candidate_payload["members"].clone()).map_err(|_| conflict())?;
    let orgs: Vec<i64> =
        serde_json::from_value(c.candidate_payload["orgs"].clone()).map_err(|_| conflict())?;
    let answer = Answer {
        reason: reason.into(),
        ..Default::default()
    };
    let d = Decision {
        case_id: Some(c.id),
        source,
        actor: Some(actor),
        label: &c.display_label,
        answer: &answer,
    };
    let mut linked = 0;
    let mut state = "resolved";
    let public = match action {
        "merge" if c.pair() && ids.len() == 2 => {
            let kept = target.unwrap_or(ids[0]);
            if !ids.contains(&kept) {
                return Err(conflict());
            }
            apply_merge_tx(tx, &d, kept, ids[usize::from(kept == ids[0])]).await?
        }
        "link" if !c.pair() => {
            let kept = target.ok_or_else(|| invalid("请指定学者"))?;
            if source == "scholar_self" && !ids.contains(&kept) {
                return Err(conflict());
            }
            linked = members.len();
            apply_link_tx(tx, &d, kept, &members, &orgs).await?
        }
        "keep_separate" | "reject" => {
            let selected = if c.pair() {
                &ids[..1]
            } else if let Some(ref id) = target {
                std::slice::from_ref(id)
            } else {
                &ids[..]
            };
            let keys: Vec<i64> = if selected.is_empty() && !c.pair() {
                vec![]
            } else {
                let rows = people(tx, selected).await?;
                let keys: Vec<_> = rows.iter().map(|r| r["id"].as_i64().unwrap()).collect();
                if !c.pair() {
                    credits(tx, &members, keys[0], &orgs).await?;
                }
                keys
            };
            let (decision, public) = d
                .record(
                    tx,
                    if action == "reject" {
                        "exclude"
                    } else {
                        "keep_separate"
                    },
                    json!({"display_label":d.label,"scholar_id":target}),
                    None,
                )
                .await?;
            if !keys.is_empty() {
                exclude(tx, c, decision, &keys, actor, reason).await?;
            }
            if !c.pair() && target.is_some() {
                state = "awaiting_evidence";
                indexer::enqueue_dirty_bucket(tx, c.organization_id, &c.name_key, "reject")
                    .await
                    .map_err(db)?
            }
            sqlx::query("UPDATE governance_cases SET state=$2,last_decision_id=$3,updated_at=now() WHERE id=$1").bind(c.id).bind(state).bind(decision).execute(&mut **tx).await.map_err(db)?;
            public
        }
        _ => return Err(invalid("操作与案件类型不符")),
    };
    Ok(json!({"state":state,"decision_id":public,"linked":linked}))
}
