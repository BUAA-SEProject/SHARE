use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use share_core::AppError;
use share_storage::StorageError;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::{NameMatch, PinyinName, configured_model, normalized_name};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CandidateQuery {
    organization_id: Option<Uuid>,
    limit: Option<usize>,
}

#[derive(FromRow, Serialize)]
struct Scholar {
    #[serde(skip)]
    organization_id: Uuid,
    #[serde(skip)]
    organization_name: String,
    #[serde(skip)]
    published: bool,
    id: Uuid,
    version: i64,
    name: String,
    work_count: i64,
    sample_titles: Vec<String>,
}

#[derive(FromRow, Serialize)]
struct Contribution {
    #[serde(skip)]
    organization_id: Uuid,
    contribution_id: Uuid,
    version: i64,
    raw_name: String,
    role_code: String,
    achievement_id: Uuid,
    achievement_type: String,
    achievement_title: String,
    statistical_year: Option<i32>,
    source_url: Option<String>,
}

#[derive(Serialize)]
struct Candidate<'a> {
    pair_kind: &'static str,
    organization_id: Uuid,
    organization_name: &'a str,
    match_reason: &'static str,
    rule_score: f64,
    primary_scholar: &'a Scholar,
    secondary_scholar: Option<&'a Scholar>,
    unlinked_contributions: &'a [Contribution],
}

impl<'a> Candidate<'a> {
    fn new(
        mut primary: &'a Scholar,
        mut secondary: Option<&'a Scholar>,
        rows: &'a [Contribution],
        (reason, score): NameMatch,
    ) -> Self {
        if let Some(other) = secondary
            && (other.work_count, other.published) > (primary.work_count, primary.published)
        {
            secondary = Some(primary);
            primary = other;
        }
        Self {
            pair_kind: if secondary.is_some() {
                "scholar_merge"
            } else {
                "contribution_link"
            },
            organization_id: primary.organization_id,
            organization_name: &primary.organization_name,
            match_reason: reason,
            rule_score: score,
            primary_scholar: primary,
            secondary_scholar: secondary,
            unlinked_contributions: rows,
        }
    }
}

fn recall<'a>(
    scholars: &'a [Scholar],
    rows: &'a [Contribution],
    limit: usize,
) -> Vec<Candidate<'a>> {
    let mut items = Vec::new();
    let mut index: BTreeMap<(Uuid, String), Vec<&Scholar>> = BTreeMap::new();
    for scholar in scholars {
        let key = normalized_name(&scholar.name);
        if key.is_empty() {
            continue;
        }
        let same = index.entry((scholar.organization_id, key)).or_default();
        for other in same.iter() {
            items.push(Candidate::new(
                other,
                Some(scholar),
                &[],
                ("exact_name", 0.85),
            ));
        }
        same.push(scholar);
    }
    let mut match_han =
        |org: Uuid, name: &str, secondary: Option<&'a Scholar>, group: &'a [Contribution]| {
            if let Some(py) = PinyinName::from_han(name) {
                for key in py.keys() {
                    if let Some(matches) = index.get(&(org, key)) {
                        for primary in matches {
                            if let Some(reason) = py.matches(&primary.name) {
                                items.push(Candidate::new(primary, secondary, group, reason));
                            }
                        }
                    }
                }
            }
        };
    for scholar in scholars {
        match_han(scholar.organization_id, &scholar.name, Some(scholar), &[]);
    }
    // SQL 按机构和原始署名排序，同名的多项贡献共用一个候选。
    for group in
        rows.chunk_by(|a, b| a.organization_id == b.organization_id && a.raw_name == b.raw_name)
    {
        for chunk in group.chunks(50) {
            match_han(chunk[0].organization_id, &chunk[0].raw_name, None, chunk);
        }
    }
    items.sort_by(|a, b| {
        b.rule_score.total_cmp(&a.rule_score).then_with(|| {
            b.primary_scholar
                .work_count
                .cmp(&a.primary_scholar.work_count)
        })
    });
    let mut seen = HashSet::new();
    items.retain(|item| {
        let id = item.primary_scholar.id;
        if let Some(other) = item.secondary_scholar {
            seen.insert((id.min(other.id), id.max(other.id)))
        } else {
            seen.insert((id, item.unlinked_contributions[0].contribution_id))
        }
    });
    items.truncate(limit);
    items
}

