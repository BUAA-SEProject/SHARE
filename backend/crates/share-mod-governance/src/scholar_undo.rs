//! 在调用方事务内锁定依赖。所有冲突检查都在首次写入前完成。
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub enum UndoConflict {
    AlreadyUndone,
    ChainedMerge,
    OwnershipChanged,
    ScholarChanged,
    ContributionChanged,
    MappingChanged,
    ExclusionChanged,
}

#[derive(Debug)]
pub enum UndoResult {
    Undone {
        undo_decision_id: Uuid,
        restored_contributions: usize,
        restored_scholars: Vec<Uuid>,
        affected_achievements: Vec<Uuid>,
    },
    Blocked {
        conflicts: Vec<UndoConflict>,
    },
}

#[derive(sqlx::FromRow)]
struct Person {
    id: i64,
    public_id: Uuid,
    before_snapshot: Value,
    after_snapshot: Value,
    current: Value,
    protected: bool,
    hidden_after: bool,
}

async fn people(tx: &mut PgTx<'_>, decision: i64) -> Result<Vec<Person>> {
    sqlx::query_as("SELECT s.id,s.public_id,e.before_snapshot,e.after_snapshot,to_jsonb(s) AS current,
        EXISTS(SELECT FROM claim_applications WHERE scholar_id=s.id AND created_at>=d.created_at)
        OR EXISTS(SELECT FROM ownership_bindings WHERE scholar_id=s.id AND created_at>=d.created_at)
        OR EXISTS(SELECT FROM ownership_disputes WHERE scholar_id=s.id AND created_at>=d.created_at) AS protected,
        EXISTS(SELECT FROM outbox_events o WHERE o.object_kind='scholar' AND o.object_public_id=s.public_id
            AND o.event_type='SCHOLAR_HIDDEN' AND o.object_version>e.after_version) AS hidden_after
        FROM governance_decision_effects e JOIN governance_decisions d ON d.id=e.decision_id
        JOIN scholars s ON s.id=e.target_id WHERE e.decision_id=$1 AND e.target_kind='scholar'
        ORDER BY s.id FOR UPDATE OF s")
        .bind(decision).fetch_all(&mut **tx).await.map_err(db)
}

fn person_conflict(person: &Person, merge: bool) -> Option<UndoConflict> {
    let after = &person.after_snapshot;
    let current = &person.current;
    if after["merged_into_id"].is_null()
        && (current["publication_status"] == "merged" || !current["merged_into_id"].is_null())
    {
        return Some(UndoConflict::ChainedMerge);
    }
    if person.protected {
        return Some(UndoConflict::OwnershipChanged);
    }
    if person.hidden_after
        || current["merged_into_id"] != after["merged_into_id"]
        || (current["publication_status"] != after["publication_status"]
            && matches!(
                current["publication_status"].as_str(),
                Some("hidden" | "rejected" | "merged")
            ))
        || (merge
            && ["name", "aliases", "orcid", "biography", "display_topic_ids"]
                .iter()
                .any(|field| current[field] != after[field]))
    {
        return Some(UndoConflict::ScholarChanged);
    }
    None
}

fn enrich_name_conflict(person: &Person) -> Option<UndoConflict> {
    person_conflict(person, false).or_else(|| {
        let after = &person.after_snapshot;
        let current = &person.current;
        (current["name"] != after["name"] || current["aliases"] != after["aliases"])
            .then_some(UndoConflict::ScholarChanged)
    })
}

async fn check_rows(
    tx: &mut PgTx<'_>,
    decision: i64,
    conflicts: &mut Vec<UndoConflict>,
) -> Result<()> {
    // 比较归属和实际内容，允许中间一次合并已经撤销而版本号继续递增。
    let changed:bool=sqlx::query_scalar("WITH effects AS (
        SELECT * FROM governance_decision_effects WHERE decision_id=$1 AND target_kind='contribution'
    ), locked AS MATERIALIZED (
        SELECT c.* FROM contributions c JOIN effects e ON e.target_id=c.id ORDER BY c.id FOR UPDATE OF c
    )
    SELECT EXISTS(SELECT FROM effects e LEFT JOIN locked c ON c.id=e.target_id
        WHERE CASE WHEN e.action='fold' THEN c.id IS NOT NULL OR NOT EXISTS(
            SELECT FROM contribution_history h WHERE h.decision_id=$1 AND h.original_contribution_id=e.target_id)
        ELSE c.public_id IS DISTINCT FROM e.target_public_id
          OR c.scholar_id IS DISTINCT FROM (e.after_snapshot->>'scholar_id')::bigint
          OR c.achievement_id IS DISTINCT FROM (e.after_snapshot->>'achievement_id')::bigint
          OR c.status IS DISTINCT FROM e.after_snapshot->>'status'
          OR c.decision_source IS DISTINCT FROM e.after_snapshot->>'decision_source'
          OR (e.action='keep' AND c.evidence IS DISTINCT FROM e.after_snapshot->'evidence') END)")
        .bind(decision).fetch_one(&mut **tx).await.map_err(db)?;
    if changed {
        conflicts.push(UndoConflict::ContributionChanged);
    }
    let changed:bool=sqlx::query_scalar("WITH effects AS (
        SELECT * FROM governance_decision_effects WHERE decision_id=$1 AND target_kind='scholar_source_mapping'
    ), locked AS MATERIALIZED (
        SELECT m.*,e.id FROM scholar_source_mappings m JOIN effects e ON m.source_id=e.target_id
         AND m.external_author_key=e.before_snapshot->>'external_author_key' FOR UPDATE OF m
    )
    SELECT EXISTS(SELECT FROM effects e LEFT JOIN locked m ON m.id=e.id
        WHERE m.scholar_id IS DISTINCT FROM (e.after_snapshot->>'scholar_id')::bigint
           OR m.status IS DISTINCT FROM e.after_snapshot->>'status'
           OR m.origin_scholar_id IS DISTINCT FROM (e.after_snapshot->>'origin_scholar_id')::bigint)")
        .bind(decision).fetch_one(&mut **tx).await.map_err(db)?;
    if changed {
        conflicts.push(UndoConflict::MappingChanged);
    }
    let changed:bool=sqlx::query_scalar("WITH effects AS (
 SELECT * FROM governance_decision_effects WHERE decision_id=$1 AND target_kind='exclusion' AND action IN ('migrate','dedup_delete')
 ), locked AS MATERIALIZED (
 SELECT x.* FROM disambiguation_exclusions x JOIN effects e ON e.target_id=x.id FOR UPDATE OF x)
 SELECT EXISTS(SELECT FROM effects e LEFT JOIN locked x ON x.id=e.target_id
 WHERE coalesce(to_jsonb(x),'{}'::jsonb) IS DISTINCT FROM e.after_snapshot)")
 .bind(decision).fetch_one(&mut **tx).await.map_err(db)?;
    if changed {
        conflicts.push(UndoConflict::ExclusionChanged);
    }
    Ok(())
}

// 来源作者键只在单个来源内唯一。优先按采集证据核对来源，缺少来源时只接受唯一映射。
// 链式合并撤回到上一步的实际归属，保留更早的 origin_scholar_id。
async fn new_papers(tx: &mut PgTx<'_>, decision: i64, survivor: i64) -> Result<Vec<(i64, i64)>> {
    sqlx::query_as("SELECT c.id,(e.before_snapshot->>'scholar_id')::bigint
        FROM governance_decisions d JOIN governance_decision_effects e ON e.decision_id=d.id
        JOIN scholar_source_mappings m ON m.source_id=e.target_id AND m.external_author_key=e.before_snapshot->>'external_author_key'
        JOIN contributions c ON c.source_author_key=m.external_author_key AND c.scholar_id=m.scholar_id
        WHERE d.id=$1 AND e.target_kind='scholar_source_mapping' AND m.scholar_id=$2 AND m.status='active'
          AND c.id>(d.summary_payload->>'last_contribution_id')::bigint
          AND c.status='confirmed' AND c.decision_source='source'
          AND (EXISTS (SELECT FROM source_records r WHERE r.achievement_id=c.achievement_id AND r.source_id=m.source_id
              AND c.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id)))
            OR (NOT jsonb_path_exists(c.evidence,'$[*].source_record_id') AND NOT EXISTS (
               SELECT FROM scholar_source_mappings other WHERE other.external_author_key=m.external_author_key
                 AND other.source_id<>m.source_id)))
        ORDER BY c.id FOR UPDATE OF c")
        .bind(decision).bind(survivor).fetch_all(&mut **tx).await.map_err(db)
}

