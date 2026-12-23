use crate::common::*;
use axum::{
    Json,
    extract::{Path, State, rejection::PathRejection},
};
use serde_json::{Value, json};
use share_core::AppState;
use uuid::Uuid;

type EntityPath = std::result::Result<Path<(String, Uuid)>, PathRejection>;

pub async fn correction_target(
    State(state): State<AppState>,
    Auth(context): Auth,
    path: EntityPath,
) -> Result<Json<Value>> {
    let session = context.require_session()?;
    let Path((kind, id)) = path.map_err(|_| invalid("路径标识错误"))?;
    let sql = match kind.as_str() {
        "achievement" => "SELECT jsonb_build_object('version',version,'title',title,'type',type,
            'statistical_year',statistical_year,'keywords',keywords,'type_details',type_details,
            'summary',concat_ws(' · ',type,statistical_year,venue))
            FROM achievements WHERE public_id=$1 AND (publication_status='published'
            OR (publication_status IN ('hidden','pending_review') AND ($2 OR EXISTS (
                SELECT FROM contributions c JOIN ownership_bindings b ON b.scholar_id=c.scholar_id
                WHERE c.achievement_id=achievements.id AND c.status='confirmed'
                AND b.status='active' AND b.account_id=$3))))",
        "scholar" => "SELECT jsonb_build_object('version',version,'name',name,
            'aliases',aliases,'biography',biography)
            FROM scholars WHERE public_id=$1 AND (publication_status='published'
            OR (publication_status IN ('hidden','candidate') AND ($2 OR EXISTS (
                SELECT FROM ownership_bindings b WHERE b.scholar_id=scholars.id
                AND b.status='active' AND b.account_id=$3))))",
        _ => return Err(invalid("更正对象类型无效")),
    };
    let row = sqlx::query_scalar(sql)
        .bind(id)
        .bind(session.is_admin)
        .bind(session.account_db_id)
        .fetch_one(&state.pool)
        .await
        .map_err(db)?;
    Ok(Json(correction_view(&kind, id, &row)))
}

fn correction_view(kind: &str, id: Uuid, row: &Value) -> Value {
    let (title, summary, names) = if kind == "scholar" {
        (&row["name"], row["biography"].as_str(), ["name", "aliases", "biography"])
    } else {
        (&row["title"], row["summary"].as_str(), ["title", "statistical_year", "keywords"])
    };
    let mut fields: Vec<_> = names.iter().map(|name| {
        json!({"field_name":name,"current_value":row[*name]})
    }).collect();
    // 仅返回更正接口支持的描述字段，缺失值与 apply_patch 的旧值比较一致。
    let details: &[&str] = match row["type"].as_str() {
        Some("paper") => &["paper_kind", "venue", "abstract", "open_access_url", "published_on"],
        Some("patent") => &["patent_kind", "legal_status", "applied_on", "applied_on_precision",
            "granted_on", "granted_on_precision", "grant_evidence_url"],
        Some("project") => &["program", "status", "amount", "currency", "start_on",
            "start_on_precision", "end_on", "end_on_precision"],
        Some("award") => &["issuer", "release_status", "announcement_date",
            "announcement_date_precision", "announcement_url"],
        _ => &[],
    };
    for name in details {
        fields.push(json!({"field_name":format!("type_details.{name}"),
            "current_value":row["type_details"][*name]}));
    }
    json!({"target_type":kind,"target_id":id,"version":row["version"],"title":title,
        "summary":summary.unwrap_or_default(),"editable_fields":fields})
}

pub async fn entity(
    State(state): State<AppState>,
    Auth(context): Auth,
    path: EntityPath,
) -> Result<Json<Value>> {
    context.require_admin()?;
    let Path((kind, id)) = path.map_err(|_| invalid("路径标识错误"))?;
    check(matches!(kind.as_str(), "achievement" | "scholar" | "organization"))?;
    sqlx::query_scalar(include_str!("entity.sql"))
        .bind(kind)
        .bind(id)
        .fetch_one(&state.pool)
        .await
        .map(Json)
        .map_err(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correction_fields_preserve_types_and_exclude_identifiers() {
        let id = Uuid::new_v4();
        let row = json!({"version":4,"type":"paper","title":"论文","keywords":["关键词"],
            "type_details":{"doi":"标识","venue":"会议"}});
        let view = correction_view("achievement", id, &row);
        let fields = view["editable_fields"].as_array().unwrap();
        assert_eq!(view["version"], 4);
        assert!(fields.contains(&json!({"field_name":"type_details.venue","current_value":"会议"})));
        assert!(fields.contains(&json!({"field_name":"statistical_year","current_value":null})));
        assert!(fields.contains(&json!({"field_name":"keywords","current_value":["关键词"]})));
        assert!(!fields.iter().any(|field| field["field_name"] == "type_details.doi"));
        let scholar = correction_view("scholar", id, &json!({"name":"张三","aliases":[],"version":1}));
        assert_eq!(scholar["title"], "张三");
        assert_eq!(scholar["editable_fields"].as_array().unwrap().len(), 3);
    }
}