pub(crate) async fn list(pool: &PgPool, query: CandidateQuery) -> Result<Value, AppError> {
    let limit = query.limit.unwrap_or(30).clamp(1, 100);
    let pool_size = (limit * 20) as i64;
    // 先按本人署名机构和学者选取候选，再读取样本题名。
    let scholars = sqlx::query_as::<_, Scholar>(
        r#"
        WITH candidates AS (
            SELECT c.affiliation_org_id, c.scholar_id, count(DISTINCT a.id) AS work_count
            FROM contributions c
            JOIN scholars s ON s.id=c.scholar_id
            JOIN achievements a ON a.id=c.achievement_id
            JOIN organizations o ON o.id=c.affiliation_org_id AND o.status='active'
            WHERE c.status='confirmed' AND s.data_scope='real'
              AND s.publication_status IN ('published','candidate')
              AND a.data_scope='real' AND a.publication_status='published'
              AND ($1::uuid IS NULL OR o.public_id=$1)
            GROUP BY c.affiliation_org_id, c.scholar_id
            ORDER BY work_count DESC, c.affiliation_org_id, c.scholar_id LIMIT $2
        )
        SELECT o.public_id AS organization_id, o.canonical_name AS organization_name,
               s.public_id AS id, s.version, s.name, s.publication_status='published' AS published,
               p.work_count, ARRAY(
                   SELECT a.title::text FROM achievements a
                   WHERE a.data_scope='real' AND a.publication_status='published'
                     AND a.id IN (SELECT c.achievement_id FROM contributions c
                         WHERE c.scholar_id=p.scholar_id AND c.status='confirmed'
                           AND c.affiliation_org_id=p.affiliation_org_id)
                   ORDER BY a.statistical_year DESC NULLS LAST, a.id LIMIT 3
               ) AS sample_titles
        FROM candidates p JOIN scholars s ON s.id=p.scholar_id
        JOIN organizations o ON o.id=p.affiliation_org_id
        ORDER BY p.work_count DESC, p.affiliation_org_id, p.scholar_id
    "#,
    )
    .bind(query.organization_id)
    .bind(pool_size)
    .fetch_all(pool)
    .await
    .map_err(StorageError::from)?;
    let organizations: Vec<_> = scholars.iter().map(|s| s.organization_id).collect();
    let mut rows = sqlx::query_as::<_, Contribution>(
        r#"
        SELECT o.public_id AS organization_id, c.public_id AS contribution_id, c.version,
               c.raw_name, c.role_code, a.public_id AS achievement_id, a.type AS achievement_type,
               a.title AS achievement_title, a.statistical_year::int AS statistical_year,
               (SELECT r.source_url FROM source_records r
                WHERE r.achievement_id=a.id AND r.data_scope='real' AND r.source_url IS NOT NULL
                ORDER BY (c.evidence @> jsonb_build_array(jsonb_build_object('source_record_id',r.public_id))) DESC,
                         r.id DESC LIMIT 1) AS source_url
        FROM contributions c
        JOIN achievements a ON a.id=c.achievement_id
        JOIN organizations o ON o.id=c.affiliation_org_id
        WHERE c.scholar_id IS NULL AND c.status='unresolved'
          AND a.data_scope='real' AND a.publication_status='published'
          AND o.public_id=ANY($1::uuid[])
          AND c.raw_name COLLATE "C" ~ '[一-鿿㐀-䶿]'
        ORDER BY organization_id, raw_name, contribution_id LIMIT $2
    "#,
    )
    .bind(&organizations)
    .bind(pool_size)
    .fetch_all(pool)
    .await
    .map_err(StorageError::from)?;
    for row in &mut rows {
        row.source_url = row
            .source_url
            .take()
            .filter(|url| crate::scholar_input::public_host(url).is_some());
    }
    let items = recall(&scholars, &rows, limit);
    let model = configured_model();
    Ok(json!({"ai_configured":model.is_some(),"model":model,"items":items}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_within_institution_and_groups_unlinked_rows() {
        let scholar = |id, org, name: &str, work_count| Scholar {
            organization_id: Uuid::from_u128(org),
            organization_name: "甲大学".into(),
            published: true,
            id: Uuid::from_u128(id),
            name: name.into(),
            version: 2,
            work_count,
            sample_titles: Vec::new(),
        };
        let scholars = [
            scholar(1, 1, "张大义", 5),
            scholar(2, 1, "Dayi Zhang", 2),
            scholar(3, 1, "D. Zhang", 7),
            scholar(4, 2, "Dayi Zhang", 8),
            scholar(5, 3, "孙明", 2),
            scholar(6, 3, "孙 明", 3),
            scholar(1, 4, "张大义", 1),
            scholar(2, 4, "Dayi Zhang", 3),
        ];
        let rows = [1, 2].map(|id| Contribution {
            organization_id: Uuid::from_u128(1),
            contribution_id: Uuid::from_u128(id),
            version: 3,
            raw_name: "张大义".into(),
            role_code: "author".into(),
            achievement_id: Uuid::from_u128(id),
            achievement_type: "paper".into(),
            achievement_title: "论文".into(),
            statistical_year: None,
            source_url: Some(format!("https://openalex.org/W{id}")),
        });
        let items = recall(&scholars, &rows, 10);
        assert_eq!(items.len(), 5);
        assert_eq!(items[0].pair_kind, "scholar_merge");
        assert_eq!(items[0].primary_scholar.work_count, 5);
        assert_eq!(items[1].pair_kind, "contribution_link");
        assert_eq!(items[1].primary_scholar.id, scholars[1].id);
        assert_eq!(items[1].unlinked_contributions.len(), 2);
        assert_eq!(
            json!(items[1])["unlinked_contributions"][0]["source_url"],
            "https://openalex.org/W1"
        );
        assert_eq!(items[2].match_reason, "exact_name");
        assert_eq!(items[3].match_reason, "initial_match");
        assert_eq!(recall(&scholars, &rows, 2).len(), 2);
    }
}
