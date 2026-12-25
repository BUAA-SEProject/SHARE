//! SP02 / DI11, DI13. Compare the original display titles after full
//! normalization. The bounded lookup column alone is never proof of identity.
use crate::{details::Draft, normalize::normalize};
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, GeneralCategoryGroup},
};
use serde_json::Value;
use share_storage::PgTx;
use std::collections::{BTreeSet, HashSet};
use uuid::Uuid;

pub(super) fn title_key(s: &str) -> String {
    let categories = CodePointMapData::<GeneralCategory>::new();
    let folded = caseless::default_case_fold_str(&normalize(s));
    normalize(&folded.replace(
        |c: char| GeneralCategoryGroup::Punctuation.contains(categories.get(c)),
        " ",
    ))
}

fn bigrams(s: &str) -> HashSet<(char, Option<char>)> {
    let mut grams: HashSet<_> = s.chars().zip(s.chars().skip(1).map(Some)).collect();
    if grams.is_empty()
        && let Some(c) = s.chars().next()
    {
        grams.insert((c, None));
    }
    grams
}

pub(super) fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (bigrams(a), bigrams(b));
    let common = a.intersection(&b).count();
    common > 0 && common * 10 >= (a.len() + b.len() - common) * 9
}

#[derive(sqlx::FromRow)]
pub(super) struct Current {
    pub id: i64,
    pub public_id: Uuid,
    pub version: i64,
    pub title: String,
    pub status: String,
    pub kind: String,
    pub primary_id: Option<String>,
    pub doi: Option<String>,
    pub year: Option<i32>,
    pub precision: String,
    pub keywords: Vec<String>,
    pub details: Value,
    pub same_key: bool,
}

// 跳过隔离版本，沿同一数据范围内的合并链找到最终记录。断链时交给人工复核。
async fn prior_achievement(
    tx: &mut PgTx<'_>,
    previous: Uuid,
    scope: &str,
) -> Result<Option<Option<i64>>, sqlx::Error> {
    sqlx::query_scalar(
        "WITH RECURSIVE prior AS (
           SELECT old.achievement_id FROM source_records prev JOIN source_records old
             ON old.source_id=prev.source_id AND old.source_record_key=prev.source_record_key
            AND old.content_version<=prev.content_version AND old.achievement_id IS NOT NULL
           WHERE prev.public_id=$1 AND old.data_scope=$2
           ORDER BY old.content_version DESC LIMIT 1
         ), chain AS (
           SELECT a.id,a.merged_into_id FROM achievements a JOIN prior p ON a.id=p.achievement_id
           WHERE a.data_scope=$2
           UNION
           SELECT a.id,a.merged_into_id FROM achievements a JOIN chain c ON a.id=c.merged_into_id
           WHERE a.data_scope=$2
         )
         SELECT (SELECT id FROM chain WHERE merged_into_id IS NULL) FROM prior",
    )
    .bind(previous)
    .bind(scope)
    .fetch_optional(&mut **tx)
    .await
}

