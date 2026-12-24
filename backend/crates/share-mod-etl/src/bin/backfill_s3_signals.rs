//! 在两端分别提取论文署名、合并归档并回填数据库。
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use share_domain::DataScope;
use share_mod_etl::{
    S3Archive, UndoResult, merge_author_signals,
    paper::{Institution, clean_paper, normalize_orcid},
    scoped_external_key,
    source::parse_archive_record,
    undo_decision_tx,
};
use share_storage::{AppConfig, connect_pg_pool, ensure_initial_schema};
use sqlx::PgPool;
use std::{
    collections::{BTreeSet, HashMap},
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    sync::Arc,
};
use tokio::{sync::Semaphore, task::JoinSet};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Signals = HashMap<String, Vec<ExtractedAuthor>>;
type Organizations = HashMap<(i64, String), i64>;
type Updated = (Uuid, String, i64);
const BATCH: usize = 2_000;

#[derive(Serialize, Deserialize)]
struct ExtractedAuthor {
    // 补充文件按 OpenAlex 处理，本端归档保留实际提供方以还原来源键。
    #[serde(skip)]
    provider: Option<Arc<str>>,
    order: i32,
    source_author_key: Option<String>,
    raw_name: String,
    orcid: Option<String>,
    institutions: Vec<Institution>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    key: String,
    authors: Vec<ExtractedAuthor>,
}

fn parse(bytes: &[u8]) -> Option<Vec<ExtractedAuthor>> {
    let rec = parse_archive_record(bytes).ok()?;
    let paper = clean_paper(&rec, 2026).ok()?;
    let provider = (rec.source != "openalex").then(|| Arc::<str>::from(rec.source));
    Some(
        paper
            .authors
            .into_iter()
            .map(|a| ExtractedAuthor {
                provider: provider.clone(),
                order: a.order as i32,
                source_author_key: a.source_author_key,
                raw_name: a.raw_name,
                orcid: a.orcid,
                institutions: a.institutions,
            })
            .collect(),
    )
}

#[derive(Default, Serialize)]
struct Extraction {
    total_keys: usize,
    found: usize,
    missing_404: usize,
    parse_errors: usize,
    authors_total: usize,
    authors_with_orcid: usize,
    output_bytes: u64,
}

enum Fetch {
    Missing,
    Invalid,
    Parsed(Record),
}

async fn fetch(
    config: &AppConfig,
    keys: Vec<String>,
    concurrency: usize,
    mut consume: impl FnMut(Record) -> Result<()>,
) -> Result<Extraction> {
    let archive = Arc::new(S3Archive::new(config)?);
    let permits = Arc::new(Semaphore::new(concurrency));
    let mut summary = Extraction {
        total_keys: keys.len(),
        ..Default::default()
    };
    let mut keys = keys.into_iter();
    let mut tasks = JoinSet::new();
    for done in 1..=summary.total_keys {
        // 限制等待写出的结果数，避免把整批响应留在内存中。
        while tasks.len() < 2 * concurrency {
            let Some(key) = keys.next() else { break };
            let archive = archive.clone();
            let permits = permits.clone();
            tasks.spawn(async move {
                let _permit = permits.acquire().await.expect("信号量未关闭");
                let Some(bytes) = archive.get_optional(&key).await? else {
                    return Ok::<_, String>(Fetch::Missing);
                };
                Ok(match parse(&bytes) {
                    Some(authors) => Fetch::Parsed(Record { key, authors }),
                    None => Fetch::Invalid,
                })
            });
        }
        match tasks.join_next().await.expect("尚有归档任务")?? {
            Fetch::Missing => summary.missing_404 += 1,
            Fetch::Invalid => summary.parse_errors += 1,
            Fetch::Parsed(row) => {
                summary.authors_total += row.authors.len();
                summary.authors_with_orcid +=
                    row.authors.iter().filter(|a| a.orcid.is_some()).count();
                consume(row)?;
            }
        }
        if done % 5_000 == 0 {
            eprintln!("已处理 {done}/{} 个对象键", summary.total_keys);
        }
    }
    summary.found = summary.total_keys - summary.missing_404;
    Ok(summary)
}

