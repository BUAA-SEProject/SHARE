use crate::common::*;
use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use share_core::AppState;
use share_domain::outbox_events::{PRIORITY_NORMAL, object_kind};
use share_storage::PgTx;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    q: Option<String>,
    status: Option<String>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

const ORGANIZATION:&str="SELECT jsonb_build_object('id',o.public_id,'name',o.canonical_name,'version',o.version,
    'source_mappings',COALESCE((SELECT jsonb_agg(jsonb_build_object('source_id',s.public_id,'source_name',s.name,
    'source_organization_key',m.external_org_key,'evidence',m.evidence) ORDER BY s.id,m.external_org_key)
    FROM organization_source_mappings m JOIN data_sources s ON s.id=m.source_id
    WHERE m.organization_id=o.id AND m.confirmed),'[]'::jsonb))";

pub async fn get_organization(
    State(state): State<AppState>,
    Auth(context): Auth,
    Id(id): Id,
) -> Result<Json<Value>> {
    context.require_admin()?;
    let sql = format!(
        "{ORGANIZATION} || jsonb_build_object(
        'aliases', o.aliases, 'country_code', o.country_code,
        'email_domains', coalesce((
            SELECT jsonb_agg(jsonb_build_object(
                'domain', d.domain, 'public_basis', d.public_basis,
                'verified_at', d.verified_at, 'status', d.status
            ) ORDER BY d.domain)
            FROM organization_email_domains d WHERE d.organization_id=o.id
        ), '[]')) FROM organizations o WHERE o.public_id=$1"
    );
    sqlx::query_scalar(&sql)
        .bind(id)
        .fetch_one(&state.pool)
        .await
        .map(Json)
        .map_err(db)
}

