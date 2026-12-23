use crate::{
    common::*,
    field_decisions::{Choice, source_value},
    publications::lock_target,
    review_cases::corrections::Correction,
    specifications::{self, AchievementSpec, ScholarSpec},
};
use axum::Extension;
use serde::Deserialize;
use serde_json::{Value, json};
use share_core::tx_handoffs::AchievementSplitPartition;
use share_domain::{
    AchievementId,
    outbox_events::{PRIORITY_NORMAL, PRIORITY_VISIBILITY_TIGHTEN, event_type},
};
use share_storage::PgTx;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

type Choices = HashMap<String, Choice>;

#[derive(Clone)]
pub struct SourcePersonMappingIds(pub HashMap<(Uuid, String), Uuid>);

pub fn source_person_mapping_id(source_public_id: Uuid, external_author_key: &str) -> Uuid {
    let digest = share_storage::sha256_hex(
        format!("scholar_source_mapping:{source_public_id}:{external_author_key}").as_bytes(),
    );
    let mut bytes = [0u8; 16];
    for (slot, chunk) in bytes.iter_mut().zip(digest.as_bytes().as_chunks::<2>().0) {
        let pair = std::str::from_utf8(chunk).unwrap_or("00");
        *slot = u8::from_str_radix(pair, 16).unwrap_or(0);
    }
    Uuid::from_bytes(bytes)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Merge {
    survivor_id: Uuid,
    absorbed_ids: Vec<Uuid>,
    expected_versions: HashMap<Uuid, i64>,
    field_choices: Choices,
    reason: String,
}

fn eligible(row: &Value) -> Result<()> {
    if matches!(
        row["publication_status"].as_str(),
        Some("published" | "hidden")
    ) {
        Ok(())
    } else {
        Err(conflict())
    }
}

async fn check_ownership(tx: &mut PgTx<'_>, keys: &[i64], retained: i64) -> Result<()> {
    let blocked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM ownership_bindings WHERE scholar_id=ANY($1) AND scholar_id<>$2 AND status='active')
        OR EXISTS(SELECT FROM claim_applications WHERE scholar_id=ANY($1) AND claim_status IN ('submitted','verifying','needs_supplement','pending_review'))
        OR EXISTS(SELECT FROM ownership_disputes WHERE scholar_id=ANY($1) AND status='open')")
        .bind(keys).bind(retained).fetch_one(&mut **tx).await.map_err(db)?;
    if blocked {
        return Err(conflict());
    }
    Ok(())
}

fn field<'a>(row: &'a Value, name: &str) -> &'a Value {
    match name.strip_prefix("type_details.") {
        Some(detail) => &row["type_details"][detail],
        None => &row[name],
    }
}

fn reconcile(kind: Target, kept: &mut Value, rows: &[Value], choices: &Choices) -> Result<()> {
    let (identifiers, fields): (&[&str], &[&str]) = match kind {
        Target::Scholar => (&["orcid"], &["name", "biography"]),
        Target::Achievement => (
            &["doi", "primary_identifier"],
            &["title", "statistical_year", "keywords", "date_precision"],
        ),
    };
    let mut compared: HashSet<String> = fields.iter().map(|name| name.to_string()).collect();
    for row in rows {
        if row["data_scope"] != kept["data_scope"] || row["type"] != kept["type"] {
            return Err(conflict());
        }
        for &name in identifiers {
            if row[name].is_null() {
                continue;
            }
            if !kept[name].is_null() && kept[name] != row[name] {
                return Err(conflict());
            }
            if kept[name].is_null() && name == "primary_identifier" {
                for detail in [
                    "office",
                    "application_number",
                    "funder",
                    "approval_number",
                    "award_system",
                    "award_year",
                    "category",
                    "grade",
                    "official_entry_id",
                    "local_sequence",
                    "identifier_type",
                ] {
                    if let Some(value) = row["type_details"].get(detail) {
                        kept["type_details"][detail] = value.clone();
                    }
                }
            }
            kept[name] = row[name].clone();
        }
        if let Some(details) = row["type_details"].as_object() {
            for name in details.keys() {
                if !matches!(
                    name.as_str(),
                    "type"
                        | "doi"
                        | "office"
                        | "application_number"
                        | "funder"
                        | "approval_number"
                        | "award_system"
                        | "award_year"
                        | "category"
                        | "grade"
                        | "official_entry_id"
                        | "local_sequence"
                        | "identifier_type"
                ) {
                    compared.insert(format!("type_details.{name}"));
                }
            }
        }
    }
    if !kept["doi"].is_null() {
        kept["type_details"]["doi"] = kept["doi"].clone();
    }
    check(choices.len() <= 100 && choices.keys().all(|name| compared.contains(name)))?;
    for name in compared {
        if !choices.contains_key(&name)
            && rows
                .iter()
                .any(|row| field(row, &name) != field(kept, &name))
        {
            return Err(invalid(&format!("未选择冲突字段：{name}")));
        }
    }
    Ok(())
}