pub(super) async fn strong(
    tx: &mut PgTx<'_>,
    previous: Option<Uuid>,
    d: &Draft,
    scope: &str,
) -> Result<Option<Vec<Current>>, sqlx::Error> {
    let prior = match previous {
        Some(id) => prior_achievement(tx, id, scope).await?,
        None => None,
    };
    if prior == Some(None) {
        return Ok(None);
    }
    let key = title_key(&d.title);
    sqlx::query_as(
        "WITH hits AS (
           SELECT $1::bigint AS id WHERE $1 IS NOT NULL
           UNION
           SELECT id FROM achievements WHERE data_scope=$2 AND doi=$3 AND doi IS NOT NULL
             AND publication_status IN ('pending_review','published','hidden')
           UNION
           SELECT id FROM achievements WHERE data_scope=$2 AND type=$4
             AND primary_identifier=$5 AND primary_identifier IS NOT NULL
             AND publication_status IN ('pending_review','published','hidden')
           UNION
           SELECT id FROM achievements WHERE $4='award' AND data_scope=$2 AND type='award'
             AND publication_status<>'merged' AND statistical_year=$6 AND normalized_title=left($7,500)
             AND type_details->>'award_system'=$8 AND type_details->>'category'=$9
             AND ((type_details->>'identifier_type'<>'local' AND $10<>'local')
                  OR (type_details->>'grade') IS NOT DISTINCT FROM $11)
         )
         SELECT a.id,public_id,version,title,publication_status AS status,type AS kind,
           primary_identifier AS primary_id,doi,statistical_year::int AS year,date_precision AS precision,
           keywords,type_details AS details,COALESCE(a.id=$1,false) AS same_key
         FROM achievements a JOIN hits ON a.id=hits.id
         WHERE a.data_scope=$2 AND publication_status<>'merged'
         ORDER BY a.id FOR NO KEY UPDATE OF a",
    )
    .bind(prior.flatten())
    .bind(scope)
    .bind(&d.doi)
    .bind(d.kind)
    .bind(&d.primary)
    .bind(d.year)
    .bind(key)
    .bind(d.details["award_system"].as_str())
    .bind(d.details["category"].as_str())
    .bind(d.details["identifier_type"].as_str())
    .bind(d.details["grade"].as_str())
    .fetch_all(&mut **tx)
    .await
    .map(Some)
}

#[derive(sqlx::FromRow)]
pub(super) struct Candidate {
    pub public_id: Uuid,
    pub version: i64,
    pub title: String,
}
pub(super) async fn weak(
    tx: &mut PgTx<'_>,
    scope: &str,
    d: &Draft,
    authors: &[i64],
) -> Result<Vec<Candidate>, sqlx::Error> {
    let key = title_key(&d.title);
    if d.year.is_none() || authors.is_empty() || key.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows: Vec<Candidate> = sqlx::query_as(
        "SELECT a.public_id,a.version,a.title FROM achievements a
         WHERE a.data_scope=$1 AND a.type=$2 AND a.statistical_year=$3
           AND a.publication_status IN ('published','pending_review')
           AND left(a.normalized_title,2)=left($4,2)
           AND EXISTS(SELECT 1 FROM contributions c WHERE c.achievement_id=a.id
             AND c.status='confirmed' AND c.role_code='author' AND c.scholar_id=ANY($5))
         ORDER BY a.id FOR SHARE",
    )
    .bind(scope)
    .bind(d.kind)
    .bind(d.year)
    .bind(&key)
    .bind(authors)
    .fetch_all(&mut **tx)
    .await?;
    rows.retain(|r| similar(&key, &title_key(&r.title)));
    Ok(rows)
}

#[derive(Default)]
pub(super) struct Choices {
    pub selected: BTreeSet<String>,
    pub frozen_conflicts: BTreeSet<String>,
    pub conflicts: BTreeSet<String>,
    manual: HashSet<String>,
    owned: HashSet<String>,
}

impl Choices {
    pub fn new(d: &Draft) -> Self {
        let mut fields = BTreeSet::from(["title".into(), "type".into()]);
        if d.primary.is_some() {
            fields.insert("primary_identifier".into());
        }
        if d.year.is_some() {
            fields.extend(["statistical_year".into(), "date_precision".into()]);
        }
        if !d.keywords.is_empty() {
            fields.insert("keywords".into());
        }
        for (name, val) in d.details.as_object().expect("typed draft") {
            if !empty(name, val) {
                fields.insert(format!("type_details.{name}"));
            }
        }
        Self {
            selected: fields,
            ..Self::default()
        }
    }

