use super::*;
use chrono::{DateTime, FixedOffset, Utc};
use std::str::FromStr;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    pub source_id: Option<String>,
    source_spec: Spec,
    expected_version: i64,
    reason: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    source_status: String,
    expected_version: i64,
    reason: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    name: String,
    kind: String,
    allowed_types: Vec<String>,
    entrypoints: Vec<String>,
    allowed_hosts: Vec<String>,
    use_basis: String,
    #[serde(deserialize_with = "required")]
    credential_ref: Option<String>,
    mapping_version: String,
    #[serde(deserialize_with = "required")]
    schedule: Option<Schedule>,
    budget: Budget,
}
fn required<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    Option::deserialize(d)
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    cron: String,
    timezone: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Budget {
    requests_per_minute: u32,
    daily_requests: u32,
    timeout_seconds: u64,
}
pub(super) fn due(schedule: &Value, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let expr = schedule["cron"].as_str()?;
    let expr = if expr.split_whitespace().count() == 5 {
        format!("0 {expr}")
    } else {
        expr.into()
    };
    let zone = FixedOffset::east_opt(8 * 3600)?;
    cron::Schedule::from_str(&expr)
        .ok()?
        .after(&after.with_timezone(&zone))
        .next()
        .map(|d| d.to_utc())
}
impl Spec {
    fn validate(&self) -> Result<()> {
        ensure(
            valid(&self.name, 160)
                && valid(&self.use_basis, 2000)
                && valid(&self.mapping_version, 64)
                && matches!(
                    self.kind.as_str(),
                    "api" | "html" | "file" | "manual_public"
                )
                && (1..=4).contains(&self.allowed_types.len())
                && self
                    .allowed_types
                    .iter()
                    .all(|v| matches!(v.as_str(), "paper" | "patent" | "project" | "award"))
                && self.budget.requests_per_minute > 0
                && self.budget.daily_requests > 0
                && (1..=120).contains(&self.budget.timeout_seconds),
        )?;
        ensure(
            self.allowed_hosts.len() <= 50
                && self.allowed_hosts.iter().all(|h| network::host(h))
                && self.entrypoints.len() <= 50,
        )?;
        if matches!(self.kind.as_str(), "api" | "html") {
            ensure(!self.entrypoints.is_empty())?
        } else {
            ensure(self.schedule.is_none())?
        }
        if let Some(c) = &self.credential_ref {
            let name = c.strip_prefix("env:").unwrap_or(c);
            ensure(
                valid(c, 128)
                    && name.starts_with(|c: char| c.is_ascii_uppercase())
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'),
            )?;
        }
        for e in &self.entrypoints {
            let u = network::allowed(e, &self.allowed_hosts, &self.entrypoints)?;
            ensure(!u.query_pairs().any(|(k, _)| sensitive(&k) || k == "key"))?;
        }
        if let Some(s) = &self.schedule {
            ensure(
                s.timezone == "Asia/Shanghai"
                    && valid(&s.cron, 100)
                    && due(&json!(s), Utc::now()).is_some(),
            )?;
            ensure(
                !self
                    .allowed_hosts
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case("patents.google.com")),
            )?;
        }
        Ok(())
    }
}
pub(super) const SELECT: &str = "SELECT s.*, (SELECT max(finished_at) FROM collection_tasks WHERE source_id=s.id AND status='succeeded') last_success FROM data_sources s";
pub(super) async fn get_source(a: Admin, Path(id): Path<String>) -> Result<Json<Value>> {
    let row = sqlx::query(&format!("{SELECT} WHERE s.public_id=$1"))
        .bind(uuid(&id)?)
        .fetch_one(&a.state.pool)
        .await
        .map_err(db)?;
    Ok(Json(view(&row, &a.state.config)))
}

pub(super) async fn lock(tx: &mut PgTx<'_>, id: Uuid) -> Result<PgRow> {
    sqlx::query(&format!("{SELECT} WHERE s.public_id=$1 FOR UPDATE OF s"))
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)
}
pub(super) fn api_adapter(s: &PgRow) -> Option<&'static str> {
    if s.get::<String, _>("acquisition_method") != "api" {
        return None;
    }
    recognize(
        &s.get::<String, _>("source_code"),
        &s.get::<Vec<String>, _>("entrypoints"),
        &s.get::<String, _>("name"),
    )
}