async fn resolve_choice(
    tx: &mut PgTx<'_>,
    kind: Target,
    ids: &[Uuid],
    name: String,
    choice: Choice,
    reason: &str,
) -> Result<(FieldPatch, Option<i64>)> {
    let (value, proof, source) = match choice {
        Choice::Manual {
            value,
            evidence: proof,
        } => {
            check(!value.is_object())?;
            evidence(tx, &proof).await?;
            (value, proof, None)
        }
        Choice::Source {
            source_record_id,
            source_version,
        } => {
            let (key, value) =
                source_value(tx, kind, ids, &name, source_record_id, source_version).await?;
            (
                value,
                vec![Evidence::SourceRecord {
                    source_record_id,
                    source_version,
                    explanation: reason.into(),
                }],
                Some(key),
            )
        }
    };
    Ok((
        FieldPatch {
            field_name: name,
            current_value: Value::Null,
            proposed_value: value,
            evidence: proof,
        },
        source,
    ))
}

async fn select_fields(
    tx: &mut PgTx<'_>,
    target: &mut Correction<'_>,
    ids: &[Uuid],
    choices: Choices,
) -> Result<()> {
    for (name, choice) in choices {
        let (mut patch, source) =
            resolve_choice(tx, target.kind, ids, name, choice, target.reason).await?;
        let name = &patch.field_name;
        patch.current_value = field(&target.row, name).clone();
        match name.as_str() {
            "date_precision" => {
                check(specifications::precision(
                    patch.proposed_value.as_str().unwrap_or_default(),
                ))?;
                target.row[name] = patch.proposed_value.clone();
            }
            "type_details.publication_numbers"
            | "type_details.publication_versions"
            | "type_details.funding_events" => {
                target.row["type_details"][&name[13..]] = patch.proposed_value.clone();
                specifications::validate_details(
                    tx,
                    target.row["type"].as_str().ok_or_else(conflict)?,
                    &target.row["type_details"],
                    None,
                    false,
                )
                .await?;
            }
            _ => apply_patch(target.kind, &mut target.row, &patch)?,
        }
        if name == "type_details.venue" {
            target.row["venue"] = patch.proposed_value.clone();
        }
        target.record_choice(tx, &patch, source).await?;
    }
    Ok(())
}

