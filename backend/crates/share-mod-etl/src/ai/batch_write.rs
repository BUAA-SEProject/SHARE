//! 在持有任务和租约行锁的短事务内重读业务对象。
use super::{
    candidates::{Card, SCOPE},
    dismiss,
    worker::Plan,
};
use crate::scholar_tx::*;
use serde_json::{Value, json};
use share_domain::outbox_events::{PRIORITY_NORMAL, PRIORITY_VISIBILITY_TIGHTEN, event_type};
use share_storage::PgTx;
use uuid::Uuid;

async fn lock_candidates(tx: &mut PgTx<'_>, card: &Card) -> Result<Vec<Value>> {
    let ids: Vec<_> = card.candidates.iter().map(|s| s.id).collect();
    let rows:Vec<Value>=sqlx::query_scalar(&format!("SELECT to_jsonb(s)||jsonb_build_object('owner',b.account_id,'works',
        (SELECT count(DISTINCT achievement_id) FROM contributions WHERE scholar_id=s.id AND status='confirmed'))
        FROM scholars s LEFT JOIN ownership_bindings b ON b.scholar_id=s.id AND b.status='active'
        WHERE s.public_id=ANY($1) AND s.data_scope='real' AND s.publication_status IN ('published','candidate')
        AND EXISTS(SELECT FROM contributions c JOIN achievements a ON a.id=c.achievement_id JOIN organizations o ON {SCOPE}
            WHERE c.scholar_id=s.id AND c.status='confirmed' AND a.publication_status='published' AND a.data_scope='real'
            AND o.public_id=$2 AND o.status='active')
        ORDER BY s.id FOR UPDATE OF s")).bind(&ids).bind(card.organization_id).fetch_all(&mut **tx).await.map_err(db)?;
    if rows.len() != ids.len()
        || card.candidates.iter().any(|s| {
            !rows
                .iter()
                .any(|r| r["public_id"] == json!(s.id) && r["version"] == s.version)
        })
    {
        return Err(conflict());
    }
    let excluded:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM disambiguation_exclusions e
        JOIN scholars s ON s.id=e.primary_scholar_id LEFT JOIN scholars t ON t.id=e.secondary_scholar_id
        LEFT JOIN organizations o ON e.organization_id=o.id
        WHERE s.public_id=ANY($1) AND
        (($2 AND e.pair_kind IN ('scholar_merge','scholar_pair') AND t.public_id=ANY($1))
        OR (NOT $2 AND e.pair_kind='contribution_link' AND o.public_id=$3 AND lower(btrim(e.raw_name))=lower(btrim($4)))))")
        .bind(ids).bind(card.pair).bind(card.organization_id).bind(&card.raw_name).fetch_one(&mut **tx).await.map_err(db)?;
    if excluded {
        return Err(conflict());
    }
    Ok(rows)
}