    async fn history(tx: &mut PgTx<'_>, old: &Current, source: Uuid) -> Result<Self, sqlx::Error> {
        let mut choices = Self::default();
        // Only the last actual selection owns a value. Later observations
        // with equal values corroborate it without taking ownership.
        if old.same_key {
            let owned_rows: Vec<(String, bool)> = sqlx::query_as(
                "SELECT o.field_name,
                        s.source_id = f.source_id AND s.source_record_key = f.source_record_key AS owned
                 FROM achievement_field_owners o
                 JOIN source_records s ON s.public_id = o.source_record_public_id
                 JOIN source_records f ON f.public_id = $2
                 WHERE o.achievement_public_id = $1",
            )
            .bind(old.public_id)
            .bind(source)
            .fetch_all(&mut **tx)
            .await?;
            if !owned_rows.is_empty() {
                choices
                    .owned
                    .extend(owned_rows.into_iter().filter(|(_, owned)| *owned).map(|(f, _)| f));
            } else {
                let selected:Vec<String>=sqlx::query_scalar(
                  "SELECT field FROM (
                     SELECT DISTINCT ON (field) field,
                        s.source_id=f.source_id AND s.source_record_key=f.source_record_key AS owned
                     FROM audit_logs l CROSS JOIN LATERAL jsonb_array_elements_text(l.details->'fields') AS field
                     JOIN source_records s ON s.public_id::text=l.details->>'source_record_id'
                     JOIN source_records f ON f.public_id=$2
                     WHERE l.target_public_id=$1 AND l.target_kind='achievement'
                       AND l.operation_id='process_batch' AND l.details->>'actor'='source_worker'
                     ORDER BY field,l.after_version DESC,l.id DESC
                   ) AS last_selection WHERE owned")
                   .bind(old.public_id).bind(source).fetch_all(&mut **tx).await?;
                choices.owned.extend(selected);
            }
        }
        let decisions:Vec<(String,String,Option<bool>)>=sqlx::query_as(
            "SELECT d.field_name,d.value_kind,
              s.source_id=f.source_id AND s.source_record_key=f.source_record_key
             FROM field_decisions d JOIN source_records f ON f.public_id=$2
             LEFT JOIN source_records s ON d.source_record_id=s.id
             WHERE d.active AND d.target_type='achievement' AND d.target_public_id=$1 FOR SHARE OF d")
            .bind(old.public_id).bind(source).fetch_all(&mut **tx).await?;
        for (field, kind, same) in decisions {
            let name = if old.details.get(&field).is_some() && field != "type" {
                format!("type_details.{field}")
            } else {
                field
            };
            if kind == "manual" {
                choices.manual.insert(name);
            } else if same == Some(true) {
                choices.owned.insert(name);
            } else {
                choices.owned.remove(&name);
            }
        }
        Ok(choices)
    }
    fn frozen(&self, field: &str) -> bool {
        self.manual.contains(field)
            || (field.starts_with("type_details.") && self.manual.contains("type_details"))
    }
    fn select(&mut self, field: &str, blank: bool) -> bool {
        if self.frozen(field) {
            self.frozen_conflicts.insert(field.into());
        } else if blank || self.owned.contains(field) {
            self.selected.insert(field.into());
            return true;
        } else {
            self.conflicts.insert(field.into());
        }
        false
    }
}

fn empty(name: &str, v: &Value) -> bool {
    v.is_null()
        || v.as_array().is_some_and(Vec::is_empty)
        || (v == "unknown" && (name == "status" || name.ends_with("_precision")))
}

fn rank(p: &str) -> u8 {
    match p {
        "day" => 3,
        "month" => 2,
        "year" => 1,
        _ => 0,
    }
}

pub(super) async fn merge(
    tx: &mut PgTx<'_>,
    old: &Current,
    source: Uuid,
    d: &mut Draft,
) -> Result<Choices, sqlx::Error> {
    let mut c = Choices::history(tx, old, source).await?;
    if old.status != "published" {
        c.conflicts.insert("publication_status".into());
    }
    if old.kind != d.kind {
        c.conflicts.insert("type".into());
    }
    let prior = old.primary_id.as_ref().or(old.doi.as_ref());
    if prior != d.primary.as_ref() || old.doi.as_ref().is_some_and(|v| Some(v) != d.doi.as_ref()) {
        c.conflicts.insert("primary_identifier".into());
    }
    if d.kind == "patent"
        && !old.same_key
        && !matches!(d.details["office"].as_str(), Some("CN" | "US"))
    {
        c.conflicts.insert("type_details.office".into());
    }
    if !c.conflicts.is_empty() {
        return Ok(c);
    }
    let title = title_key(&d.title);
    if d.title != old.title && (title.is_empty() || title != title_key(&old.title)) {
        if c.frozen("title") {
            c.frozen_conflicts.insert("title".into());
        } else {
            c.conflicts.insert("title".into());
        }
        d.title.clone_from(&old.title);
    } else if d.title != old.title {
        if c.owned.contains("title") && !c.frozen("title") && !d.supplement {
            c.selected.insert("title".into());
        } else {
            d.title.clone_from(&old.title);
        }
    }

    if d.keywords != old.keywords
        && (d.keywords.is_empty() || !c.select("keywords", old.keywords.is_empty()))
    {
        d.keywords.clone_from(&old.keywords);
    }
    let date = match d.kind {
        "paper" => "published_on",
        "project" => "start_on",
        "patent" => "granted_on",
        _ => "award_year",
    };
    let frozen_date = c.frozen(&format!("type_details.{date}"));
    let mut keep_date = d.year.is_none() || frozen_date;
    if d.year.is_some() && d.year != old.year {
        if frozen_date {
            c.frozen_conflicts.insert(format!("type_details.{date}"));
        } else if rank(d.precision) < rank(&old.precision) {
            c.conflicts.insert("statistical_year".into());
            keep_date = true;
        } else if !c.select("statistical_year", old.year.is_none()) {
            keep_date = true;
        }
    } else if rank(d.precision) < rank(&old.precision) {
        keep_date = true;
    }
    if keep_date {
        d.year = old.year;
        d.precision = match old.precision.as_str() {
            "year" => "year",
            "month" => "month",
            "day" => "day",
            _ => "unknown",
        };
    } else if d.precision != old.precision {
        c.selected.insert("date_precision".into());
    }
    let mut merged = old.details.clone();
    for (name, value) in d.details.as_object().expect("typed draft") {
        let prior = &old.details[name];
        let field = format!("type_details.{name}");
        if empty(name, value) || prior == value {
            continue;
        }
        if let Some(key) = name.strip_suffix("_precision")
            && c.frozen(&format!("type_details.{key}"))
        {
            continue;
        }
        if name == "publication_numbers" {
            if let (Some(list), Some(n)) = (merged[name].as_array_mut(), value.get(0))
                && !list.contains(n)
            {
                list.push(n.clone());
                c.selected.insert(field);
            }
            continue;
        }
        if d.supplement
            || (d.kind == "patent" && d.review.is_some() && name == "grant_evidence_url")
        {
            continue;
        }
        if keep_date && (name == date || name == &format!("{date}_precision")) {
            if frozen_date && name == date {
                c.frozen_conflicts.insert(field);
            }
            continue;
        }
        if matches!(
            name.as_str(),
            "paper_kind" | "local_sequence" | "patent_kind" | "identifier_type"
        ) && !empty(name, prior)
        {
            c.conflicts.insert(field);
            continue;
        }
        if name.ends_with("_precision") {
            let (v, p) = (value.as_str().unwrap_or(""), prior.as_str().unwrap_or(""));
            if rank(v) <= rank(p) {
                continue;
            }
            c.selected.insert(field);
        } else if !c.select(&field, empty(name, prior)) {
            continue;
        }
        merged[name] = value.clone();
    }
    // Two individually valid partial observations can form an invalid pair.
    // Compare ISO days only where both days are known. A project start may
    // also have a known year without a complete calendar day.
    for (start, end) in [("start_on", "end_on"), ("applied_on", "granted_on")] {
        if let Some(last) = merged[end].as_str()
            && (merged[start].as_str().is_some_and(|first| first > last)
                || (start == "start_on"
                    && last
                        .get(..4)
                        .and_then(|s| s.parse::<i32>().ok())
                        .zip(d.year)
                        .is_some_and(|(end_year, year)| year > end_year)))
        {
            c.conflicts.extend([
                format!("type_details.{start}"),
                format!("type_details.{end}"),
            ]);
        }
    }
    if merged["amount"].is_null() != merged["currency"].is_null() {
        c.conflicts
            .extend(["type_details.amount".into(), "type_details.currency".into()]);
    }
    d.details = merged;
    d.venue = d.details["venue"]
        .as_str()
        .filter(|s| s.chars().count() <= 300)
        .map(str::to_owned);
    Ok(c)
}