async fn extract(config: &AppConfig, input: &str, output: &str, concurrency: usize) -> Result<()> {
    let keys = std::fs::read_to_string(input)?
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let mut writer = BufWriter::new(GzEncoder::new(File::create(output)?, Compression::fast()));
    let mut summary = fetch(config, keys, concurrency, |record| {
        serde_json::to_writer(&mut writer, &record)?;
        writer.write_all(b"\n")?;
        Ok(())
    })
    .await?;
    summary.output_bytes = writer.into_inner()?.finish()?.metadata()?.len();
    println!("{}", serde_json::to_string(&summary)?);
    Ok(())
}

fn load_extra(path: &str) -> Result<Signals> {
    let mut signals = HashMap::new();
    let reader = BufReader::new(MultiGzDecoder::new(File::open(path)?));
    for line in reader.lines() {
        let mut rec: Record = serde_json::from_str(&line?)?;
        for author in &mut rec.authors {
            author.orcid = author.orcid.as_deref().and_then(normalize_orcid);
        }
        signals.insert(rec.key, rec.authors);
    }
    Ok(signals)
}

async fn reset_v4(pool: &PgPool) -> Result<Value> {
    let mut tx = pool.begin().await?;
    // undo 是撤销记录，exclude 仅产生排除项。二者均不支持再次调用撤销接口。
    let decisions: Vec<Uuid> = sqlx::query_scalar(
        "SELECT public_id FROM governance_decisions WHERE undone_by_decision_id IS NULL
         AND decision_kind IN ('merge_scholar','link_contributions','keep_separate') ORDER BY id DESC",
    ).fetch_all(&mut *tx).await?;
    let (human, system): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE source_kind='human'),
                count(*) FILTER (WHERE source_kind='system_ai') FROM disambiguation_exclusions",
    )
    .fetch_one(&mut *tx)
    .await?;
    // keep_separate 的撤销会按效果记录删除排除项。先解除人工项和待清理决定的关联。
    sqlx::query(
        "DELETE FROM governance_decision_effects e USING disambiguation_exclusions x
        WHERE e.target_kind='exclusion' AND e.target_id=x.id AND x.source_kind='human'",
    )
    .execute(&mut *tx)
    .await?;
    let mut restored = 0;
    if !decisions.is_empty() {
        let actor: i64 = sqlx::query_scalar(
            "SELECT id FROM accounts WHERE is_admin AND status='active' ORDER BY id LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or("撤销需要有效的管理员账号")?;
        for &id in &decisions {
            match undo_decision_tx(&mut tx, id, actor, false, "重置 v4 测试数据")
                .await
                .map_err(|e| e.to_response("").message)?
            {
                UndoResult::Blocked { conflicts } => {
                    tx.rollback().await?;
                    return Err(format!("决定 {id} 撤销冲突，已回滚重置 {conflicts:?}").into());
                }
                UndoResult::Undone {
                    restored_contributions,
                    ..
                } => restored += restored_contributions,
            }
        }
    }
    let reset = sqlx::query(
        "UPDATE contributions SET status='unresolved', scholar_id=NULL,
        decision_source='source',version=version+1,updated_at=now() WHERE decision_source='ai'",
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let cases = sqlx::query("DELETE FROM governance_cases")
        .execute(&mut *tx)
        .await?
        .rows_affected();
    let deleted = sqlx::query("DELETE FROM governance_decisions")
        .execute(&mut *tx)
        .await?
        .rows_affected();
    let buckets = sqlx::query("DELETE FROM governance_dirty_buckets")
        .execute(&mut *tx)
        .await?
        .rows_affected();
    sqlx::query("DELETE FROM disambiguation_exclusions WHERE source_kind='system_ai'")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(
        json!({"undone":decisions.len(),"restored_contributions":restored,
        "reset_ai_contributions":reset,"deleted_cases":cases,"deleted_decisions":deleted,
        "deleted_dirty_buckets":buckets,"deleted_system_ai_exclusions":system,
        "preserved_human_exclusions":human}),
    )
}

#[derive(sqlx::FromRow)]
struct PaperSource {
    raw_object_key: String,
    achievement_id: i64,
    source_id: i64,
    source_code: String,
    data_scope: String,
}

impl PaperSource {
    fn key(&self, author: &ExtractedAuthor, kind: &str, raw: &str) -> String {
        let scope = if self.data_scope == "simulated" {
            DataScope::Simulated
        } else {
            DataScope::Real
        };
        scoped_external_key(
            kind,
            &self.source_code,
            author.provider.as_deref().unwrap_or("openalex"),
            scope,
            raw,
        )
    }
}

#[derive(sqlx::FromRow)]
struct Contribution {
    id: i64,
    achievement_id: i64,
    source_author_key: Option<String>,
    author_order: Option<i32>,
    raw_name: String,
    evidence: Value,
}

#[derive(Default, Serialize)]
struct EvidenceSummary {
    contributions: usize,
    matched_authors: usize,
    unmatched_authors: usize,
    with_orcid: usize,
    with_org_ids: usize,
    multi_affiliated: usize,
    updated: u64,
}

#[derive(Default)]
struct AuthorSignals<'a> {
    orcid: Option<&'a str>,
    orgs: BTreeSet<i64>,
}