pub async fn search_organizations(
    State(state): State<AppState>,
    Filters(query): Filters<Search>,
) -> Result<Json<Value>> {
    let term = query.q.unwrap_or_default();
    check(term.chars().count() <= 200)?;
    let status = match query.status.as_deref() {
        None | Some("active") => "active",
        Some("merged") => "merged",
        _ => return Err(invalid("字段不符合约定")),
    };
    let page = Page::new(query.page_size, query.cursor)?;
    let term = normalize_name(&term);
    // 名称和别名分开查，避免别名匹配使名称的 trigram 索引失效。
    let selection = if term.is_empty() {
        if status == "active" {
            String::new()
        } else {
            "AND o.id IN (SELECT merged_into_id FROM organizations WHERE status='merged')".into()
        }
    } else {
        format!(
            "AND o.id IN (
            SELECT coalesce(merged_into_id,id) FROM organizations
            WHERE status='{status}' AND (normalized_name ILIKE $3 OR lower(canonical_name) ILIKE $3)
            UNION ALL
            SELECT coalesce(merged_into_id,id) FROM organizations
            WHERE status='{status}' AND cardinality(aliases)>0 AND EXISTS (
                SELECT FROM unnest(aliases) alias
                WHERE regexp_replace(alias,'[[:space:]]+',' ','g') ILIKE $3))"
        )
    };
    let sql = format!(
        "{ORGANIZATION},count(*) OVER () FROM organizations o
        WHERE o.status='active' {selection} ORDER BY o.normalized_name,o.id LIMIT $1 OFFSET $2"
    );
    let mut rows = sqlx::query_as(&sql).bind(page.size).bind(page.offset);
    if !term.is_empty() {
        let escaped = term
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        rows = rows.bind(format!("%{escaped}%"));
    }
    let rows = rows.fetch_all(&state.pool).await.map_err(db)?;
    Ok(page.response(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    source_id: Uuid,
    source_name: String,
    source_organization_key: String,
    evidence: Vec<Evidence>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Domain {
    domain: String,
    public_basis: String,
    verified_at: DateTime<Utc>,
    status: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OrganizationSpec {
    name: String,
    aliases: Vec<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    country_code: Option<String>,
    source_mappings: Vec<Mapping>,
    #[serde(default)]
    email_domains: Vec<Domain>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    #[serde(default, deserialize_with = "optional_id")]
    organization_id: Option<Uuid>,
    organization_spec: OrganizationSpec,
    expected_version: i64,
    reason: String,
}

fn optional_id<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Uuid>, D::Error> {
    Uuid::deserialize(input).map(Some)
}

pub async fn save_organization(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<Save>,
) -> Reply {
    let operation = "save_organization";
    admin
        .run(operation, input.organization_id, &body, async |tx| {
            save(tx, &admin, operation, &input).await
        })
        .await
}

fn mapping_evidence(supplied: &[Evidence]) -> Vec<Evidence> {
    let mut items = Vec::new();
    for item in supplied {
        if !items.contains(item) {
            items.push(item.clone());
            if items.len() == 5 {
                break;
            }
        }
    }
    items
}

async fn save(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    operation: &str,
    input: &Save,
) -> Result<Value> {
    check_version(input.organization_id, input.expected_version)?;
    text(&input.reason, 1000)?;
    let spec = &input.organization_spec;
    text(&spec.name, 240)?;
    check(
        spec.aliases.len() <= 50
            && spec.source_mappings.len() <= 100
            && spec.email_domains.len() <= 50,
    )?;
    for alias in &spec.aliases {
        text(alias, 300)?;
    }
    if let Some(country) = &spec.country_code {
        check(country.len() == 2 && country.bytes().all(|byte| byte.is_ascii_uppercase()))?;
    }
    let name = spec.name.trim();
    let renamed = if let Some(id) = input.organization_id {
        sqlx::query_scalar::<_,bool>("SELECT canonical_name<>$2 FROM organizations WHERE public_id=$1 AND version=$3 FOR UPDATE")
            .bind(id).bind(name).bind(input.expected_version).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(conflict)?
    } else {
        false
    };
    let mut query=if input.organization_id.is_some(){
            sqlx::query_as("UPDATE organizations SET canonical_name=$1,normalized_name=$2,aliases=$3,country_code=$4,
                version=version+1,updated_at=now() WHERE public_id=$5 AND version=$6 AND status='active' RETURNING id,public_id")
        }else{
            sqlx::query_as("INSERT INTO organizations(canonical_name,normalized_name,aliases,country_code) VALUES($1,$2,$3,$4) RETURNING id,public_id")
        }.bind(name).bind(normalize_name(name)).bind(&spec.aliases).bind(&spec.country_code);
    if let Some(id) = input.organization_id {
        query = query.bind(id).bind(input.expected_version);
    }
    let (org, id): (i64, Uuid) = query
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?
        .ok_or_else(conflict)?;
    for mapping in &spec.source_mappings {
        text(&mapping.source_name, 300)?;
        text(&mapping.source_organization_key, 240)?;
        let items = mapping_evidence(&mapping.evidence);
        evidence(tx, &items).await?;
        let source: i64 = sqlx::query_scalar("SELECT id FROM data_sources WHERE public_id=$1")
            .bind(mapping.source_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db)?
            .ok_or_else(|| invalid("来源不存在"))?;
        let saved=sqlx::query("INSERT INTO organization_source_mappings(source_id,external_org_key,organization_id,evidence)
                VALUES($1,$2,$3,$4) ON CONFLICT(source_id,external_org_key) DO UPDATE SET confirmed=true,
                evidence=excluded.evidence WHERE organization_source_mappings.organization_id=excluded.organization_id")
                .bind(source).bind(&mapping.source_organization_key).bind(org).bind(json!(items)).execute(&mut **tx).await.map_err(db)?;
        if saved.rows_affected() != 1 {
            return Err(conflict());
        }
    }
    if renamed {
        let affected = related_works(tx, &[org]).await?;
        publish_works(tx, &affected, &[id]).await?;
    }
    let mut domains = HashSet::new();
    for item in &spec.email_domains {
        let domain = item.domain.trim().to_lowercase();
        check(
            (3..=253).contains(&domain.chars().count())
                && !domain.contains(char::is_whitespace)
                && domains.insert(domain.clone()),
        )?;
        text(&item.public_basis, 1000)?;
        check(matches!(item.status.as_str(), "active" | "revoked"))?;
        sqlx::query("INSERT INTO organization_email_domains(organization_id,domain,public_basis,verified_at,verified_by_account_id,status)
                VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(organization_id,domain) DO UPDATE SET public_basis=excluded.public_basis,
                verified_at=excluded.verified_at,verified_by_account_id=excluded.verified_by_account_id,status=excluded.status,updated_at=now()")
                .bind(org).bind(domain).bind(&item.public_basis).bind(item.verified_at).bind(admin.actor).bind(&item.status).execute(&mut **tx).await.map_err(db)?;
    }
    admin
        .audit(
            tx,
            operation,
            (object_kind::ORGANIZATION, id),
            input.expected_version,
            &input.reason,
            json!({"domains":domains}),
        )
        .await?;
    let sql = format!("{ORGANIZATION} FROM organizations o WHERE o.id=$1");
    sqlx::query_scalar(&sql)
        .bind(org)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Merge {
    organization_ids: Vec<Uuid>,
    survivor_id: Uuid,
    expected_versions: HashMap<Uuid, i64>,
    reason: String,
}

impl Merge {
    fn participants(&self) -> Result<Vec<Uuid>> {
        text(&self.reason, 1000)?;
        participants(
            self.survivor_id,
            &self.organization_ids,
            &self.expected_versions,
        )
    }
}

#[derive(sqlx::FromRow)]
struct Organization {
    id: i64,
    public_id: Uuid,
    canonical_name: String,
    aliases: Vec<String>,
    version: i64,
}

async fn migrate_domains(tx: &mut PgTx<'_>, survivor: i64, absorbed: &[i64]) -> Result<Value> {
    let history=sqlx::query_scalar("SELECT COALESCE(jsonb_agg(to_jsonb(d)),'[]') FROM organization_email_domains d WHERE organization_id=$1 OR organization_id=ANY($2)")
        .bind(survivor).bind(absorbed).fetch_one(&mut **tx).await.map_err(db)?;
    sqlx::query("WITH ranked AS (SELECT id,row_number() OVER (PARTITION BY domain ORDER BY (status='active') DESC,verified_at DESC,id) AS position
        FROM organization_email_domains WHERE organization_id=$1 OR organization_id=ANY($2))
        DELETE FROM organization_email_domains d USING ranked r WHERE d.id=r.id AND r.position>1")
        .bind(survivor).bind(absorbed).execute(&mut **tx).await.map_err(db)?;
    sqlx::query("UPDATE organization_email_domains SET organization_id=$1,updated_at=now() WHERE organization_id=ANY($2)")
        .bind(survivor).bind(absorbed).execute(&mut **tx).await.map_err(db)?;
    Ok(history)
}

async fn migrate_relations(
    tx: &mut PgTx<'_>,
    survivor: i64,
    absorbed: &[i64],
    organizations: &[Uuid],
) -> Result<()> {
    let affected = related_works(tx, absorbed).await?;
    sqlx::query("UPDATE contributions SET affiliation_org_id=$1,version=version+1,updated_at=now() WHERE affiliation_org_id=ANY($2)")
        .bind(survivor).bind(absorbed).execute(&mut **tx).await.map_err(db)?;
    sqlx::query(
        "UPDATE achievement_organizations SET organization_id=$1 WHERE organization_id=ANY($2)",
    )
    .bind(survivor)
    .bind(absorbed)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    sqlx::query("WITH groups AS (SELECT min(id) keeper,array_agg(id) members,bool_or(confirmed) confirmed
        FROM achievement_organizations WHERE organization_id=$1 AND achievement_id=ANY($2)
        GROUP BY achievement_id,role_code,occurred_on HAVING count(*)>1),
        combined AS (UPDATE achievement_organizations keep SET confirmed=g.confirmed,evidence=COALESCE((SELECT jsonb_agg(item ORDER BY rel.id)
        FROM achievement_organizations rel CROSS JOIN LATERAL jsonb_array_elements(rel.evidence) item WHERE rel.id=ANY(g.members)),'[]')
        FROM groups g WHERE keep.id=g.keeper RETURNING keep.id)
        DELETE FROM achievement_organizations rel USING groups g WHERE rel.id=ANY(g.members) AND rel.id<>g.keeper")
        .bind(survivor).bind(&affected).execute(&mut **tx).await.map_err(db)?;
    publish_works(tx, &affected, organizations).await
}

async fn related_works(tx: &mut PgTx<'_>, organizations: &[i64]) -> Result<Vec<i64>> {
    sqlx::query_scalar(
        "SELECT achievement_id FROM achievement_organizations WHERE organization_id=ANY($1)
        UNION SELECT achievement_id FROM contributions WHERE affiliation_org_id=ANY($1)",
    )
    .bind(organizations)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)
}

async fn publish_works(tx: &mut PgTx<'_>, affected: &[i64], organizations: &[Uuid]) -> Result<()> {
    let changes: Vec<(Uuid, i64, Value)> = sqlx::query_as("WITH changed AS (UPDATE achievements SET version=version+1,updated_at=now()
        WHERE id=ANY($1) RETURNING public_id,version,publication_status,data_scope,type,statistical_year)
        SELECT public_id,version,jsonb_build_object('data_scope',data_scope,'achievement_type',type,
        'statistical_year',statistical_year,'affected_org_ids',$2::uuid[]) FROM changed WHERE publication_status='published'")
        .bind(affected).bind(organizations).fetch_all(&mut **tx).await.map_err(db)?;
    if changes.is_empty() {
        return Ok(());
    }
    const CONSUMERS: &[share_domain::OutboxConsumer] = &[
        share_domain::OutboxConsumer::SearchProjector,
        share_domain::OutboxConsumer::StatsProjector,
    ];
    for chunk in changes.chunks(2_000) {
        let inputs: Vec<share_storage::OutboxEventInput<'_>> = chunk
            .iter()
            .map(|(id, version, payload)| share_storage::OutboxEventInput {
                object_kind: share_domain::outbox_events::object_kind::ACHIEVEMENT,
                object_public_id: *id,
                object_version: *version,
                event_type: share_domain::outbox_events::event_type::ACHIEVEMENT_UPSERTED,
                priority: PRIORITY_NORMAL,
                payload: payload.clone(),
                consumers: CONSUMERS,
            })
            .collect();
        share_storage::publish_outbox_batch_in_tx(tx, &inputs).await?;
    }
    Ok(())
}

pub async fn merge_organizations(
    admin: AdminWrite,
    StrictJson(input, body): StrictJson<Merge>,
) -> Reply {
    let operation = "merge_organizations";
    admin
        .run(operation, Some(input.survivor_id), &body, async |tx| {
            merge(tx, &admin, operation, &input).await
        })
        .await
}

async fn merge(
    tx: &mut PgTx<'_>,
    admin: &AdminWrite,
    operation: &str,
    input: &Merge,
) -> Result<Value> {
    let ids = input.participants()?;
    let rows: Vec<Organization> = sqlx::query_as(
        "SELECT id,public_id,canonical_name,aliases,version FROM organizations
            WHERE public_id=ANY($1) AND status='active' ORDER BY id FOR UPDATE",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    if rows.len() != ids.len()
        || rows
            .iter()
            .any(|row| row.version != input.expected_versions[&row.public_id])
    {
        return Err(conflict());
    }
    let survivor = rows
        .iter()
        .find(|row| row.public_id == input.survivor_id)
        .ok_or_else(conflict)?;
    let mut seen = HashSet::from([normalize_name(&survivor.canonical_name)]);
    let mut aliases = Vec::new();
    let mut absorbed = Vec::new();
    for row in &rows {
        if row.id != survivor.id {
            absorbed.push(row.id);
        }
        for alias in row.aliases.iter().chain([&row.canonical_name]) {
            if seen.insert(normalize_name(alias)) {
                aliases.push(alias.clone());
            }
        }
    }
    sqlx::query(
        "UPDATE organizations SET aliases=$1,version=version+1,updated_at=now() WHERE id=$2",
    )
    .bind(aliases)
    .bind(survivor.id)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    sqlx::query("UPDATE organizations SET status='merged',merged_into_id=$1,version=version+1,updated_at=now() WHERE id=ANY($2)")
            .bind(survivor.id).bind(&absorbed).execute(&mut **tx).await.map_err(db)?;
    let mappings:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('organization_id',o.public_id,'source_id',s.public_id,'key',m.external_org_key)
            FROM organization_source_mappings m JOIN organizations o ON o.id=m.organization_id JOIN data_sources s ON s.id=m.source_id WHERE o.id=ANY($1)")
            .bind(&absorbed).fetch_all(&mut **tx).await.map_err(db)?;
    sqlx::query(
        "UPDATE organization_source_mappings SET organization_id=$1 WHERE organization_id=ANY($2)",
    )
    .bind(survivor.id)
    .bind(&absorbed)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    let domains = migrate_domains(tx, survivor.id, &absorbed).await?;
    migrate_relations(tx, survivor.id, &absorbed, &ids).await?;
    let change=admin.audit(tx,operation,(object_kind::ORGANIZATION,input.survivor_id),survivor.version,&input.reason,
            json!({"absorbed_ids":input.organization_ids,"expected_versions":input.expected_versions,"source_mappings":mappings,"email_domains":domains})).await?;
    Ok(
        json!({"survivor_id":input.survivor_id,"absorbed_ids":input.organization_ids,"new_version":survivor.version+1,"change_id":change,"public_visibility_version":survivor.version+1}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_mapping_keeps_five_distinct_items_at_most() {
        let proof = |i| Evidence::PublicUrl {
            url: format!("https://example.org/{i}"),
            explanation: "机构主页".into(),
        };
        let mut items = vec![proof(0)];
        for _ in 0..10 {
            items.push(proof(0));
            items = mapping_evidence(&items);
            assert_eq!(items.len(), 1);
        }
        items.extend((1..7).map(proof));
        let unique = mapping_evidence(&items);
        assert_eq!(unique.len(), 5);
        assert!(unique[4] == proof(4));
    }

    #[test]
    fn merge_requires_distinct_exact_versions() {
        let survivor = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut input = Merge {
            organization_ids: vec![other],
            survivor_id: survivor,
            expected_versions: HashMap::from([(survivor, 1)]),
            reason: "同一单位".into(),
        };
        assert!(input.participants().is_err());
        input.expected_versions.insert(other, 2);
        assert!(input.participants().is_ok());
        input.organization_ids.push(survivor);
        assert!(input.participants().is_err());
    }
}
