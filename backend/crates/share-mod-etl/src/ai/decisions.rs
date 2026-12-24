//! 自动、管理员和学者本人共用同一写入事务。外部请求在进入事务前完成。
use super::{
    engine::{Case, Verdict},
    indexer, runs,
};
use crate::scholar_tx::*;
use serde_json::{Value, json};
use share_domain::outbox_events::{PRIORITY_NORMAL, PRIORITY_VISIBILITY_TIGHTEN, event_type};
use share_storage::PgTx;
use sqlx::FromRow;
use uuid::Uuid;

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

pub(crate) async fn wait(tx: &mut PgTx<'_>, id: i64, review: bool, reason: &str) -> Result<Value> {
    let state = if review {
        "needs_human_review"
    } else {
        "awaiting_evidence"
    };
    sqlx::query("UPDATE governance_cases SET state=$2,waiting_reason=left($3,64),lease_owner=NULL,lease_until=NULL,
       last_error=NULL,updated_at=now() WHERE id=$1").bind(id).bind(state).bind(reason).execute(&mut **tx).await.map_err(db)?;
    Ok(json!({"state":state,"waiting_reason":reason}))
}

#[derive(FromRow)]
struct Credit {
    public_id: Uuid,
    achievement_id: i64,
    version: i64,
    mapped: bool,
    data_scope: String,
    published: bool,
    orcids: Vec<String>,
    occupied: bool,
    excluded: bool,
    blocked: bool,
}
async fn credits(tx: &mut PgTx<'_>, c: &Case, target: i64) -> Result<Vec<Credit>> {
    let rows:Vec<Credit>=sqlx::query_as("SELECT x.public_id,x.achievement_id,x.version,a.data_scope,a.publication_status='published' published,
       ARRAY(SELECT ev->>'orcid' FROM jsonb_array_elements(x.evidence) ev WHERE ev->>'orcid' IS NOT NULL) orcids,
       EXISTS(SELECT FROM contributions y WHERE y.achievement_id=x.achievement_id AND y.scholar_id=$2 AND y.status='confirmed') occupied,
       EXISTS(SELECT FROM disambiguation_exclusions e WHERE e.primary_scholar_id=$2 AND (e.contribution_id=x.id
         OR (e.pair_kind='contribution_link' AND e.organization_id=$3 AND lower(btrim(e.raw_name))=lower(btrim(x.raw_name))))) excluded,
       (EXISTS(SELECT FROM jsonb_array_elements(x.evidence) ev JOIN scholars s ON s.orcid=ev->>'orcid'
          WHERE s.id=$2 AND ev->>'orcid_verified'='true') OR
        EXISTS(SELECT FROM scholar_source_mappings sm WHERE sm.external_author_key=x.source_author_key
          AND sm.status='active' AND sm.scholar_id=$2 AND (NOT jsonb_path_exists(x.evidence,'$[*].source_record_id') OR EXISTS(
            SELECT FROM source_records r WHERE r.source_id=sm.source_id AND r.achievement_id=x.achievement_id AND
              x.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id)))))) mapped,
       EXISTS(SELECT FROM scholar_source_mappings sm WHERE sm.external_author_key=x.source_author_key AND
         (sm.status<>'active' OR sm.scholar_id<>$2) AND (NOT jsonb_path_exists(x.evidence,'$[*].source_record_id') OR EXISTS(
           SELECT FROM source_records r WHERE r.source_id=sm.source_id AND r.achievement_id=x.achievement_id AND
            x.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))))) blocked
       FROM governance_case_members m JOIN contributions x ON x.id=m.member_id AND x.public_id=m.member_public_id
       JOIN achievements a ON a.id=x.achievement_id WHERE m.case_id=$1 AND m.member_kind='contribution'
       AND a.publication_status IN ('published','pending_review') AND x.status='unresolved' AND x.scholar_id IS NULL
       ORDER BY x.id FOR UPDATE OF x,a").bind(c.id).bind(target).bind(c.organization_id).fetch_all(&mut **tx).await.map_err(db)?;
    if rows.is_empty()
        || c.candidate_payload["members"]
            != json!(
                rows.iter()
                    .map(|r| (r.public_id, r.version))
                    .collect::<Vec<_>>()
            )
    {
        return Err(conflict());
    }
    Ok(rows)
}

async fn link(
    tx: &mut PgTx<'_>,
    decision: i64,
    run: Option<i64>,
    source: &str,
    (key, target): (i64, Uuid),
    rows: &[Credit],
    reviews: &[Uuid],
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
    update_linked_scholars(
        tx,
        &[target],
        Some(target),
        rows.iter().any(|r| r.published),
        "",
    )
    .await?;
    finish_effects(tx, decision).await?;
    let changed:Vec<Uuid>=sqlx::query_scalar("UPDATE achievements SET version=version+1,updated_at=now() WHERE id=ANY($1) RETURNING public_id")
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
    let refreshed = indexer::wake_works(tx, &works).await.map_err(db)?;
    if !refreshed.contains(&key) {
        indexer::changed_people(tx, &[key]).await.map_err(db)?;
    }
    Ok(())
}