fn match_author<'a>(
    source: &PaperSource,
    author: &ExtractedAuthor,
    rows: &'a [Contribution],
) -> Option<&'a Contribution> {
    if let Some(raw) = &author.source_author_key {
        if let Some(row) = rows
            .iter()
            .find(|row| row.source_author_key.as_ref() == Some(raw))
        {
            return Some(row);
        }
        let key = source.key(author, "author", raw);
        if let Some(row) = rows
            .iter()
            .find(|row| row.source_author_key.as_ref() == Some(&key))
        {
            return Some(row);
        }
    }
    let name = author.raw_name.trim().to_lowercase();
    rows.iter().find(|row| {
        row.author_order == Some(author.order) && row.raw_name.trim().to_lowercase() == name
    })
}

async fn update_evidence(
    pool: &PgPool,
    sources: &[PaperSource],
    signals: &Signals,
    organizations: &Organizations,
) -> Result<EvidenceSummary> {
    let mut summary = EvidenceSummary::default();
    let mut works = Vec::new();
    let mut by_work = HashMap::<i64, Vec<&PaperSource>>::new();
    for source in sources {
        if signals.contains_key(&source.raw_object_key) {
            by_work
                .entry(source.achievement_id)
                .or_default()
                .push(source);
            works.push(source.achievement_id);
        }
    }
    works.dedup();
    for batch in works.chunks(BATCH) {
        let mut tx = pool.begin().await?;
        let rows: Vec<Contribution> = sqlx::query_as(
            "SELECT id,achievement_id,scholar_id,raw_name,source_author_key,author_order,status,evidence
             FROM contributions WHERE achievement_id=ANY($1) ORDER BY achievement_id,id FOR UPDATE",
        ).bind(batch).fetch_all(&mut *tx).await?;
        summary.contributions += rows.len();
        let mut ids = Vec::new();
        let mut values = Vec::new();
        for group in rows.chunk_by(|a, b| a.achievement_id == b.achievement_id) {
            let mut changes = HashMap::<i64, AuthorSignals>::new();
            for source in &by_work[&group[0].achievement_id] {
                for author in &signals[&source.raw_object_key] {
                    let Some(row) = match_author(source, author, group) else {
                        summary.unmatched_authors += 1;
                        continue;
                    };
                    summary.matched_authors += 1;
                    let entry = changes.entry(row.id).or_default();
                    // 同一成果按来源记录从旧到新处理，机构取并集。
                    if let Some(orcid) = author.orcid.as_deref() {
                        entry.orcid = Some(orcid);
                    }
                    for item in &author.institutions {
                        if item.name.chars().count() > 240 {
                            continue;
                        }
                        for key in item.source_id.iter().chain(&item.ror) {
                            let scoped = source.key(author, "org", key);
                            if let Some(&id) = organizations.get(&(source.source_id, scoped)) {
                                entry.orgs.insert(id);
                            }
                        }
                    }
                }
            }
            for row in group {
                let Some(entry) = changes.get(&row.id) else {
                    continue;
                };
                summary.with_orcid += usize::from(entry.orcid.is_some());
                summary.with_org_ids += usize::from(!entry.orgs.is_empty());
                summary.multi_affiliated += usize::from(entry.orgs.len() > 1);
                let mut evidence = row.evidence.clone();
                merge_author_signals(&mut evidence, entry.orcid, "openalex", &entry.orgs);
                if evidence != row.evidence {
                    ids.push(row.id);
                    values.push(evidence);
                }
            }
        }
        if !ids.is_empty() {
            summary.updated += sqlx::query(
                "UPDATE contributions c SET evidence=v.evidence,version=c.version+1,updated_at=now()
                 FROM unnest($1::bigint[],$2::jsonb[]) v(id,evidence)
                 WHERE c.id=v.id AND c.evidence IS DISTINCT FROM v.evidence",
            ).bind(ids).bind(values).execute(&mut *tx).await?.rows_affected();
        }
        tx.commit().await?;
    }
    Ok(summary)
}