async fn restore_rows(
    tx: &mut PgTx<'_>,
    decision: i64,
    undo: i64,
    new: &[(i64, i64)],
) -> Result<usize> {
    // 保留已结案的复核单。撤销作为新决定追加，不覆盖原决定的快照。
    sqlx::query("INSERT INTO governance_decision_effects
        (decision_id,target_kind,target_id,target_public_id,action,before_snapshot)
        SELECT $2,e.target_kind,e.target_id,e.target_public_id,'restore',
            CASE e.target_kind WHEN 'scholar' THEN (SELECT to_jsonb(s) FROM scholars s WHERE s.id=e.target_id)
            WHEN 'contribution' THEN coalesce((SELECT to_jsonb(c) FROM contributions c WHERE c.id=e.target_id),'{}')
            ELSE (SELECT to_jsonb(m) FROM scholar_source_mappings m WHERE m.source_id=e.target_id
                AND m.external_author_key=e.before_snapshot->>'external_author_key') END
        FROM governance_decision_effects e WHERE e.decision_id=$1 AND e.target_kind IN ('scholar','contribution','scholar_source_mapping')")
        .bind(decision).bind(undo).execute(&mut **tx).await.map_err(db)?;
    let moved = sqlx::query(
        "UPDATE contributions c SET scholar_id=(e.before_snapshot->>'scholar_id')::bigint,
        status=e.before_snapshot->>'status',decision_source=e.before_snapshot->>'decision_source',
        evidence=CASE WHEN e.action='keep' THEN e.before_snapshot->'evidence' ELSE c.evidence END,
        version=c.version+1,updated_at=now()
        FROM governance_decision_effects e WHERE e.decision_id=$1 AND e.target_kind='contribution'
        AND c.id=e.target_id AND e.action<>'fold'",
    )
    .bind(decision)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    let folded=sqlx::query("INSERT INTO contributions(id,public_id,achievement_id,scholar_id,raw_name,
        source_author_key,role_code,author_order,affiliation_org_id,raw_affiliation,status,decision_source,
        evidence,version,created_at)
        SELECT original_contribution_id,original_public_id,achievement_id,scholar_id,raw_name,
        source_author_key,role_code,author_order,affiliation_org_id,raw_affiliation,status,decision_source,
        evidence,version+1,original_created_at FROM contribution_history WHERE decision_id=$1")
        .bind(decision).execute(&mut **tx).await.map_err(db)?;
    if !new.is_empty() {
        let (ids, owners): (Vec<_>, Vec<_>) = new.iter().copied().unzip();
        sqlx::query("INSERT INTO governance_decision_effects(decision_id,target_kind,target_id,target_public_id,action,before_snapshot)
            SELECT $1,'contribution',id,public_id,'restore',to_jsonb(c) FROM contributions c WHERE id=ANY($2)")
            .bind(undo).bind(&ids).execute(&mut **tx).await.map_err(db)?;
        sqlx::query(
            "UPDATE contributions c SET scholar_id=n.owner_id,version=c.version+1,updated_at=now()
            FROM unnest($1::bigint[],$2::bigint[]) n(id,owner_id) WHERE c.id=n.id",
        )
        .bind(ids)
        .bind(owners)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    }
    sqlx::query("UPDATE scholar_source_mappings m SET scholar_id=(e.before_snapshot->>'scholar_id')::bigint,
        version=m.version+1,updated_at=now() FROM governance_decision_effects e
        WHERE e.decision_id=$1 AND e.target_kind='scholar_source_mapping' AND m.source_id=e.target_id
          AND m.external_author_key=e.before_snapshot->>'external_author_key'")
        .bind(decision).execute(&mut **tx).await.map_err(db)?;
    sqlx::query(
        "DELETE FROM disambiguation_exclusions x USING governance_decision_effects e
 WHERE e.decision_id=$1 AND e.target_kind='exclusion' AND e.action='migrate' AND x.id=e.target_id",
    )
    .bind(decision)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    sqlx::query(
        "INSERT INTO disambiguation_exclusions OVERRIDING SYSTEM VALUE
 SELECT x.* FROM governance_decision_effects e CROSS JOIN LATERAL
 jsonb_populate_record(NULL::disambiguation_exclusions,e.before_snapshot) x
 WHERE e.decision_id=$1 AND e.target_kind='exclusion' AND e.action IN ('migrate','dedup_delete')",
    )
    .bind(decision)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    sqlx::query("INSERT INTO governance_decision_effects(decision_id,target_kind,target_id,action,before_snapshot,after_snapshot)
 SELECT $2,'exclusion',target_id,'restore',after_snapshot,before_snapshot FROM governance_decision_effects
 WHERE decision_id=$1 AND target_kind='exclusion' AND action IN ('migrate','dedup_delete')")
 .bind(decision).bind(undo).execute(&mut **tx).await.map_err(db)?;
    Ok((moved.rows_affected() + folded.rows_affected()) as usize + new.len())
}

async fn restore_person(tx: &mut PgTx<'_>, person: &Person, merge: bool) -> Result<()> {
    let before = &person.before_snapshot;
    if merge {
        sqlx::query(
            "UPDATE scholars s SET name=p.name,normalized_name=p.normalized_name,aliases=p.aliases,
            biography=p.biography,orcid=p.orcid,display_topic_ids=p.display_topic_ids,
            merged_into_id=NULL,publication_status=p.publication_status
            FROM jsonb_populate_record(NULL::scholars,$2) p WHERE s.id=$1",
        )
        .bind(person.id)
        .bind(before)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    } else {
        let before_name = before["name"].as_str().unwrap_or_default();
        let before_norm = before["normalized_name"].as_str().unwrap_or_default();
        let after_name = person.after_snapshot["name"].as_str().unwrap_or_default();
        // 若本次归属曾将学者主名从英文提升为中文，且撤销后该中文名不再有任何已确认署名支撑，则同步还原原主名。
        if !before_name.is_empty() && !after_name.is_empty() && before_name != after_name {
            sqlx::query(
                "UPDATE scholars s SET
                 name = CASE WHEN s.name=$2 AND NOT EXISTS(
                     SELECT FROM contributions c WHERE c.scholar_id=s.id AND c.status='confirmed'
                     AND lower(btrim(c.raw_name))=lower(btrim($2))) THEN $3 ELSE s.name END,
                 normalized_name = CASE WHEN s.name=$2 AND NOT EXISTS(
                     SELECT FROM contributions c WHERE c.scholar_id=s.id AND c.status='confirmed'
                     AND lower(btrim(c.raw_name))=lower(btrim($2))) THEN $4 ELSE s.normalized_name END
                 WHERE s.id=$1",
            )
            .bind(person.id)
            .bind(after_name)
            .bind(before_name)
            .bind(before_norm)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        }
        sqlx::query("UPDATE scholars s SET aliases=ARRAY(
            SELECT alias FROM unnest(s.aliases) alias
            WHERE lower(btrim(alias))<>lower(btrim(s.name))
              AND ($2::jsonb ? alias OR NOT ($3::jsonb ? alias)
                OR EXISTS(SELECT FROM contributions c WHERE c.scholar_id=s.id AND c.status='confirmed'
                   AND lower(btrim(c.raw_name))=lower(btrim(alias))))) WHERE s.id=$1")
            .bind(person.id).bind(&before["aliases"]).bind(&person.after_snapshot["aliases"])
            .execute(&mut **tx).await.map_err(db)?;
    }
    let prior = before["publication_status"].as_str().ok_or_else(conflict)?;
    let status = match prior {
        "candidate" if !merge && has_public_basis(tx, person.public_id, true).await? => "published",
        "published" if !has_public_basis(tx, person.public_id, false).await? => "candidate",
        _ => prior,
    };
    sqlx::query(
        "UPDATE scholars SET publication_status=$2,version=version+1,updated_at=now() WHERE id=$1",
    )
    .bind(person.id)
    .bind(status)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    Ok(())
}

async fn exclude(
    tx: &mut PgTx<'_>,
    decision: i64,
    undo: i64,
    survivor: i64,
    actor: i64,
    reason: &str,
    merge: bool,
) -> Result<()> {
    sqlx::query("WITH inserted AS (
        INSERT INTO disambiguation_exclusions(pair_kind,primary_scholar_id,secondary_scholar_id,contribution_id,reason,decided_by)
        SELECT CASE WHEN $6 THEN 'scholar_pair' ELSE 'contribution_target' END,$3,
          CASE WHEN $6 THEN target_id END,CASE WHEN NOT $6 THEN target_id END,$4,$5
        FROM governance_decision_effects WHERE decision_id=$1
          AND (($6 AND target_kind='scholar' AND target_id<>$3) OR (NOT $6 AND target_kind='contribution'))
        ON CONFLICT DO NOTHING RETURNING *)
        INSERT INTO governance_decision_effects(decision_id,target_kind,target_id,action,after_snapshot)
        SELECT $2,'exclusion',id,'exclude',to_jsonb(i) FROM inserted i")
        .bind(decision).bind(undo).bind(survivor).bind(reason).bind(actor).bind(merge)
        .execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

pub async fn undo_decision_tx(
    tx: &mut PgTx<'_>,
    decision_public_id: Uuid,
    actor_account_id: i64,
    add_exclusion: bool,
    reason: &str,
) -> Result<UndoResult> {
    let (decision, kind, undone): (i64, String, bool) = sqlx::query_as(
        "SELECT id,decision_kind,undone_by_decision_id IS NOT NULL
        FROM governance_decisions WHERE public_id=$1 FOR UPDATE",
    )
    .bind(decision_public_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db)?;
    if undone {
        return Ok(UndoResult::Blocked {
            conflicts: vec![UndoConflict::AlreadyUndone],
        });
    }
    if kind == "keep_separate" {
        let (undo, undo_decision_id) = record_decision(
            tx,
            "undo",
            "human",
            Some(actor_account_id),
            None,
            reason,
            json!({"decision_id":decision_public_id,"add_exclusion":false}),
            "v5",
        )
        .await?;
        sqlx::query(
            "WITH removed AS (
                DELETE FROM disambiguation_exclusions
                WHERE id IN (
                    SELECT target_id FROM governance_decision_effects
                    WHERE decision_id=$1 AND target_kind='exclusion' AND target_id IS NOT NULL
                )
                RETURNING *
            )
            INSERT INTO governance_decision_effects(decision_id,target_kind,target_id,action,before_snapshot)
            SELECT $2,'exclusion',id,'restore',to_jsonb(r) FROM removed r",
        )
        .bind(decision)
        .bind(undo)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        sqlx::query("UPDATE governance_decisions SET undone_by_decision_id=$2 WHERE id=$1")
            .bind(decision)
            .bind(undo)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        return Ok(UndoResult::Undone {
            undo_decision_id,
            restored_contributions: 0,
            restored_scholars: vec![],
            affected_achievements: vec![],
        });
    }
    if kind == "enrich_name" {
        let people = people(tx, decision).await?;
        let [person] = people.as_slice() else {
            return Err(conflict());
        };
        if let Some(c) = enrich_name_conflict(person) {
            return Ok(UndoResult::Blocked { conflicts: vec![c] });
        }
        let (undo, undo_decision_id) = record_decision(
            tx,
            "undo",
            "human",
            Some(actor_account_id),
            None,
            reason,
            json!({"decision_id":decision_public_id,"add_exclusion":false}),
            "v5",
        )
        .await?;
        sqlx::query(
            "INSERT INTO governance_decision_effects
             (decision_id,target_kind,target_id,target_public_id,action,before_snapshot)
             VALUES($1,'scholar',$2,$3,'restore',$4)",
        )
        .bind(undo)
        .bind(person.id)
        .bind(person.public_id)
        .bind(&person.current)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        sqlx::query(
            "UPDATE scholars s
             SET name=p.name,
                 normalized_name=p.normalized_name,
                 aliases=coalesce(p.aliases,'{}'::text[]),
                 version=s.version+1,
                 updated_at=now()
             FROM jsonb_populate_record(NULL::scholars,$2) p
             WHERE s.id=$1",
        )
        .bind(person.id)
        .bind(&person.before_snapshot)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
        finish_effects(tx, undo).await?;
        sqlx::query("UPDATE governance_decisions SET undone_by_decision_id=$2 WHERE id=$1")
            .bind(decision)
            .bind(undo)
            .execute(&mut **tx)
            .await
            .map_err(db)?;
        let change = identity_change(&[person.public_id], &[person.public_id], &[]);
        emit_change(
            tx,
            Target::Scholar,
            person.public_id,
            PRIORITY_VISIBILITY_TIGHTEN,
            false,
            Some(&change),
        )
        .await?;
        return Ok(UndoResult::Undone {
            undo_decision_id,
            restored_contributions: 0,
            restored_scholars: vec![person.public_id],
            affected_achievements: vec![],
        });
    }
    let merge = match kind.as_str() {
        "link_contributions" => false,
        "merge_scholar" => true,
        _ => return Err(invalid("该类决定不支持撤销")),
    };
    let people = people(tx, decision).await?;
    let survivor = people
        .iter()
        .find(|p| p.after_snapshot["merged_into_id"].is_null())
        .ok_or_else(conflict)?;
    let mut conflicts: Vec<_> = people
        .iter()
        .filter_map(|p| person_conflict(p, merge))
        .collect();
    check_rows(tx, decision, &mut conflicts).await?;
    let new = if merge {
        new_papers(tx, decision, survivor.id).await?
    } else {
        vec![]
    };
    if new.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        conflicts.push(UndoConflict::MappingChanged);
    }
    if !conflicts.is_empty() {
        return Ok(UndoResult::Blocked { conflicts });
    }

    let (undo, undo_decision_id) = record_decision(
        tx,
        "undo",
        "human",
        Some(actor_account_id),
        None,
        reason,
        json!({"decision_id":decision_public_id,"add_exclusion":add_exclusion}),
        "v5",
    )
    .await?;
    let restored_contributions = restore_rows(tx, decision, undo, &new).await?;
    // 先归还保留学者的原 ORCID，再恢复被吸收学者，避免触发唯一索引。
    restore_person(tx, survivor, merge).await?;
    for person in people.iter().filter(|p| p.id != survivor.id) {
        restore_person(tx, person, merge).await?;
    }
    if add_exclusion {
        exclude(
            tx,
            decision,
            undo,
            survivor.id,
            actor_account_id,
            reason,
            merge,
        )
        .await?;
    }
    finish_effects(tx, undo).await?;
    sqlx::query("UPDATE governance_decisions SET undone_by_decision_id=$2 WHERE id=$1")
        .bind(decision)
        .bind(undo)
        .execute(&mut **tx)
        .await
        .map_err(db)?;

    let works:Vec<Uuid>=sqlx::query_scalar("UPDATE achievements SET version=version+1,updated_at=now()
        WHERE id IN (SELECT (after_snapshot->>'achievement_id')::bigint FROM governance_decision_effects
            WHERE decision_id=$1 AND target_kind='contribution') RETURNING public_id")
        .bind(undo).fetch_all(&mut **tx).await.map_err(db)?;
    let scholars: Vec<_> = people.iter().map(|p| p.public_id).collect();
    let change = identity_change(
        &[survivor.public_id],
        if merge { &scholars } else { &[] },
        &works,
    );
    for person in &people {
        let hidden = person.before_snapshot["publication_status"] == "hidden";
        emit_change(
            tx,
            Target::Scholar,
            person.public_id,
            PRIORITY_VISIBILITY_TIGHTEN,
            hidden,
            Some(&change),
        )
        .await?;
    }
    for &id in &works {
        emit_change(
            tx,
            Target::Achievement,
            id,
            PRIORITY_VISIBILITY_TIGHTEN,
            false,
            Some(&change),
        )
        .await?;
    }
    Ok(UndoResult::Undone {
        undo_decision_id,
        restored_contributions,
        restored_scholars: scholars,
        affected_achievements: works,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ownership_hide_and_chain_block_but_ingestion_version_does_not() {
        let after = json!({"publication_status":"published","version":2,"merged_into_id":null});
        let mut person = Person {
            id: 1,
            public_id: Uuid::new_v4(),
            before_snapshot: json!({}),
            after_snapshot: after.clone(),
            current: after,
            protected: false,
            hidden_after: false,
        };
        person.current["version"] = json!(3);
        assert_eq!(person_conflict(&person, true), None);
        person.protected = true;
        assert_eq!(
            person_conflict(&person, false),
            Some(UndoConflict::OwnershipChanged)
        );
        person.protected = false;
        person.hidden_after = true;
        assert_eq!(
            person_conflict(&person, true),
            Some(UndoConflict::ScholarChanged)
        );
        person.hidden_after = false;
        person.current["merged_into_id"] = json!(2);
        assert_eq!(
            person_conflict(&person, true),
            Some(UndoConflict::ChainedMerge)
        );
    }

    #[test]
    fn identity_change_covers_both_directions_without_duplicates() {
        let (a, b, work) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let merged = identity_change(&[a, b], &[b], &[work]);
        let restored = identity_change(&[b], &[a, b], &[work]);
        assert_eq!(merged["before_scholar_ids"], restored["after_scholar_ids"]);
        assert_eq!(
            merged["affected_scholar_ids"],
            restored["affected_scholar_ids"]
        );
        assert_eq!(merged["affected_scholar_ids"].as_array().unwrap().len(), 2);
        assert_eq!(restored["affected_achievement_ids"], json!([work]));
    }

    #[test]
    fn enrich_name_conflict_detects_name_or_alias_drift_only() {
        let after = json!({
            "name": "黄晓军",
            "normalized_name": "黄晓军",
            "aliases": ["Xiao-Jun Huang", "Xiaojun Huang"],
            "publication_status": "published",
            "version": 2,
            "merged_into_id": null
        });
        let mut person = Person {
            id: 1,
            public_id: Uuid::new_v4(),
            before_snapshot: json!({
                "name": "Xiao-Jun Huang",
                "normalized_name": "xiao-jun huang",
                "aliases": ["Xiaojun Huang"]
            }),
            after_snapshot: after.clone(),
            current: after.clone(),
            protected: false,
            hidden_after: false,
        };
        // 版本递增或无关字段变化不阻塞 enrich_name 撤销
        person.current["version"] = json!(4);
        person.current["biography"] = json!("新增简介");
        assert_eq!(enrich_name_conflict(&person), None);

        // 主名在富化后又被修改 -> ScholarChanged
        person.current["name"] = json!("黄小军");
        assert_eq!(
            enrich_name_conflict(&person),
            Some(UndoConflict::ScholarChanged)
        );

        // 别名在富化后又被修改 -> ScholarChanged
        person.current = after;
        person.current["aliases"] = json!(["Xiao-Jun Huang", "Xiaojun Huang", "X. Huang"]);
        assert_eq!(
            enrich_name_conflict(&person),
            Some(UndoConflict::ScholarChanged)
        );

        // 权属变更优先报告 OwnershipChanged
        person.protected = true;
        assert_eq!(
            enrich_name_conflict(&person),
            Some(UndoConflict::OwnershipChanged)
        );
    }
}