async fn combine_contributions(
    tx: &mut PgTx<'_>,
    kind: Target,
    kept: i64,
    keys: &[i64],
) -> Result<()> {
    let (column, other) = match kind {
        Target::Achievement => ("achievement_id", "scholar_id"),
        Target::Scholar => ("scholar_id", "achievement_id"),
    };
    let sql=format!("WITH groups AS (SELECT (array_agg(id ORDER BY ({column}=$1) DESC,id))[1] keeper,array_agg(id) members
        FROM contributions WHERE {column}=ANY($2) AND status='confirmed' GROUP BY {other},role_code HAVING count(*)>1),
        combined AS (UPDATE contributions c SET evidence=coalesce((SELECT jsonb_agg(item ORDER BY link.id)
            FROM contributions link CROSS JOIN LATERAL jsonb_array_elements(link.evidence) item WHERE link.id=ANY(g.members)),'[]'),
            version=version+1,updated_at=now() FROM groups g WHERE c.id=g.keeper RETURNING c.id)
        DELETE FROM contributions c USING groups g WHERE c.id=ANY(g.members) AND c.id<>g.keeper");
    sqlx::query(&sql)
        .bind(kept)
        .bind(keys)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    let sql = format!(
        "UPDATE contributions SET {column}=$1,version=version+1,updated_at=now() WHERE {column}=ANY($2) AND {column}<>$1"
    );
    sqlx::query(&sql)
        .bind(kept)
        .bind(keys)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    Ok(())
}