#[derive(Default, Serialize)]
struct OrcidSummary {
    multi_orcid_dirty_scholars: usize,
    shared_orcid_groups: usize,
    shared_orcid_scholars: usize,
    unique_orcid_candidates: usize,
    updated_scholars: usize,
}

async fn update_scholars(pool: &PgPool) -> Result<(OrcidSummary, Vec<Updated>)> {
    let rows: Vec<(String, i64, Option<String>, Vec<String>)> = sqlx::query_as(
        "SELECT s.data_scope,s.id,s.orcid,array_agg(DISTINCT c.evidence->0->>'orcid')
         FROM contributions c JOIN scholars s ON s.id=c.scholar_id
         WHERE c.status='confirmed' AND s.publication_status IN ('candidate','published')
           AND c.evidence->0->>'orcid' IS NOT NULL
         GROUP BY s.data_scope,s.id",
    )
    .fetch_all(pool)
    .await?;
    let mut summary = OrcidSummary::default();
    let mut groups = HashMap::<(String, String), Vec<(i64, bool)>>::new();
    for (scope, id, current, observations) in rows {
        let ids: BTreeSet<_> = observations
            .iter()
            .filter_map(|x| normalize_orcid(x))
            .collect();
        if ids.len() > 1 {
            summary.multi_orcid_dirty_scholars += 1;
        } else if let Some(value) = ids.into_iter().next() {
            groups
                .entry((scope, value))
                .or_default()
                .push((id, current.is_none()));
        }
    }
    let mut candidates = Vec::new();
    for ((_, orcid), group) in groups {
        if group.len() > 1 {
            summary.shared_orcid_groups += 1;
            summary.shared_orcid_scholars += group.len();
        } else if group[0].1 {
            candidates.push((group[0].0, orcid));
        }
    }
    let mut updated = Vec::new();
    for batch in candidates.chunks(BATCH) {
        let (ids, orcids): (Vec<_>, Vec<_>) = batch.iter().map(|(id, o)| (*id, o.as_str())).unzip();
        let changes: Vec<Updated> = sqlx::query_as(
            "UPDATE scholars s SET orcid=v.orcid,version=s.version+1,updated_at=now()
             FROM unnest($1::bigint[],$2::text[]) v(id,orcid)
             WHERE s.id=v.id AND s.orcid IS NULL AND s.publication_status IN ('candidate','published')
             AND NOT EXISTS(SELECT FROM scholars x WHERE x.data_scope=s.data_scope AND x.orcid=v.orcid)
             RETURNING s.public_id,s.orcid,s.version",
        ).bind(ids).bind(orcids).fetch_all(pool).await?;
        summary.unique_orcid_candidates += changes.len();
        updated.extend(changes);
    }
    summary.updated_scholars = updated.len();
    Ok((summary, updated))
}