fn recognize(code: &str, entries: &[String], name: &str) -> Option<&'static str> {
    match code {
        "openalex" | "openalex_works" => return Some("openalex"),
        "openalex_awards" => return Some("openalex_awards"),
        "lens_patents" => return Some("lens_patents"),
        "nsf" => return Some("nsf"),
        _ => (),
    }
    for entry in entries {
        let Ok(url) = reqwest::Url::parse(entry) else {
            continue;
        };
        match url.host_str() {
            Some("api.openalex.org") if url.path().starts_with("/awards") => {
                return Some("openalex_awards");
            }
            Some("api.openalex.org") => return Some("openalex"),
            Some("api.lens.org") => return Some("lens_patents"),
            Some("api.nsf.gov") => return Some("nsf"),
            _ => (),
        }
    }
    let name = name.to_ascii_lowercase();
    if name.contains("openalex") {
        Some("openalex")
    } else if name.contains("nsf") {
        Some("nsf")
    } else {
        None
    }
}
fn configured(s: &PgRow, cfg: &AppConfig) -> bool {
    let reference = s.get::<Option<String>, _>("credential_ref");
    match api_adapter(s) {
        Some("openalex" | "openalex_awards") => {
            cfg.openalex_api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty())
                && reference
                    .as_deref()
                    .is_none_or(|v| matches!(v, "OPENALEX_API_KEY" | "env:OPENALEX_API_KEY"))
        }
        Some("lens_patents") => {
            reference
                .as_deref()
                .is_none_or(|v| matches!(v, "LENS_API_KEY" | "env:LENS_API_KEY"))
                && std::env::var("LENS_API_KEY").is_ok_and(|key| !key.trim().is_empty())
        }
        _ => reference.is_none(),
    }
}
pub(super) fn ready(s: &PgRow, cfg: &AppConfig) -> Result<()> {
    if s.get::<String, _>("acquisition_method") == "html" {
        return Err(invalid("暂不支持 HTML 采集任务，请使用 API 或文件来源"));
    }
    ensure(
        s.get::<String, _>("status") == "enabled"
            && s.get::<String, _>("acquisition_method") != "manual_public",
    )?;
    if !configured(s, cfg) {
        return Err(unavailable());
    }
    Ok(())
}
pub(super) fn view(s: &PgRow, cfg: &AppConfig) -> Value {
    let schedule = s.get::<Value, _>("schedule");
    let enabled = s.get::<String, _>("status") == "enabled";
    let has_credential = matches!(
        api_adapter(s),
        Some("openalex" | "openalex_awards" | "lens_patents")
    ) || s.get::<Option<String>, _>("credential_ref").is_some();
    let configured = configured(s, cfg);
    json!({"id":s.get::<Uuid,_>("public_id"),"name":s.get::<String,_>("name"),"kind":s.get::<String,_>("acquisition_method"),
 "allowed_types":s.get::<Vec<String>,_>("allowed_types"),"entrypoints":s.get::<Vec<String>,_>("entrypoints"),"allowed_hosts":s.get::<Vec<String>,_>("allowed_hosts"),
 "use_basis":s.get::<String,_>("use_basis"),"credential_ref":s.get::<Option<String>,_>("credential_ref"),"credential_configured":has_credential&&configured,"mapping_version":s.get::<String,_>("mapping_version"),
 "schedule":schedule,"budget":s.get::<Value,_>("budget"),"status":s.get::<String,_>("status"),"version":s.get::<i64,_>("version"),
 "stale":s.get::<bool,_>("stale"),"review_note":if has_credential&&!configured{Some("凭据未配置")}else{None},
 "last_success_at":s.get::<Option<DateTime<Utc>>,_>("last_success"),"last_reviewed_at":s.get::<Option<DateTime<Utc>>,_>("last_reviewed_at"),
 "next_due_at":if enabled{due(&schedule,Utc::now())}else{None}})
}
async fn admit(s: &PgRow, cfg: &AppConfig) -> Result<()> {
    if !configured(s, cfg) {
        return Err(invalid("缺少来源凭据"));
    }
    let adapter = api_adapter(s);
    let minimum = match adapter {
        Some("openalex" | "openalex_awards") => 2,
        Some("lens_patents") => 1,
        _ => return Ok(()),
    };
    let b = s.get::<Value, _>("budget");
    ensure(
        b["daily_requests"].as_u64().unwrap_or(0) >= minimum
            && b["requests_per_minute"].as_u64().unwrap_or(0) >= minimum,
    )?;
    if adapter == Some("openalex") {
        network::verify_openalex(
            cfg,
            &s.get::<Vec<String>, _>("allowed_hosts"),
            &s.get::<Vec<String>, _>("entrypoints"),
            b["timeout_seconds"].as_u64().unwrap_or(15),
        )
        .await?;
    }
    Ok(())
}
pub(super) async fn save(tx: &mut PgTx<'_>, cfg: &AppConfig, v: Save) -> Result<Value> {
    let spec = v.source_spec;
    spec.validate()?;
    ensure(valid(&v.reason, 1000))?;
    let (id, sql) = if let Some(key) = v.source_id {
        let id = uuid(&key)?;
        let row = lock(tx, id).await?;
        check_version(row.get("version"), v.expected_version)?;
        ensure(!row.get::<String, _>("source_code").starts_with("manual_"))?;
        let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM collection_tasks WHERE source_id=$1 AND status IN ('queued','running','retrying'))").bind(row.get::<i64,_>("id")).fetch_one(&mut **tx).await.map_err(db)?;
        if active {
            return Err(conflict());
        }
        (
            id,
            "UPDATE data_sources SET name=$2,acquisition_method=$3,allowed_types=$4,entrypoints=$5,allowed_hosts=$6,use_basis=$7,credential_ref=$8,budget=$9,mapping_version=$10,schedule=$11,last_reviewed_at=now(),updated_at=now(),version=version+1 WHERE public_id=$1",
        )
    } else {
        ensure(v.expected_version == 0)?;
        (
            Uuid::new_v4(),
            "INSERT INTO data_sources(public_id,source_code,name,acquisition_method,allowed_types,entrypoints,allowed_hosts,use_basis,credential_ref,budget,mapping_version,schedule,last_reviewed_at) VALUES($1,($1::uuid)::text,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,now())",
        )
    };
    sqlx::query(sql)
        .bind(id)
        .bind(spec.name)
        .bind(spec.kind)
        .bind(spec.allowed_types)
        .bind(spec.entrypoints)
        .bind(spec.allowed_hosts)
        .bind(spec.use_basis)
        .bind(spec.credential_ref)
        .bind(json!(spec.budget))
        .bind(spec.mapping_version)
        .bind(spec.schedule.map(|s| json!(s)).unwrap_or(json!({})))
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    let row = lock(tx, id).await?;
    if row.get::<String, _>("status") == "enabled" {
        admit(&row, cfg).await?
    }
    Ok(view(&row, cfg))
}
pub(super) async fn status(
    tx: &mut PgTx<'_>,
    cfg: &AppConfig,
    id: Uuid,
    v: Status,
) -> Result<Value> {
    ensure(
        valid(&v.reason, 1000)
            && matches!(v.source_status.as_str(), "enabled" | "disabled" | "blocked"),
    )?;
    let row = lock(tx, id).await?;
    check_version(row.get("version"), v.expected_version)?;
    if v.source_status == "enabled" {
        admit(&row, cfg).await?
    } else {
        sqlx::query("UPDATE collection_tasks SET status='stopped',execution_version=execution_version+1,lease_token=NULL,lease_until=NULL,stop_reason=$2,finished_at=now(),updated_at=now(),version=version+1 WHERE source_id=$1 AND status IN ('queued','running','retrying')").bind(row.get::<i64,_>("id")).bind(redact(&v.reason)).execute(&mut **tx).await.map_err(db)?;
    }
    sqlx::query("UPDATE data_sources SET status=$2,version=version+1,updated_at=now(),last_reviewed_at=now() WHERE public_id=$1").bind(id).bind(v.source_status).execute(&mut **tx).await.map_err(db)?;
    Ok(view(&lock(tx, id).await?, cfg))
}

#[test]
fn api_adapter_by_code_or_entrypoint() {
    for (code, entry, expected) in [
        ("openalex", "https://api.openalex.org/works", "openalex"),
        ("openalex_works", "https://api.openalex.org/", "openalex"),
        (
            "openalex_awards",
            "https://api.openalex.org/awards/",
            "openalex_awards",
        ),
        (
            "lens_patents",
            "https://api.lens.org/patent/search",
            "lens_patents",
        ),
        ("nsf", "https://api.nsf.gov/services/v1/awards.json", "nsf"),
    ] {
        assert_eq!(recognize(code, &[], ""), Some(expected));
        assert_eq!(recognize("custom", &[entry.into()], ""), Some(expected));
    }
    assert_eq!(
        recognize("custom", &["https://api.lens.org.example.org/".into()], ""),
        None
    );
}