async fn merge_works(
    tx: &mut PgTx<'_>,
    target: &Correction<'_>,
    kept: i64,
    keys: &[i64],
    absorbed: &[Uuid],
) -> Result<()> {
    sqlx::query("UPDATE achievements SET publication_status='merged',merged_into_id=$1,version=version+1,updated_at=now() WHERE id=ANY($2) AND id<>$1")
        .bind(kept).bind(keys).execute(&mut **tx).await.map_err(db)?;
    let ids: Vec<_> = absorbed.iter().copied().map(AchievementId).collect();
    target
        .admin
        .state
        .tx_services
        .achievement_lineage
        .merge_sources_and_relations(tx, AchievementId(target.id), &ids)
        .await?;
    sqlx::query("INSERT INTO achievement_classifications(achievement_id,topic_id,mapping_id,mapping_version,source_label,confirmed_by_human)
        SELECT DISTINCT ON (topic_id) $1,topic_id,mapping_id,mapping_version,source_label,confirmed_by_human FROM achievement_classifications
        WHERE achievement_id=ANY($2) AND achievement_id<>$1 ORDER BY topic_id,confirmed_by_human DESC,id
        ON CONFLICT(achievement_id,topic_id) DO UPDATE SET confirmed_by_human=achievement_classifications.confirmed_by_human OR EXCLUDED.confirmed_by_human")
        .bind(kept).bind(keys).execute(&mut **tx).await.map_err(db)?;
    sqlx::query("DELETE FROM achievement_classifications WHERE achievement_id=ANY($1) AND achievement_id<>$2").bind(keys).bind(kept).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

fn aliases(name: &str, rows: &[Value]) -> Vec<String> {
    let mut seen = HashSet::from([normalize_name(name)]);
    let mut result = Vec::new();
    for row in rows {
        for alias in row["aliases"]
            .as_array()
            .into_iter()
            .flatten()
            .chain([&row["name"]])
            .filter_map(Value::as_str)
        {
            if seen.insert(normalize_name(alias)) {
                result.push(alias.to_owned());
            }
        }
    }
    result
}

async fn merge_people(
    tx: &mut PgTx<'_>,
    target: &mut Correction<'_>,
    kept: i64,
    keys: &[i64],
    rows: &[Value],
) -> Result<()> {
    target.row["aliases"] = json!(aliases(
        target.row["name"].as_str().ok_or_else(conflict)?,
        rows
    ));
    let topics:Vec<Uuid>=sqlx::query_scalar("SELECT t.public_id FROM scholars s CROSS JOIN LATERAL unnest(s.display_topic_ids) WITH ORDINALITY topic(id,pos)
        JOIN topics t ON t.public_id=topic.id AND t.active WHERE s.id=ANY($1) GROUP BY t.public_id ORDER BY bool_or(s.id=$2) DESC,min(pos),t.public_id LIMIT 20")
        .bind(keys).bind(kept).fetch_all(&mut **tx).await.map_err(db)?;
    target.row["display_topic_ids"] = json!(topics);
    sqlx::query("UPDATE scholars SET publication_status='merged',merged_into_id=$1,orcid=NULL,version=version+1,updated_at=now() WHERE id=ANY($2) AND id<>$1")
        .bind(kept).bind(keys).execute(&mut **tx).await.map_err(db)?;
    sqlx::query("UPDATE scholar_source_mappings SET scholar_id=$1,updated_at=now() WHERE scholar_id=ANY($2) AND scholar_id<>$1")
        .bind(kept).bind(keys).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

pub async fn merge_achievements(admin: AdminWrite, input: StrictJson<Merge>) -> Reply {
    merge(admin, input, Target::Achievement).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourcePartition {
    source_record_ids: Vec<Uuid>,
    achievement_spec: AchievementSpec,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitAchievement {
    expected_version: i64,
    source_partitions: Vec<SourcePartition>,
    field_choices: Choices,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContributionPartition {
    source_person_mapping_ids: Vec<Uuid>,
    contribution_ids: Vec<Uuid>,
    scholar_spec: ScholarSpec,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitScholar {
    expected_version: i64,
    contribution_partitions: Vec<ContributionPartition>,
    retained_partition: usize,
    reason: String,
}

fn complete<'a>(all: Vec<Uuid>, groups: impl Iterator<Item = &'a Vec<Uuid>>) -> Result<()> {
    let mut remaining: HashSet<_> = all.into_iter().collect();
    for group in groups {
        check(group.len() <= 10000 && group.iter().all(|id| remaining.remove(id)))?;
    }
    check(remaining.is_empty())
}

async fn redistribute(tx: &mut PgTx<'_>, key: i64, new_key: i64, sources: &[Uuid]) -> Result<()> {
    sqlx::query("INSERT INTO contributions(achievement_id,scholar_id,raw_name,source_author_key,role_code,author_order,affiliation_org_id,raw_affiliation,status,evidence)
        SELECT $2,c.scholar_id,c.raw_name,c.source_author_key,c.role_code,c.author_order,c.affiliation_org_id,c.raw_affiliation,c.status,matched.proof
        FROM contributions c CROSS JOIN LATERAL (SELECT jsonb_agg(item) proof FROM jsonb_array_elements(c.evidence) item
            WHERE item->>'source_record_id'=ANY($3::uuid[]::text[])) matched
        WHERE c.achievement_id=$1 AND matched.proof IS NOT NULL")
        .bind(key).bind(new_key).bind(sources).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}

async fn split_choices(
    tx: &mut PgTx<'_>,
    target: &Correction<'_>,
    body: &Value,
    choices: Choices,
    partitions: &[AchievementSplitPartition],
) -> Result<()> {
    check(choices.len() <= 100)?;
    for (name, choice) in choices {
        let record = match &choice {
            Choice::Source {
                source_record_id, ..
            } => Some(*source_record_id),
            Choice::Manual { .. } => None,
        };
        let (mut patch, source) = resolve_choice(
            tx,
            Target::Achievement,
            &[target.id],
            name,
            choice,
            target.reason,
        )
        .await?;
        let mut found = false;
        for (index, partition) in partitions.iter().enumerate() {
            let row = &body["source_partitions"][index]["achievement_spec"];
            if record.is_some_and(|id| !partition.source_record_ids.contains(&id))
                || field(row, &patch.field_name) != &patch.proposed_value
            {
                continue;
            }
            let mut replacement = Correction {
                kind: Target::Achievement,
                id: partition.replacement_id.0,
                row: row.clone(),
                admin: target.admin,
                reason: target.reason,
            };
            patch.current_value = field(row, &patch.field_name).clone();
            apply_patch(Target::Achievement, &mut replacement.row, &patch)?;
            replacement.record_choice(tx, &patch, source).await?;
            found = true;
        }
        check(found)?;
    }
    Ok(())
}

pub async fn split_achievement(
    admin: AdminWrite,
    Id(id): Id,
    StrictJson(input, body): StrictJson<SplitAchievement>,
) -> Reply {
    let operation = "split_achievement";
    let version = input.expected_version;
    text(&input.reason, 1000)?;
    let groups = &input.source_partitions;
    check(
        groups.len() >= 2
            && groups
                .iter()
                .all(|group| !group.source_record_ids.is_empty()),
    )?;
    admin.run(operation,Some(id),&body,async |tx| {
        let row=lock_target(tx,admin.actor,Target::Achievement,id,version).await?;
        eligible(&row)?;
        let key=row["id"].as_i64().ok_or_else(conflict)?;
        let sources=sqlx::query_scalar("SELECT public_id FROM source_records WHERE achievement_id=$1 ORDER BY id FOR UPDATE").bind(key).fetch_all(&mut **tx).await.map_err(db)?;
        complete(sources,groups.iter().map(|group|&group.source_record_ids))?;
        let ids:Vec<_>=groups.iter().map(|_|Uuid::new_v4()).collect();
        sqlx::query("UPDATE achievements SET publication_status='split',split_into_ids=$2,version=version+1,updated_at=now() WHERE id=$1")
            .bind(key).bind(&ids).execute(&mut **tx).await.map_err(db)?;
        let mut partitions=Vec::new();
        let mut published=Vec::new();
        for (group,&replacement) in groups.iter().zip(&ids){
            let sources=&group.source_record_ids;
            let (new_key,visible)=specifications::replacement(tx,&row,replacement,sources,&group.achievement_spec).await?;
            redistribute(tx,key,new_key,sources).await?;
            if visible {published.push(replacement);}
            partitions.push(AchievementSplitPartition{replacement_id:AchievementId(replacement),source_record_ids:sources.clone()});
        }
        let target=Correction{kind:Target::Achievement,id,row,admin:&admin,reason:&input.reason};
        split_choices(tx,&target,&body,input.field_choices,&partitions).await?;
        sqlx::query("UPDATE contributions c SET status='unresolved',scholar_id=NULL,version=version+1,updated_at=now()
            WHERE achievement_id=$1 AND status='confirmed' AND NOT EXISTS(SELECT FROM jsonb_array_elements(c.evidence) item
                JOIN source_records r ON r.public_id::text=item->>'source_record_id' WHERE r.achievement_id=$1)")
            .bind(key).execute(&mut **tx).await.map_err(db)?;
        admin.state.tx_services.achievement_lineage.split_sources_and_relations(tx,AchievementId(id),&partitions).await?;
        let payload=json!({"original_id":id,"replacement_ids":ids});
        publish_change(tx,Target::Achievement,id,version+1,event_type::ACHIEVEMENT_SPLIT,PRIORITY_VISIBILITY_TIGHTEN,payload.clone()).await?;
        for replacement in published {emit(tx,Target::Achievement,replacement,PRIORITY_NORMAL,false).await?;}
        split_result(tx,&target,operation,version,payload,&body).await
    }).await
}

async fn split_result(
    tx: &mut PgTx<'_>,
    target: &Correction<'_>,
    operation: &str,
    version: i64,
    mut result: Value,
    body: &Value,
) -> Result<Value> {
    let change = target
        .admin
        .audit(
            tx,
            operation,
            (target.kind.kind(), target.id),
            version,
            target.reason,
            json!({"partition_plan":body,"replacement_ids":result["replacement_ids"]}),
        )
        .await?;
    result["change_id"] = json!(change);
    result["public_visibility_version"] = json!(version + 1);
    Ok(result)
}

impl SplitScholar {
    fn validate(&self) -> Result<()> {
        let groups = &self.contribution_partitions;
        check(
            groups.len() >= 2
                && self.retained_partition < groups.len()
                && groups.iter().all(|group| {
                    !group.contribution_ids.is_empty()
                        || !group.source_person_mapping_ids.is_empty()
                }),
        )
    }
}

async fn partition_mappings(
    tx: &mut PgTx<'_>,
    key: i64,
    groups: &[ContributionPartition],
    ids: Option<&SourcePersonMappingIds>,
) -> Result<HashMap<Uuid, (i64, String)>> {
    let rows:Vec<(i64,Uuid,String)>=sqlx::query_as("SELECT m.source_id,d.public_id,m.external_author_key
        FROM scholar_source_mappings m JOIN data_sources d ON d.id=m.source_id
        WHERE m.scholar_id=$1 AND m.status='active' ORDER BY m.source_id,m.external_author_key FOR UPDATE OF m")
        .bind(key).fetch_all(&mut **tx).await.map_err(db)?;
    let mut mappings = HashMap::new();
    for (source, public, author) in rows {
        let id = ids
            .and_then(|index| index.0.get(&(public, author.clone())).copied())
            .unwrap_or_else(|| source_person_mapping_id(public, &author));
        check(mappings.insert(id, (source, author)).is_none())?;
    }
    complete(
        mappings.keys().copied().collect(),
        groups.iter().map(|group| &group.source_person_mapping_ids),
    )?;
    Ok(mappings)
}

pub async fn split_scholar(
    admin: AdminWrite,
    Id(id): Id,
    mapping_ids: Option<Extension<SourcePersonMappingIds>>,
    StrictJson(input, body): StrictJson<SplitScholar>,
) -> Reply {
    let operation = "split_scholar";
    let version = input.expected_version;
    text(&input.reason, 1000)?;
    input.validate()?;
    let groups = &input.contribution_partitions;
    admin.run(operation,Some(id),&body,async |tx| {
        let row=lock_target(tx,admin.actor,Target::Scholar,id,version).await?;
        eligible(&row)?;
        let key=row["id"].as_i64().ok_or_else(conflict)?;
        check_ownership(tx,&[key],key).await?;
        let links:Vec<(Uuid,i64,bool)>=sqlx::query_as("SELECT c.public_id,a.id,a.publication_status='published' FROM contributions c JOIN achievements a ON a.id=c.achievement_id
            WHERE c.scholar_id=$1 AND c.status='confirmed' ORDER BY a.id,c.id FOR UPDATE OF a,c")
            .bind(key).fetch_all(&mut **tx).await.map_err(db)?;
        complete(links.iter().map(|link|link.0).collect(),groups.iter().map(|group|&group.contribution_ids))?;
        let mappings=partition_mappings(tx,key,groups,mapping_ids.as_deref()).await?;
        let published:HashSet<_>=links.iter().filter(|link|link.2).map(|link|link.0).collect();
        let scope=row["data_scope"].as_str().ok_or_else(conflict)?;
        let mut ids=Vec::new();
        for (index,group) in groups.iter().enumerate(){
            specifications::validate_scholar(tx,&group.scholar_spec).await?;
            if index==input.retained_partition {continue;}
            let visible=group.contribution_ids.iter().any(|link|published.contains(link));
            let (new_key,new_id)=specifications::insert_scholar(tx,&group.scholar_spec,scope,visible).await?;
            sqlx::query("UPDATE contributions SET scholar_id=$1,version=version+1,updated_at=now() WHERE public_id=ANY($2) AND scholar_id=$3")
                .bind(new_key).bind(&group.contribution_ids).bind(key).execute(&mut **tx).await.map_err(db)?;
            for mapping in &group.source_person_mapping_ids {
                let (source,author)=&mappings[mapping];
                sqlx::query("UPDATE scholar_source_mappings SET scholar_id=$1,updated_at=now() WHERE source_id=$2 AND external_author_key=$3 AND scholar_id=$4")
                    .bind(new_key).bind(source).bind(author).bind(key).execute(&mut **tx).await.map_err(db)?;
            }
            if visible {emit(tx,Target::Scholar,new_id,PRIORITY_NORMAL,false).await?;}
            ids.push(new_id);
        }
        sqlx::query("UPDATE scholars s SET version=version+1,updated_at=now(),ordered_achievement_ids=ARRAY(
            SELECT item FROM unnest(s.ordered_achievement_ids) WITH ORDINALITY ordered(item,pos) WHERE EXISTS(
                SELECT FROM contributions c JOIN achievements a ON a.id=c.achievement_id WHERE c.scholar_id=s.id AND c.status='confirmed' AND a.public_id=item) ORDER BY pos)
            WHERE s.id=$1").bind(key).execute(&mut **tx).await.map_err(db)?;
        emit(tx,Target::Scholar,id,PRIORITY_VISIBILITY_TIGHTEN,false).await?;
        let affected:Vec<_>=links.iter().filter(|link|link.2).map(|link|link.1).collect();
        let works:Vec<Uuid>=sqlx::query_scalar("UPDATE achievements SET version=version+1,updated_at=now() WHERE id=ANY($1) RETURNING public_id")
            .bind(&affected).fetch_all(&mut **tx).await.map_err(db)?;
        for work in works {emit(tx,Target::Achievement,work,PRIORITY_VISIBILITY_TIGHTEN,false).await?;}
        let target=Correction{kind:Target::Scholar,id,row,admin:&admin,reason:&input.reason};
        split_result(tx,&target,operation,version,json!({"original_id":id,"replacement_ids":ids}),&body).await
    }).await
}

pub async fn merge_scholars(admin: AdminWrite, input: StrictJson<Merge>) -> Reply {
    merge(admin, input, Target::Scholar).await
}

async fn merge(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<Merge>,
    kind: Target,
) -> Reply {
    let (operation, event, table) = match kind {
        Target::Achievement => (
            "merge_achievements",
            event_type::ACHIEVEMENT_MERGED,
            "achievements",
        ),
        Target::Scholar => ("merge_scholars", event_type::SCHOLAR_MERGED, "scholars"),
    };
    let id = input.survivor_id;
    text(&input.reason, 1000)?;
    let ids = participants(id, &input.absorbed_ids, &input.expected_versions)?;
    let version = input.expected_versions[&id];
    admin.run(operation,Some(id),&body,async |tx| {
        let sql=format!("SELECT public_id,to_jsonb(item) FROM {table} item WHERE public_id=ANY($1) ORDER BY id FOR UPDATE");
        let locked:Vec<(Uuid,Value)>=sqlx::query_as(&sql).bind(&ids).fetch_all(&mut **tx).await.map_err(db)?;
        if locked.len()!=ids.len(){return Err(conflict());}
        let mut rows=Vec::new();
        let mut keys=Vec::new();
        let mut kept=None;
        for (public,mut row) in locked {
            eligible(&row)?;
            if row["version"]!=input.expected_versions[&public]{return Err(conflict());}
            recuse(tx,admin.actor,public).await?;
            if row["type"]=="paper" {
                let doi=&row["type_details"]["doi"];
                if !doi.is_null() && !row["doi"].is_null() && *doi!=row["doi"] {return Err(conflict());}
                if row["doi"].is_null() {row["doi"]=doi.clone();}
                if row["type_details"]["venue"].is_null() {row["type_details"]["venue"]=row["venue"].clone();}
            }
            let key=row["id"].as_i64().ok_or_else(conflict)?;
            if public==id {kept=Some((key,row.clone()));}
            keys.push(key);
            rows.push(row);
        }
        let (key,mut row)=kept.ok_or_else(conflict)?;
        if kind==Target::Scholar {check_ownership(tx,&keys,key).await?;}
        reconcile(kind,&mut row,&rows,&input.field_choices)?;
        let mut target=Correction{kind,id,row,admin:&admin,reason:&input.reason};
        select_fields(tx,&mut target,&ids,input.field_choices).await?;
        match kind {
            Target::Achievement=>merge_works(tx,&target,key,&keys,&input.absorbed_ids).await?,
            Target::Scholar=>merge_people(tx,&mut target,key,&keys,&rows).await?,
        }
        combine_contributions(tx,kind,key,&keys).await?;
        target.persist(tx).await?;
        let mut result=json!({"survivor_id":id,"absorbed_ids":input.absorbed_ids});
        publish_change(tx,kind,id,version+1,event,PRIORITY_VISIBILITY_TIGHTEN,result.clone()).await?;
        let change=admin.audit(tx,operation,(kind.kind(),id),version,&input.reason,body.clone()).await?;
        result["change_id"]=json!(change);
        result["new_version"]=json!(version+1);
        result["public_visibility_version"]=json!(version+1);
        Ok(result)
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partitions_must_be_exact_and_disjoint() {
        let ids = vec![Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        for bad in [
            vec![ids[1]],
            vec![ids[1], ids[0]],
            vec![ids[1], Uuid::new_v4()],
        ] {
            assert!(complete(ids.clone(), [vec![ids[0]], bad].iter()).is_err());
        }
        assert!(complete(ids.clone(), [vec![ids[0]], ids[1..].to_vec()].iter()).is_ok());
    }

    #[test]
    fn strict_choices_and_partitions() {
        let id = Uuid::new_v4();
        assert!(serde_json::from_value::<Choice>(json!({"kind":"manual","value":"原值"})).is_err());
        assert!(
            serde_json::from_value::<Choice>(
                json!({"kind":"source","source_record_id":id,"source_version":1,"extra":true})
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<SourcePartition>(
                json!({"source_record_ids":[id],"field_choices":{}})
            )
            .is_err()
        );
        let group = json!({"contribution_ids":[id],"source_person_mapping_ids":[],"scholar_spec":{"name":"张","aliases":[],"biography":"","topic_ids":[],"source_author_key":null,"orcid":null,"evidence":[]}});
        let mut request:SplitScholar=serde_json::from_value(json!({"contribution_partitions":[group,group],"retained_partition":2,"expected_version":1,"reason":"拆分"})).unwrap();
        assert!(request.validate().is_err());
        request.retained_partition = 1;
        assert!(request.validate().is_ok());
        request.contribution_partitions[0].contribution_ids.clear();
        assert!(request.validate().is_err());
    }

    #[test]
    fn no_choice_bypasses_identity_scope_or_state() {
        let row = json!({"type":"paper","title":"论文","data_scope":"real","doi":"10.1/a","type_details":{"venue":"期刊"}});
        let empty = Choices::new();
        assert!(
            reconcile(
                Target::Achievement,
                &mut row.clone(),
                std::slice::from_ref(&row),
                &empty
            )
            .is_ok()
        );
        for (name, value) in [
            ("doi", "10.1/b"),
            ("data_scope", "simulated"),
            ("type", "award"),
            ("title", "另一篇"),
        ] {
            let mut other = row.clone();
            other[name] = json!(value);
            assert!(reconcile(Target::Achievement, &mut row.clone(), &[other], &empty).is_err());
        }
        let mut other = row.clone();
        other["type_details"]["venue"] = json!("另一刊");
        assert!(reconcile(Target::Achievement, &mut row.clone(), &[other], &empty).is_err());
        for status in ["merged", "split", "candidate", "rejected", "pending_review"] {
            assert!(eligible(&json!({"publication_status":status})).is_err());
        }
    }

    #[test]
    fn aliases_include_unretained_names_once() {
        let rows = [
            json!({"name":"Li Li","aliases":[" LI  Li ","小李"]}),
            json!({"name":"李莉","aliases":["小李","李莉"]}),
        ];
        assert_eq!(aliases("li li", &rows), ["小李", "李莉"]);
    }
}