async fn exclude(
    tx: &mut PgTx<'_>,
    case: &Case,
    decision: i64,
    targets: &[i64],
    actor: Option<i64>,
    reason: &str,
) -> Result<()> {
    let inserted = sqlx::query("WITH inserted AS (
      INSERT INTO disambiguation_exclusions(pair_kind,primary_scholar_id,secondary_scholar_id,contribution_id,reason,decided_by,source_kind)
      SELECT CASE WHEN $3 THEN 'scholar_pair' ELSE 'contribution_target' END,t,
        CASE WHEN $3 THEN m.member_id END,CASE WHEN NOT $3 THEN m.member_id END,$4,$5,
        CASE WHEN $5::bigint IS NULL THEN 'system_ai' ELSE 'human' END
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

pub(super) fn high_output_without_overlap(v: &Verdict, people: &[Value]) -> bool {
    v.overlap == 0
        && people
            .iter()
            .any(|p| p["works"].as_i64().is_some_and(|n| n >= 20))
}

pub(crate) async fn decide(
    tx: &mut PgTx<'_>,
    c: &Case,
    action: &str,
    source: &str,
    actor: Option<i64>,
    v: &Verdict,
) -> Result<Value> {
    if action == "defer" {
        sqlx::query("UPDATE governance_cases SET candidate_payload=jsonb_set(candidate_payload,'{defer_reason}',$2) WHERE id=$1")
           .bind(c.id).bind(json!(v.reason)).execute(&mut **tx).await.map_err(db)?;
        return wait(tx, c.id, false, "deferred").await;
    }
    let pair = c.pair();
    let automatic = actor.is_none();
    let excluding = matches!(action, "keep_separate" | "reject");
    let kind = match action {
        "link" if !pair => "link_contributions",
        "merge" if pair => "merge_scholar",
        "keep_separate" => "keep_separate",
        "reject" if !pair => "exclude",
        _ => return Err(invalid("操作与案件类型不符")),
    };
    let candidates = c.ids()?;
    let target = v
        .target
        .or_else(|| {
            (excluding || pair)
                .then(|| candidates.first().copied())
                .flatten()
        })
        .ok_or_else(|| invalid("请指定学者"))?;
    if (pair || automatic) && !candidates.contains(&target) {
        return Err(conflict());
    }
    let selected = if pair || excluding && v.target.is_none() {
        candidates.clone()
    } else {
        vec![target]
    };
    let people:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(s)||jsonb_build_object(
        'works',(SELECT count(DISTINCT achievement_id) FROM contributions WHERE scholar_id=s.id AND status='confirmed'),
        'protected',EXISTS(SELECT FROM ownership_bindings WHERE scholar_id=s.id AND status='active')
         OR EXISTS(SELECT FROM claim_applications WHERE scholar_id=s.id AND claim_status IN ('submitted','verifying','needs_supplement','pending_review'))
         OR EXISTS(SELECT FROM ownership_disputes WHERE scholar_id=s.id AND status='open'))
        FROM scholars s WHERE s.public_id=ANY($1) AND s.publication_status IN ('candidate','published') ORDER BY s.id FOR UPDATE")
        .bind(&selected).fetch_all(&mut **tx).await.map_err(db)?;
    if people.len() != selected.len() || pair && people.len() != 2 {
        return Err(conflict());
    }
    let mut kept = people
        .iter()
        .find(|p| p["public_id"] == json!(target))
        .cloned()
        .ok_or_else(conflict)?;
    let key = kept["id"].as_i64().ok_or_else(conflict)?;
    let keys = people
        .iter()
        .map(|p| p["id"].as_i64().ok_or_else(conflict))
        .collect::<Result<Vec<_>>>()?;
    for p in &people {
        if p["data_scope"] != kept["data_scope"] {
            return Err(conflict());
        }
        if automatic
            && pair
            && let Some(i) = candidates.iter().position(|id| json!(id) == p["public_id"])
            && c.candidate_payload["versions"][i][0] != p["version"]
        {
            return Err(conflict());
        }
    }
    let rows = if pair {
        vec![]
    } else {
        credits(tx, c, key).await?
    };
    if rows
        .iter()
        .any(|r| kept["data_scope"] != r.data_scope || r.excluded)
    {
        return Err(conflict());
    }
    if automatic && c.candidate_payload["hard"] == true && rows.iter().any(|r| !r.mapped) {
        return Err(conflict());
    }
    if !excluding {
        if source == "scholar_self"
            && c.candidate_payload["hard"] == true
            && !candidates.contains(&target)
        {
            return Err(conflict());
        }
        let mut orcids: std::collections::HashSet<_> =
            people.iter().filter_map(|p| p["orcid"].as_str()).collect();
        orcids.extend(
            rows.iter()
                .flat_map(|r| r.orcids.iter().map(String::as_str)),
        );
        let positions = if pair {
            sqlx::query_scalar("SELECT EXISTS(SELECT FROM contributions a JOIN contributions b USING(achievement_id)
                WHERE a.scholar_id=$1 AND b.scholar_id=$2 AND a.status='confirmed' AND b.status='confirmed'
                AND a.author_order<>b.author_order)").bind(keys[0]).bind(keys[1]).fetch_one(&mut **tx).await.map_err(db)?
        } else {
            rows.iter().any(|r| r.occupied)
                || rows
                    .iter()
                    .map(|r| r.achievement_id)
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    < rows.len()
        };
        if pair && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM disambiguation_exclusions WHERE pair_kind IN ('scholar_pair','scholar_merge')
            AND primary_scholar_id=ANY($1) AND secondary_scholar_id=ANY($1))").bind(&keys).fetch_one(&mut **tx).await.map_err(db)?{return Err(conflict())}
        if automatic && pair && high_output_without_overlap(v, &people) {
            return wait(tx, c.id, true, "high_output_without_overlap").await;
        }
        if automatic
            && (people.iter().any(|p| p["protected"] == true)
                || positions
                || orcids.len() > 1
                || rows.iter().any(|r| r.blocked))
        {
            return wait(tx, c.id, true, "identity_guardrail").await;
        }
        if orcids.len() > 1
            || positions
            || source == "scholar_self" && rows.iter().any(|r| r.blocked)
        {
            return Err(conflict());
        }
        if pair {
            check_ownership(tx, &keys, key).await?;
            if kept["orcid"].is_null() {
                kept["orcid"] = json!(orcids.iter().next());
            }
            if aliases(kept["name"].as_str().unwrap_or_default(), &people).len() > 20 {
                return wait(tx, c.id, true, "alias_limit").await;
            }
        }
    }
    let member_ids: Vec<_> = rows.iter().map(|r| r.public_id).collect();
    let reviews: Vec<Uuid> = if excluding {
        vec![]
    } else {
        sqlx::query_scalar("SELECT public_id FROM review_cases WHERE status='open' AND severity IN ('S1','S2')
        AND case_type='identity_unknown' AND submitter_account_id IS NULL AND target_type='contribution' AND target_public_id=ANY($1) FOR UPDATE")
        .bind(&member_ids).fetch_all(&mut **tx).await.map_err(db)?
    };
    let run = if automatic {
        Some(
            runs::progress(
                tx,
                rows.len() as i32,
                i32::from(pair && !excluding),
                reviews.len() as i32,
            )
            .await?,
        )
    } else {
        None
    };
    let summary = json!({"scholar_id":target,"name":kept["name"],"contribution_ids":member_ids,"label":c.display_label});
    let (decision, public) =
        record_decision(tx, kind, source, actor, run, &v.reason, summary).await?;
    sqlx::query("UPDATE governance_decisions SET case_id=$2,model_name=$3,confidence=$4,prompt_tokens=$5,completion_tokens=$6 WHERE id=$1")
        .bind(decision).bind(c.id).bind(&v.model).bind(v.confidence).bind(v.usage.prompt).bind(v.usage.completion).execute(&mut **tx).await.map_err(db)?;
    if excluding {
        exclude(
            tx,
            c,
            decision,
            if pair {
                std::slice::from_ref(&key)
            } else {
                &keys
            },
            actor,
            &v.reason,
        )
        .await?;
    } else if pair {
        let change = merge_people(tx, &mut kept, key, &keys, &people, decision).await?;
        publish_change(
            tx,
            Target::Scholar,
            target,
            kept["version"].as_i64().ok_or_else(conflict)? + 1,
            event_type::SCHOLAR_MERGED,
            PRIORITY_VISIBILITY_TIGHTEN,
            change,
        )
        .await?;
        indexer::changed_people(tx, &keys).await.map_err(db)?;
    } else {
        link(tx, decision, run, source, (key, target), &rows, &reviews).await?;
    }
    if pair && !excluding {
        sqlx::query("UPDATE governance_cases SET state='resolved',waiting_reason='superseded',lease_owner=NULL,lease_until=NULL,updated_at=now()
            WHERE state<>'resolved' AND id<>$1 AND id IN (SELECT case_id FROM governance_case_members
            WHERE member_kind='scholar' AND member_id=ANY($2) AND member_id<>$3)")
            .bind(c.id).bind(&keys).bind(key).execute(&mut **tx).await.map_err(db)?;
    }
    let partial = excluding && !pair && (action == "reject" || v.target.is_some());
    if partial {
        indexer::enqueue_dirty_bucket(tx, c.bucket_org(), &c.name_key, "ingest")
            .await
            .map_err(db)?;
    }
    let state = if partial {
        "awaiting_evidence"
    } else {
        "resolved"
    };
    sqlx::query("UPDATE governance_cases SET state=$2,waiting_reason=NULL,last_decision_id=$3,last_error=NULL,
        lease_owner=NULL,lease_until=NULL,updated_at=now() WHERE id=$1").bind(c.id).bind(state).bind(decision).execute(&mut **tx).await.map_err(db)?;
    Ok(json!({"state":state,"decision_id":public,"linked":if excluding{0}else{rows.len()}}))
}