async fn rebuild_memberships(pool: &PgPool, relations: &[(i64, i64)]) -> Result<Value> {
    let mut tx = pool.begin().await?;
    const CORE: &str =
        "SELECT count(*) FROM scholar_org_memberships WHERE organization_id IN (1,2,3,4,5)";
    let before: i64 = sqlx::query_scalar(CORE).fetch_one(&mut *tx).await?;
    sqlx::query("DELETE FROM scholar_org_memberships")
        .execute(&mut *tx)
        .await?;
    // 同一论文可能同时命中外键和证据，或通过不同子机构归到同一上级。
    sqlx::query(
        "CREATE TEMP TABLE author_org_works ON COMMIT DROP AS
         SELECT DISTINCT c.scholar_id,c.achievement_id,org.id AS organization_id
         FROM contributions c
         CROSS JOIN LATERAL (
            SELECT c.affiliation_org_id AS id WHERE c.affiliation_org_id IS NOT NULL
            UNION ALL
            SELECT value::bigint FROM jsonb_array_elements_text(c.evidence->0->'org_ids')
         ) org
         WHERE c.status='confirmed'",
    )
    .execute(&mut *tx)
    .await?;
    let direct = sqlx::query(
        "INSERT INTO scholar_org_memberships(organization_id,scholar_id,source_kind,work_count,updated_at)
         SELECT organization_id,scholar_id,'direct',count(*)::int,now()
         FROM author_org_works GROUP BY organization_id,scholar_id",
    ).execute(&mut *tx).await?.rows_affected();
    let (children, parents): (Vec<_>, Vec<_>) = relations.iter().copied().unzip();
    let parent = sqlx::query(
        "WITH RECURSIVE edges AS (
           SELECT * FROM unnest($1::bigint[],$2::bigint[]) r(child,parent)
         ), ancestors AS (
           SELECT child,parent FROM edges
           UNION
           SELECT a.child,e.parent FROM ancestors a JOIN edges e ON a.parent=e.child
         )
         INSERT INTO scholar_org_memberships(organization_id,scholar_id,source_kind,work_count,updated_at)
         SELECT a.parent,w.scholar_id,'parent_relation',count(DISTINCT w.achievement_id)::int,now()
         FROM author_org_works w JOIN ancestors a ON a.child=w.organization_id
         GROUP BY a.parent,w.scholar_id ON CONFLICT DO NOTHING",
    ).bind(children).bind(parents).execute(&mut *tx).await?.rows_affected();
    let after: i64 = sqlx::query_scalar(CORE).fetch_one(&mut *tx).await?;
    let dual: i64 = sqlx::query_scalar(
        "WITH RECURSIVE core(id) AS (
            SELECT unnest(ARRAY[1,2,3,4,5]::bigint[])
            UNION
            SELECT r.child_org_id FROM organization_relations r JOIN core ON r.parent_org_id=core.id
         )
         SELECT count(*) FROM (
            SELECT c.scholar_id FROM contributions c JOIN achievements a ON a.id=c.achievement_id
            WHERE a.type='paper' AND c.status='confirmed'
            GROUP BY c.scholar_id HAVING bool_and(c.affiliation_org_id IS NULL)
              AND bool_or(jsonb_array_length(c.evidence->0->'org_ids')>1 AND EXISTS (
                  SELECT FROM jsonb_array_elements_text(c.evidence->0->'org_ids') org
                  JOIN core ON core.id=org.value::bigint))
         ) recovered",
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(
        json!({"core5_before":before,"core5_after":after,"dual_affiliated_core5_scholars":dual,
        "direct":direct,"parent_relation":parent}),
    )
}

async fn sync_search(config: &AppConfig, updates: &[Updated]) -> Result<Value> {
    let client = reqwest::Client::builder().no_proxy().build()?;
    let url = format!("{}/_bulk", config.opensearch_url.trim_end_matches('/'));
    let mut missing = 0;
    let mut synced = 0;
    for batch in updates.chunks(500) {
        let mut body = Vec::new();
        for (id, orcid, version) in batch {
            let action = json!({"update":{"_index":config.opensearch_scholars_index,"_id":id}});
            let patch = json!({"doc":{"orcid":orcid,"source_version":version}});
            writeln!(body, "{action}\n{patch}")?;
        }
        let response = client
            .post(&url)
            .header("Content-Type", "application/x-ndjson")
            .body(body)
            .send()
            .await
            .map_err(|_| "OpenSearch 批量请求失败")?;
        if !response.status().is_success() {
            return Err(format!("OpenSearch 返回 HTTP {}", response.status()).into());
        }
        let result: Value =
            serde_json::from_slice(&response.bytes().await.map_err(|_| "无法读取批量更新结果")?)?;
        let items = result["items"]
            .as_array()
            .filter(|items| items.len() == batch.len())
            .ok_or("OpenSearch 批量更新结果不完整")?;
        for item in items {
            let update = &item["update"];
            match update["status"].as_u64() {
                Some(200..=299) => synced += 1,
                Some(404)
                    if update["error"]["type"] == "document_missing_exception"
                        || update["error"].is_null() =>
                {
                    missing += 1
                }
                status => return Err(format!("OpenSearch 文档更新失败，状态 {status:?}").into()),
            }
        }
    }
    Ok(json!({"skipped":false,"synced":synced,"missing_404":missing}))
}