async fn lock_credits(tx: &mut PgTx<'_>, card: &Card, winner: Option<i64>) -> Result<()> {
    let ids: Vec<_> = card.credits.iter().map(|c| c.contribution_id).collect();
    let reviews: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT public_id,version FROM review_cases
        WHERE status='open' AND target_type='contribution' AND target_public_id=ANY($1)
        ORDER BY id FOR UPDATE",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    let expected: std::collections::HashMap<_, _> = card
        .credits
        .iter()
        .flat_map(|c| c.review_versions.iter().map(|(id, v)| (*id, *v)))
        .collect();
    if reviews.len() != expected.len() || reviews.iter().any(|(id, v)| expected.get(id) != Some(v))
    {
        return Err(conflict());
    }
    // 无署名单位的多机构成果保留人工判断。组内任一条已变化时放弃整组。
    let rows:Vec<(Uuid,i64,i64,bool)>=sqlx::query_as(&format!("SELECT c.public_id,c.version,a.version,
        (c.affiliation_org_id IS NULL AND EXISTS(SELECT FROM achievement_organizations ao
            WHERE ao.achievement_id=c.achievement_id AND ao.organization_id<>o.id))
        OR EXISTS(SELECT FROM review_cases r WHERE r.status='open' AND r.target_type='contribution'
            AND r.target_public_id=c.public_id AND (r.submitter_account_id IS NOT NULL OR r.case_type<>'identity_unknown'))
        OR EXISTS(SELECT FROM disambiguation_exclusions e WHERE e.pair_kind='contribution_target'
            AND e.primary_scholar_id=$5 AND e.contribution_id=c.id)
        OR EXISTS(SELECT FROM scholar_source_mappings m JOIN source_records r ON r.source_id=m.source_id
            WHERE r.achievement_id=a.id AND m.external_author_key=c.source_author_key AND
            (m.status<>'active' OR m.scholar_id IS DISTINCT FROM $5))
        FROM contributions c JOIN achievements a ON a.id=c.achievement_id JOIN organizations o ON {SCOPE}
        WHERE c.status='unresolved' AND c.scholar_id IS NULL AND lower(btrim(c.raw_name))=lower(btrim($1))
          AND o.public_id=$2 AND o.status='active' AND a.data_scope='real' AND a.publication_status='published'
          AND (($3 AND c.public_id=ANY($4)) OR (NOT $3 AND a.type IN ('patent','project','award')))
        ORDER BY c.id DESC FOR UPDATE OF c,a"))
        .bind(&card.raw_name).bind(card.organization_id).bind(card.review.is_some()).bind(ids).bind(winner)
        .fetch_all(&mut **tx).await.map_err(db)?;
    if rows.is_empty()
        || rows.len() != card.credits.len()
        || rows
            .iter()
            .zip(&card.credits)
            .any(|((id, version, work, blocked), c)| {
                *blocked
                    || *id != c.contribution_id
                    || *version != c.version
                    || *work != c.achievement_version
            })
    {
        return Err(conflict());
    }
    Ok(())
}

async fn resolve(
    tx: &mut PgTx<'_>,
    run: i64,
    case: Option<Uuid>,
    credits: &[Uuid],
    action: &str,
    reason: &str,
) -> Result<u64> {
    let changed=sqlx::query("UPDATE review_cases SET status='resolved',decision=$1,resolved_at=now(),
        resolved_by_kind='system_ai',ai_run_id=$2,reviewer_account_id=NULL,reason=$3,version=version+1
        WHERE status='open' AND severity IN ('S1','S2') AND submitter_account_id IS NULL AND case_type<>'governance'
        AND (public_id=$4 OR (target_type='contribution' AND case_type='identity_unknown' AND target_public_id=ANY($5)))")
        .bind(action).bind(run).bind(reason).bind(case).bind(credits).execute(&mut **tx).await.map_err(db)?;
    Ok(changed.rows_affected())
}

async fn link(tx: &mut PgTx<'_>, card: &Card, id: Uuid, run: i64, plan: &Plan) -> Result<Value> {
    let ids: Vec<_> = card.credits.iter().map(|c| c.contribution_id).collect();
    let (decision, public) = record_decision(
        tx,
        "link_contributions",
        if plan.used_llm { "ai" } else { "rule" },
        None,
        Some(run),
        &plan.reason,
        json!({"scholar_id":id}),
    )
    .await?;
    record_effect(tx, decision, "scholar", "link", &[id]).await?;
    record_effect(tx, decision, "contribution", "link", &ids).await?;
    let reviews:Vec<Uuid>=sqlx::query_scalar("SELECT public_id FROM review_cases WHERE status='open'
        AND severity IN ('S1','S2') AND submitter_account_id IS NULL AND case_type='identity_unknown'
        AND target_type='contribution' AND target_public_id=ANY($1)")
        .bind(&ids).fetch_all(&mut **tx).await.map_err(db)?;
    record_effect(tx, decision, "review_case", "resolve", &reviews).await?;
    update_linked_scholars(tx, &[id], Some(id), true, &card.raw_name).await?;
    // lock_credits 已在行锁内核对机构范围。成果单位只用于筛选。
    let works: Vec<i64> = sqlx::query_scalar(
        "UPDATE contributions c SET scholar_id=s.id,status='confirmed',
        decision_source='ai',version=c.version+1,updated_at=now()
        FROM scholars s WHERE s.public_id=$1 AND c.public_id=ANY($2)
        AND c.status='unresolved' AND c.scholar_id IS NULL RETURNING c.achievement_id",
    )
    .bind(id)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    if works.len() != ids.len() {
        return Err(conflict());
    }
    let resolved = resolve(tx, run, None, &ids, "link", &plan.reason).await?;
    finish_effects(tx, decision).await?;
    let changed:Vec<(Uuid,i64,Value)>=sqlx::query_as("UPDATE achievements SET version=version+1,updated_at=now()
        WHERE id=ANY($1) RETURNING public_id,version,jsonb_build_object('data_scope',data_scope,'achievement_type',type,
        'statistical_year',statistical_year,'change_kind','contribution_link')")
        .bind(works).fetch_all(&mut **tx).await.map_err(db)?;
    let kinds: std::collections::BTreeSet<_> = card
        .credits
        .iter()
        .map(|c| c.achievement_type.as_str())
        .collect();
    let work_ids: Vec<_> = changed.iter().map(|entry| entry.0).collect();
    let change = identity_change(&[], &[id], &work_ids);
    let mut scholar_change = change.clone();
    scholar_change["achievement_type"] = json!(card.credits[0].achievement_type);
    scholar_change["achievement_types"] = json!(kinds);
    emit_change(
        tx,
        Target::Scholar,
        id,
        PRIORITY_NORMAL,
        false,
        Some(&scholar_change),
    )
    .await?;
    for (work, version, mut payload) in changed {
        if let (Value::Object(fields), Value::Object(extra)) = (&mut payload, &change) {
            fields.extend(extra.clone());
        }
        publish_change(
            tx,
            Target::Achievement,
            work,
            version,
            event_type::ACHIEVEMENT_UPSERTED,
            PRIORITY_NORMAL,
            payload,
        )
        .await?;
    }
    Ok(
        json!({"decision_id":public,"linked":ids.len(),"resolved":resolved,"scholar_id":id,"contribution_ids":ids}),
    )
}

fn canonical(rows: &[Value]) -> Result<(usize, Value)> {
    let rank = |r: &Value| {
        let name = r["name"].as_str().unwrap_or_default();
        let bilingual = name.chars().any(|c| c.is_ascii_alphabetic())
            && name.chars().any(|c| matches!(c, '一'..='鿿'));
        (
            bilingual,
            name.chars().count(),
            r["works"].as_i64().unwrap_or_default(),
        )
    };
    let preferred = usize::from(rank(&rows[1]) > rank(&rows[0]));
    let i = rows
        .iter()
        .position(|r| !r["owner"].is_null())
        .unwrap_or_else(|| {
            if rows[preferred]["publication_status"] == "candidate"
                && rows[1 - preferred]["publication_status"] == "published"
            {
                1 - preferred
            } else {
                preferred
            }
        });
    let mut row = rows[i].clone();
    row["name"] = rows[preferred]["name"].clone();
    let other = &rows[1 - i];
    for field in ["orcid", "biography"] {
        let a = row[field].as_str().unwrap_or_default().trim();
        let b = other[field].as_str().unwrap_or_default().trim();
        if a.is_empty() || (field == "biography" && b.contains(a)) {
            row[field] = other[field].clone();
        } else if !b.is_empty() && a != b && !(field == "biography" && a.contains(b)) {
            return Err(conflict());
        }
    }
    if aliases(row["name"].as_str().ok_or_else(conflict)?, rows).len() > 20 {
        return Err(conflict());
    }
    Ok((i, row))
}

async fn merge(
    tx: &mut PgTx<'_>,
    rows: &[Value],
    apply: bool,
    run: i64,
    plan: &Plan,
) -> Result<Value> {
    let (i, mut row) = canonical(rows)?;
    let keys = [
        rows[0]["id"].as_i64().ok_or_else(conflict)?,
        rows[1]["id"].as_i64().ok_or_else(conflict)?,
    ];
    let kept = keys[i];
    check_ownership(tx, &keys, kept).await?;
    let id = serde_json::from_value(row["public_id"].clone()).map_err(|_| conflict())?;
    let mut result =
        json!({"merged":i32::from(apply),"survivor_id":id,"absorbed_ids":[rows[1-i]["public_id"]]});
    if apply {
        let (decision, public) = record_decision(
            tx,
            "merge_scholar",
            if plan.used_llm { "ai" } else { "rule" },
            None,
            Some(run),
            &plan.reason,
            result.clone(),
        )
        .await?;
        result["decision_id"] = json!(public);
        let payload = merge_people(tx, &mut row, kept, &keys, rows, decision).await?;
        publish_change(
            tx,
            Target::Scholar,
            id,
            row["version"].as_i64().ok_or_else(conflict)? + 1,
            event_type::SCHOLAR_MERGED,
            PRIORITY_VISIBILITY_TIGHTEN,
            payload,
        )
        .await?;
    }
    Ok(result)
}

pub(super) async fn execute(
    tx: &mut PgTx<'_>,
    run: i64,
    card: &Card,
    plan: &Plan,
    apply: bool,
) -> Result<Value> {
    if (!plan.used_llm && !plan.deterministic_verified && plan.action != "resolve_case")
        || (plan.action == "resolve_case" && card.review.is_none())
    {
        return Err(conflict());
    }
    sqlx::query("SELECT id FROM organizations WHERE public_id=$1 AND status='active' FOR SHARE")
        .bind(card.organization_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?
        .ok_or_else(conflict)?;
    if let Some(case) = &card.review {
        case.lock(tx).await?;
        if plan.action == "resolve_case" {
            let action = case.verify(tx).await?;
            if !apply {
                return Ok(json!({}));
            }
            let count = resolve(tx, run, Some(case.id), &[], action, &plan.reason).await?;
            return Ok(json!({"resolved":count,"case_id":case.id}));
        }
    }
    let rows = lock_candidates(tx, card).await?;
    if card.pair && plan.action == "merge" {
        return merge(tx, &rows, apply, run, plan).await;
    }
    if !card.pair {
        let key = rows
            .iter()
            .find(|r| r["public_id"] == json!(plan.winner))
            .and_then(|r| r["id"].as_i64());
        if plan.action == "link" && key.is_none() {
            return Err(conflict());
        }
        if let Some(key) = key {
            check_ownership(tx, &[key], key).await?;
        }
        lock_credits(tx, card, key).await?;
    }
    if !apply {
        return Ok(json!({}));
    }
    if plan.action == "dismiss" {
        for s in &card.candidates {
            let (other, org, name) = if card.pair {
                (Some(card.candidates[1].id), None, None)
            } else {
                (
                    None,
                    Some(card.organization_id),
                    Some(card.raw_name.as_str()),
                )
            };
            dismiss::exclude(tx, s.id, other, org, name, &plan.reason, None).await?;
            if card.pair {
                break;
            }
        }
        return Ok(json!({"dismissed":true}));
    }
    link(tx, card, plan.winner.ok_or_else(conflict)?, run, plan).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_owner_and_combines_names_but_blocks_conflicting_identity() {
        let mut rows = [
            json!({"name":"Xue Feng","aliases":["薛峰"],"works":2,"owner":1,"biography":""}),
            json!({"name":"Feng Xue","aliases":["F. Xue"],"works":8,"biography":"学者简介","orcid":"A"}),
        ];
        let (i, row) = canonical(&rows).unwrap();
        assert_eq!(i, 0);
        assert_eq!(row["name"], "Feng Xue");
        assert_eq!(row["biography"], "学者简介");
        assert_eq!(aliases("Feng Xue", &rows), ["薛峰", "Xue Feng", "F. Xue"]);
        rows[0]["orcid"] = json!("B");
        assert!(canonical(&rows).is_err());
        rows[0]["orcid"] = Value::Null;
        rows[0]["biography"] = json!("另一位研究者");
        assert!(canonical(&rows).is_err());
    }
}
