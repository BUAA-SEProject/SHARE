use crate::{common::*, publications::lock_target, review_cases::corrections::Correction};
use serde::Deserialize;
use serde_json::{Value, json};
use share_storage::PgTx;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Choice {
    Manual {
        value: Value,
        evidence: Vec<Evidence>,
    },
    Source {
        source_record_id: Uuid,
        source_version: i32,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetOverride {
    target_type: Target,
    target_id: Uuid,
    field_name: String,
    value_choice: Choice,
    evidence: Vec<Evidence>,
    expected_version: i64,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceVersion {
    source_record_id: Uuid,
    version: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClearOverride {
    target_type: Target,
    target_id: Uuid,
    field_name: String,
    source_record_version: SourceVersion,
    expected_version: i64,
    reason: String,
}

pub async fn clear_manual_override(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<ClearOverride>,
) -> Reply {
    let SourceVersion {
        source_record_id,
        version,
    } = input.source_record_version;
    let request = SetOverride {
        target_type: input.target_type,
        target_id: input.target_id,
        field_name: input.field_name,
        value_choice: Choice::Source {
            source_record_id,
            source_version: version,
        },
        evidence: vec![Evidence::SourceRecord {
            source_record_id,
            source_version: version,
            explanation: input.reason.clone(),
        }],
        expected_version: input.expected_version,
        reason: input.reason,
    };
    decide(admin, request, body, true).await
}

pub async fn set_manual_override(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<SetOverride>,
) -> Reply {
    decide(admin, input, body, false).await
}

pub(crate) async fn source_value(
    tx: &mut PgTx<'_>,
    kind: Target,
    targets: &[Uuid],
    field: &str,
    record: Uuid,
    version: i32,
) -> Result<(i64, Value)> {
    check(version > 0)?;
    let snapshot:Option<(i64,Option<Value>)>=sqlx::query_as("SELECT r.id, COALESCE(
        (SELECT d.field_value FROM field_decisions d WHERE d.target_type=$3 AND d.target_public_id=ANY($4)
            AND d.source_record_id=r.id AND d.value_kind='source' AND d.field_name=$5 AND d.field_value IS NOT NULL ORDER BY d.id DESC LIMIT 1),
        (SELECT s.achievement_payload->'achievement_spec' #> string_to_array($5,'.') FROM submissions s
            WHERE $3='achievement' AND s.created_achievement_id=r.achievement_id AND s.status='approved' AND s.public_id::text=r.source_record_key
            AND r.content_version=1 AND EXISTS(SELECT FROM data_sources ds WHERE ds.id=r.source_id AND ds.acquisition_method='manual_public')))
        FROM source_records r WHERE r.public_id=$1 AND r.content_version=$2 AND (
            ($3='achievement' AND EXISTS(SELECT FROM achievements a WHERE a.id=r.achievement_id AND a.public_id=ANY($4))) OR ($3='scholar' AND EXISTS(SELECT FROM scholar_source_mappings m
            JOIN scholars s ON s.id=m.scholar_id WHERE s.public_id=ANY($4) AND m.source_id=r.source_id AND m.status='active'))) FOR SHARE OF r")
        .bind(record).bind(version).bind(kind.kind()).bind(targets).bind(field)
        .fetch_optional(&mut **tx).await.map_err(db)?;
    match snapshot {
        Some((key, Some(value))) => Ok((key, value)),
        _ => Err(invalid("指定来源版本没有该对象的字段值")),
    }
}

async fn decide(admin: AdminWrite, input: SetOverride, body: Value, clear: bool) -> Reply {
    let operation = if clear {
        "clear_manual_override"
    } else {
        "set_manual_override"
    };
    let kind = input.target_type;
    let id = input.target_id;
    text(&input.reason, 1000)?;
    admin.run(operation,Some(id),&body,async |tx| {
        let row=lock_target(tx,admin.actor,kind,id,input.expected_version).await?;
        let field=&input.field_name;
        let current_value=match field.strip_prefix("type_details.") {
            Some(name)=>row["type_details"][name].clone(),
            None=>row[field].clone(),
        };
        let mut target=Correction{kind,id,row,admin:&admin,reason:&input.reason};
        if clear && !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM field_decisions WHERE target_type=$1 AND target_public_id=$2 AND field_name=$3 AND active AND value_kind='manual')")
            .bind(kind.kind()).bind(id).bind(field).fetch_one(&mut **tx).await.map_err(db)? { return Err(conflict()); }
        let (source,proposed_value)=match input.value_choice {
            Choice::Manual{value,evidence:proof}=>{
                evidence(tx,&proof).await?;
                (None,value)
            }
            Choice::Source{source_record_id,source_version}=>{
                let (key,value)=source_value(tx,kind,&[id],field,source_record_id,source_version).await?;
                (Some(key),value)
            }
        };
        let patch=FieldPatch{field_name:field.clone(),current_value,proposed_value,evidence:input.evidence};
        target.apply_decisions(tx,&[patch],source).await?;
        admin.audit(tx,operation,(kind.kind(),id),input.expected_version,&input.reason,json!({"field_name":field,"source_record_version":body["source_record_version"],"value_choice":body["value_choice"]})).await?;
        view(tx,kind,id).await
    }).await
}

async fn view(tx: &mut PgTx<'_>, kind: Target, id: Uuid) -> Result<Value> {
    let sql=match kind {
        Target::Achievement=>"SELECT jsonb_build_object('id',a.public_id,'type',a.type,'title',a.title,'statistical_year',a.statistical_year,
            'date_precision',a.date_precision,'publication_status',a.publication_status,'data_scope',a.data_scope,'version',a.version,
            'identifiers',CASE WHEN a.primary_identifier IS NULL THEN '[]'::jsonb ELSE jsonb_build_array(jsonb_build_object('value',a.primary_identifier)) END,
            'type_details',a.type_details,'keywords',a.keywords,'updated_at',a.updated_at,
            'contributions',ARRAY(SELECT jsonb_build_object('id',c.public_id,'name',c.raw_name,'role',c.role_code,'order',c.author_order,'scholar_id',s.public_id,'status',c.status)
                FROM contributions c LEFT JOIN scholars s ON s.id=c.scholar_id WHERE c.achievement_id=a.id ORDER BY c.author_order,c.id),
            'organization_relations',ARRAY(SELECT jsonb_build_object('id',r.public_id,'organization_id',o.public_id,'display_name',r.raw_organization_name,'role',r.role_code)
                FROM achievement_organizations r LEFT JOIN organizations o ON o.id=r.organization_id WHERE r.achievement_id=a.id ORDER BY r.id),
            'classifications',ARRAY(SELECT jsonb_build_object('topic_id',t.public_id,'mapping_version',c.mapping_version,'confirmed_by_human',c.confirmed_by_human)
                FROM achievement_classifications c JOIN topics t ON t.id=c.topic_id WHERE c.achievement_id=a.id ORDER BY c.id),
            'source_refs',ARRAY(SELECT jsonb_build_object('source_record_id',r.public_id,'source_version',r.content_version,'url',r.source_url)
                FROM source_records r WHERE r.achievement_id=a.id ORDER BY r.id)) FROM achievements a WHERE a.public_id=$1",
        Target::Scholar=>"SELECT jsonb_build_object('id',s.public_id,'name',s.name,'aliases',s.aliases,'biography',s.biography,'topic_ids',s.display_topic_ids,
            'status',s.publication_status,'version',s.version,'public_updated_at',s.updated_at,'ordered_achievement_ids',s.ordered_achievement_ids,'portal_version',s.version,
            'claim_state',CASE WHEN EXISTS(SELECT FROM ownership_bindings b WHERE b.scholar_id=s.id AND b.status='active') THEN 'claimed' ELSE 'unclaimed' END,
            'source_refs',ARRAY(SELECT jsonb_build_object('source_id',d.public_id,'external_author_key',m.external_author_key) FROM scholar_source_mappings m
                JOIN data_sources d ON d.id=m.source_id WHERE m.scholar_id=s.id AND m.status='active' ORDER BY d.id,m.external_author_key)) FROM scholars s WHERE s.public_id=$1",
    };
    let entity: Value = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
    let decisions:Value=sqlx::query_scalar("SELECT COALESCE(jsonb_object_agg(d.field_name,jsonb_build_object('target_type',d.target_type,'target_id',d.target_public_id,
        'field_name',d.field_name,'value',d.field_value,'source_type',d.value_kind,'source_record_version',coalesce(r.public_id::text||':'||r.content_version,'manual'),
        'decided_by',a.public_id,'version',d.version,'evidence',d.evidence)),'{}'::jsonb) FROM field_decisions d JOIN accounts a ON a.id=d.decided_by_account_id
        LEFT JOIN source_records r ON r.id=d.source_record_id WHERE d.target_type=$1 AND d.target_public_id=$2 AND d.active")
        .bind(kind.kind()).bind(id).fetch_one(&mut **tx).await.map_err(db)?;
    let mut result =
        json!({"target_type":kind,"achievement":null,"scholar":null,"field_decisions":decisions});
    result[kind.kind()] = entity;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_version_keys_and_manual_evidence_are_strict() {
        let id = Uuid::new_v4();
        assert!(
            serde_json::from_value::<SourceVersion>(
                json!({"source_record_id":id,"source_version":1})
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<Choice>(
                json!({"kind":"source","source_record_id":id,"source_version":1,"value":"伪造"})
            )
            .is_err()
        );
        assert!(serde_json::from_value::<Choice>(json!({"kind":"manual","value":"题名"})).is_err());
    }
}