async fn hydrate(
    config: &AppConfig,
    path: &str,
    concurrency: usize,
    reset: bool,
    skip_search: bool,
) -> Result<()> {
    let pool = connect_pg_pool(&config.database_url, 4)
        .await
        .map_err(|_| "无法连接 PostgreSQL")?;
    ensure_initial_schema(&pool)
        .await
        .map_err(|_| "数据库迁移失败")?;
    let mut signals = load_extra(path)?;
    let reset_summary = if reset {
        let value = reset_v4(&pool).await?;
        eprintln!("{}", json!({"reset":value}));
        value
    } else {
        Value::Null
    };
    let sources: Vec<PaperSource> = sqlx::query_as(
        "SELECT sr.raw_object_key,sr.achievement_id,sr.source_id,d.source_code,sr.data_scope
         FROM source_records sr JOIN achievements a ON a.id=sr.achievement_id
         JOIN data_sources d ON d.id=sr.source_id
         WHERE a.type='paper' AND sr.raw_object_key IS NOT NULL ORDER BY sr.achievement_id,sr.id",
    )
    .fetch_all(&pool)
    .await?;
    let orgs: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT m.source_id,m.external_org_key,m.organization_id FROM organization_source_mappings m
         JOIN organizations o ON o.id=m.organization_id WHERE m.confirmed AND o.status='active'",
    ).fetch_all(&pool).await?;
    let orgs = orgs
        .into_iter()
        .map(|(source, key, id)| ((source, key), id))
        .collect();
    let relations: Vec<(i64, i64)> =
        sqlx::query_as("SELECT child_org_id,parent_org_id FROM organization_relations")
            .fetch_all(&pool)
            .await?;
    let keys: Vec<_> = sources
        .iter()
        .filter(|s| !signals.contains_key(&s.raw_object_key))
        .map(|s| s.raw_object_key.clone())
        .collect();
    let from_extra = sources.len() - keys.len();
    let local = fetch(config, keys, concurrency, |row| {
        signals.insert(row.key, row.authors);
        Ok(())
    })
    .await?;
    let coverage = json!({"total_records":sources.len(),"from_extra":from_extra,
        "from_local_s3":local.found-local.parse_errors,"missing":local.missing_404,
        "parse_errors":local.parse_errors});
    eprintln!("{}", json!({"coverage":coverage}));
    let evidence = update_evidence(&pool, &sources, &signals, &orgs).await?;
    let (orcids, updates) = update_scholars(&pool).await?;
    let memberships = rebuild_memberships(&pool, &relations).await?;
    let search = if skip_search {
        json!({"skipped":true})
    } else {
        sync_search(config, &updates).await?
    };
    println!(
        "{}",
        json!({"reset":reset_summary,"coverage":coverage,"evidence":evidence,
        "orcids":orcids,"memberships":memberships,"opensearch":search})
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or("请指定 extract-local 或 hydrate-prod")?;
    let mut keys = None;
    let mut output = None;
    let mut extra = None;
    let mut concurrency = 64;
    let mut reset = false;
    let mut skip = false;
    while let Some(arg) = args.next() {
        match (command.as_str(), arg.as_str()) {
            ("extract-local", "--keys-file") => {
                keys = Some(args.next().ok_or("缺少对象键文件路径")?)
            }
            ("extract-local", "--output") => output = Some(args.next().ok_or("缺少输出路径")?),
            ("hydrate-prod", "--extra-signals") => {
                extra = Some(args.next().ok_or("缺少补充文件路径")?)
            }
            ("hydrate-prod", "--reset-v4-test") => reset = true,
            ("hydrate-prod", "--skip-opensearch") => skip = true,
            (_, "--concurrency") => concurrency = args.next().ok_or("缺少并发数")?.parse()?,
            _ => return Err("子命令或参数不正确".into()),
        }
    }
    if !(1..=Semaphore::MAX_PERMITS).contains(&concurrency) {
        return Err("并发数超出范围".into());
    }
    let config = AppConfig::from_env().map_err(|_| "无法加载运行配置")?;
    match command.as_str() {
        "extract-local" => {
            extract(
                &config,
                &keys.ok_or("缺少 --keys-file")?,
                &output.ok_or("缺少 --output")?,
                concurrency,
            )
            .await
        }
        "hydrate-prod" => {
            hydrate(
                &config,
                &extra.ok_or("缺少 --extra-signals")?,
                concurrency,
                reset,
                skip,
            )
            .await
        }
        _ => Err("请指定 extract-local 或 hydrate-prod".into()),
    }
}
