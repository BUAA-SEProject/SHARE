use super::*;
use axum::extract::{
    Multipart,
    multipart::{MultipartError, MultipartRejection},
};
use chrono::{DateTime, Utc};
use object_store::{
    ObjectStore,
    aws::{AmazonS3, AmazonS3Builder},
    path::Path as Key,
};

pub(super) const MAX: usize = 20 * 1024 * 1024;
pub(super) fn large() -> AppError {
    AppError::PayloadTooLarge("文件、行数、单行或页数超过限制".into())
}
pub(super) struct Upload {
    pub format: String,
    pub hash: String,
    bytes: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Preview {
    pub source_id: String,
    file_ref: String,
    mapping_version: String,
    data_scope: String,
}

fn multipart(e: MultipartError) -> AppError {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        large()
    } else {
        invalid("上传数据无效")
    }
}
pub(super) async fn upload(
    a: Admin,
    m: std::result::Result<Multipart, MultipartRejection>,
) -> Reply {
    let mut m = m.map_err(|_| invalid("需要 multipart/form-data"))?;
    let (mut bytes, mut format) = (None, None);
    while let Some(mut f) = m.next_field().await.map_err(multipart)? {
        let file = match f.name() {
            Some("file_bytes") if bytes.is_none() => true,
            Some("declared_format") if format.is_none() => false,
            _ => return Err(invalid("未知字段或字段重复")),
        };
        let mut data = Vec::new();
        while let Some(chunk) = f.chunk().await.map_err(multipart)? {
            if data.len() + chunk.len() > if file { MAX } else { 5 } {
                return Err(large());
            }
            data.extend_from_slice(&chunk)
        }
        if file {
            bytes = Some(data)
        } else {
            format = Some(String::from_utf8(data).map_err(|_| invalid("格式无效"))?)
        }
    }
    let bytes = bytes.ok_or_else(|| invalid("缺少文件"))?;
    let format = format.ok_or_else(|| invalid("缺少格式"))?;
    ensure(!bytes.is_empty() && matches!(format.as_str(), "jsonl" | "pdf"))?;
    let hash = sha256_hex(&bytes);
    a.write(Change::Upload(Upload {
        bytes,
        format,
        hash,
    }))
    .await
}
pub(super) fn bucket(cfg: &AppConfig) -> Result<AmazonS3> {
    let endpoint = cfg.s3_endpoint.as_deref().ok_or_else(unavailable)?;
    AmazonS3Builder::new()
        .with_endpoint(endpoint)
        .with_region(&cfg.s3_region)
        .with_bucket_name(&cfg.s3_bucket_raw_sources)
        .with_allow_http(endpoint.starts_with("http://"))
        .with_virtual_hosted_style_request(false)
        .with_access_key_id(cfg.s3_access_key.as_deref().ok_or_else(unavailable)?)
        .with_secret_access_key(cfg.s3_secret_key.as_deref().ok_or_else(unavailable)?)
        .build()
        .map_err(|_| unavailable())
}
struct Report {
    rows: i32,
    invalid: i32,
    samples: Vec<Value>,
    estimate: Option<i32>,
}
fn inspect(bytes: &[u8], format: &str, types: &[String]) -> Result<Report> {
    if bytes.len() > MAX {
        return Err(large());
    }
    let mut r = Report {
        rows: 0,
        invalid: 0,
        samples: vec![],
        estimate: None,
    };
    if format == "pdf" {
        let image = || invalid("不支持，需先提供文本版");
        ensure(bytes.starts_with(b"%PDF-"))?;
        let doc = lopdf::Document::load_mem(bytes).map_err(|_| invalid("PDF 无法识别"))?;
        ensure(!doc.is_encrypted())?;
        let pages = doc.get_pages();
        if pages.len() > 200 {
            return Err(large());
        }
        for page in pages.keys() {
            let text = doc.extract_text(&[*page]).unwrap_or_default();
            if text.trim().is_empty() {
                continue;
            }
            r.rows += 1;
            if r.samples.len() < 20 {
                r.samples.push(json!({"locator":format!("page:{page}"),"raw_fields":{"text":text.chars().take(4000).collect::<String>()},"mapped_fields":null,"issues":[],"disposition":"ready"}))
            }
        }
        if r.rows == 0 {
            return Err(image());
        }
    } else {
        let text = std::str::from_utf8(bytes).map_err(|_| invalid("JSONL 必须为 UTF-8"))?;
        let mut recognized = false;
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            if i >= 10000 || line.len() > 1024 * 1024 {
                return Err(large());
            }
            r.rows += 1;
            let raw = serde_json::from_str::<Value>(line)
                .ok()
                .filter(|v| v.is_object() && !line.contains("\\u0000"));
            recognized |= raw.is_some();
            let v = raw.as_ref().unwrap_or(&Value::Null);
            let kind = v["kind"].as_str().or(v["type"].as_str());
            let issue = if raw.is_none() {
                Some(("INVALID_ROW", "无法解析来源对象", "quarantine"))
            } else if kind.is_some_and(|k| !types.is_empty() && !types.iter().any(|s| s == k)) {
                Some(("OUT_OF_SCOPE", "成果类型超出来源范围", "out_of_scope"))
            } else if !types.is_empty() && v["title"].as_str().is_none_or(|s| !valid(s, 500)) {
                Some(("MISSING_TITLE", "缺少有效题名", "quarantine"))
            } else {
                None
            };
            if issue.is_some() {
                r.invalid += 1
            }
            if i < 20 {
                let (issues, disposition) = match issue {
                    Some((code, message, d)) => (
                        json!([{"code":code,"message":message,"field":null,"severity":"error"}]),
                        d,
                    ),
                    None => (json!([]), "ready"),
                };
                let mut fields = raw.unwrap_or_else(|| json!({}));
                mask(&mut fields);
                r.samples.push(json!({"locator":format!("line:{}",i+1),"raw_fields":fields,"mapped_fields":null,"issues":issues,"disposition":disposition}));
            }
        }
        if !recognized {
            return Err(invalid("未识别出 JSONL 来源对象"));
        }
        r.estimate = Some(r.rows);
    }
    Ok(r)
}
fn mask(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                if sensitive(k) {
                    *x = json!("[REDACTED]")
                } else {
                    mask(x)
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(mask),
        Value::String(s) if sensitive(s) => *s = "[REDACTED]".into(),
        _ => (),
    }
}
async fn scan(bytes: Vec<u8>, format: String, types: Vec<String>) -> Result<(Vec<u8>, Report)> {
    tokio::task::spawn_blocking(move || {
        let r = inspect(&bytes, &format, &types)?;
        Ok((bytes, r))
    })
    .await
    .map_err(|_| invalid("无法解析文件"))?
}
pub(super) async fn store(tx: &mut PgTx<'_>, a: &Admin, v: Upload) -> Result<Value> {
    let (bytes, _) = scan(v.bytes, v.format.clone(), vec![]).await?;
    let size = bytes.len() as i64;
    let key = format!("imports/{}", Uuid::new_v4());
    let (id,expires):(Uuid,DateTime<Utc>)=sqlx::query_as("INSERT INTO stored_import_files(uploader_account_id,declared_format,object_key,sha256,byte_size,expires_at) VALUES($1,$2,$3,$4,$5,now()+interval '24 hours') RETURNING public_id,expires_at").bind(a.user.account_db_id).bind(&v.format).bind(&key).bind(&v.hash).bind(size).fetch_one(&mut **tx).await.map_err(db)?;
    bucket(&a.state.config)?
        .put(&Key::from(key), bytes.into())
        .await
        .map_err(|_| unavailable())?;
    Ok(
        json!({"file_ref":id,"sha256":v.hash,"size_bytes":size,"format":v.format,"uploaded_by":a.user.account_public_id.0,"expires_at":expires}),
    )
}
fn expired() -> AppError {
    AppError::Gone {
        code: "PREVIEW_EXPIRED",
        message: "上传或预览已过期".into(),
    }
}
async fn read(a: &Admin, row: &PgRow) -> Result<Vec<u8>> {
    if row.get::<i64, _>("uploader_account_id") != a.user.account_db_id {
        return Err(AppError::Forbidden("仅限上传者".into()));
    }
    if row.get::<DateTime<Utc>, _>("expires_at") <= Utc::now() {
        return Err(expired());
    }
    let obj = bucket(&a.state.config)?
        .get(&Key::from(row.get::<String, _>("object_key")))
        .await
        .map_err(|e| match e {
            object_store::Error::NotFound { .. } => conflict(),
            _ => unavailable(),
        })?;
    if obj.meta.size != row.get::<i64, _>("byte_size") as u64 {
        return Err(conflict());
    }
    let bytes = obj.bytes().await.map_err(|_| unavailable())?;
    if sha256_hex(&bytes) != row.get::<String, _>("sha256") {
        return Err(conflict());
    }
    Ok(bytes.to_vec())
}
pub(super) async fn preview(tx: &mut PgTx<'_>, a: &Admin, v: Preview) -> Result<Value> {
    data_scope(&v.data_scope)?;
    ensure(valid(&v.mapping_version, 64))?;
    let source = sources::lock(tx, uuid(&v.source_id)?).await?;
    ensure(source.get::<String, _>("acquisition_method") == "file")?;
    if source.get::<String, _>("mapping_version") != v.mapping_version {
        return Err(conflict());
    }
    let file = sqlx::query("SELECT * FROM stored_import_files WHERE public_id=$1 FOR UPDATE")
        .bind(uuid(&v.file_ref)?)
        .fetch_one(&mut **tx)
        .await
        .map_err(db)?;
    let bytes = read(a, &file).await?;
    let format = file.get::<String, _>("declared_format");
    let hash = file.get::<String, _>("sha256");
    let (_, r) = scan(bytes, format.clone(), source.get("allowed_types")).await?;
    let (id,expires):(Uuid,DateTime<Utc>)=sqlx::query_as("INSERT INTO import_previews(uploader_account_id,source_id,source_version,import_file_id,file_sha256,mapping_version,data_scope,total_rows,invalid_rows,estimated_records,sample_rows,expires_at)
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,least(clock_timestamp()+interval '30 minutes',$12)) RETURNING public_id,expires_at")
 .bind(a.user.account_db_id).bind(source.get::<i64,_>("id")).bind(source.get::<i64,_>("version")).bind(file.get::<i64,_>("id")).bind(&hash).bind(&v.mapping_version).bind(v.data_scope).bind(r.rows).bind(r.invalid).bind(r.estimate).bind(json!(r.samples)).bind(file.get::<DateTime<Utc>,_>("expires_at")).fetch_one(&mut **tx).await.map_err(db)?;
    Ok(
        json!({"preview_id":id,"source_id":v.source_id,"file_sha256":hash,"format":format,"mapping_version":v.mapping_version,"sample_rows":r.samples,"invalid_rows":r.invalid,"estimated_records":r.estimate,"expires_at":expires}),
    )
}
pub(super) async fn consume(
    tx: &mut PgTx<'_>,
    a: &Admin,
    s: &PgRow,
    id: Uuid,
    v: &tasks::Create,
) -> Result<i64> {
    let row=sqlx::query("SELECT f.*,p.id pid,p.uploader_account_id owner,p.source_id,p.source_version,p.file_sha256,p.mapping_version,p.data_scope,p.consumed_at IS NOT NULL used,p.expires_at<=clock_timestamp() expired FROM import_previews p JOIN stored_import_files f ON f.id=p.import_file_id WHERE p.public_id=$1 FOR UPDATE OF p,f").bind(id).fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(||invalid("预览不存在"))?;
    if row.get::<i64, _>("owner") != a.user.account_db_id {
        return Err(AppError::Forbidden("仅限预览所有者".into()));
    }
    if row.get::<bool, _>("used") {
        return Err(conflict());
    }
    if row.get::<bool, _>("expired") {
        return Err(expired());
    }
    if row.get::<i64, _>("source_id") != s.get::<i64, _>("id")
        || row.get::<i64, _>("source_version") != s.get::<i64, _>("version")
        || row.get::<String, _>("mapping_version") != v.mapping_version
        || row.get::<String, _>("data_scope") != v.data_scope
        || row.get::<String, _>("file_sha256") != row.get::<String, _>("sha256")
        || v.scope
            .get("file_ref")
            .is_some_and(|x| *x != json!(row.get::<Uuid, _>("public_id")))
        || ["sha256", "file_sha256"].iter().any(|k| {
            v.scope
                .get(*k)
                .is_some_and(|x| *x != row.get::<String, _>("sha256"))
        })
    {
        return Err(conflict());
    }
    read(a, &row).await?;
    let pid = row.get::<i64, _>("pid");
    if sqlx::query("UPDATE import_previews SET consumed_at=clock_timestamp() WHERE id=$1 AND consumed_at IS NULL AND expires_at>clock_timestamp()").bind(pid).execute(&mut **tx).await.map_err(db)?.rows_affected()!=1{return Err(expired())}
    Ok(pid)
}
pub(super) async fn cleanup(state: &AppState) -> Result<()> {
    let mut tx = state.pool.begin().await.map_err(db)?;
    let old:Vec<(i64,String)>=sqlx::query_as("SELECT id,object_key FROM stored_import_files f WHERE expires_at<=now() AND NOT EXISTS(SELECT 1 FROM import_previews p WHERE p.import_file_id=f.id AND consumed_at IS NOT NULL) LIMIT 20 FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await.map_err(db)?;
    for (id, key) in old {
        sqlx::query("DELETE FROM import_previews WHERE import_file_id=$1 AND consumed_at IS NULL")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        sqlx::query("DELETE FROM stored_import_files WHERE id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        match bucket(&state.config)?.delete(&Key::from(key)).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => (),
            Err(_) => return Err(unavailable()),
        }
    }
    tx.commit().await.map_err(db)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_and_bad_rows() {
        let data = "{}\n".repeat(22) + "broken";
        let r = inspect(data.as_bytes(), "jsonl", &[]).unwrap();
        assert_eq!((r.rows, r.invalid, r.samples.len()), (23, 1, 20));
        for data in ["{}\n".repeat(10001), " ".repeat(1048577)] {
            assert!(matches!(
                inspect(data.as_bytes(), "jsonl", &[]),
                Err(AppError::PayloadTooLarge(_))
            ))
        }
        assert!(inspect(&[255], "jsonl", &[]).is_err());
        assert!(inspect(b"not a PDF", "pdf", &[]).is_err());
    }

    #[test]
    fn ac32_pdf() {
        use lopdf::{Document, Object, Stream, dictionary};
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let font =
            doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
        let resources = doc.add_object(dictionary! {"Font"=>dictionary!{"F1"=>font}});
        let content = doc.add_object(Stream::new(
            dictionary! {},
            b"BT /F1 12 Tf 20 20 Td (test title) Tj ET".to_vec(),
        ));
        let page = doc.add_object(dictionary! {"Type"=>"Page","Parent"=>pages,"Contents"=>content});
        doc.objects.insert(pages,Object::Dictionary(dictionary!{"Type"=>"Pages","Kids"=>vec![page.into()],"Count"=>1,"Resources"=>resources,"MediaBox"=>vec![0.into(),0.into(),300.into(),300.into()]}));
        let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
        doc.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        assert_eq!(inspect(&bytes, "pdf", &[]).unwrap().rows, 1);
        doc.objects.insert(
            content,
            Object::Stream(Stream::new(dictionary! {}, b"q 0 0 40 40 re f Q".to_vec())),
        );
        bytes.clear();
        doc.save_to(&mut bytes).unwrap();
        assert!(
            inspect(&bytes, "pdf", &[])
                .err()
                .unwrap()
                .to_string()
                .contains("文本版")
        );
        assert!(matches!(
            inspect(&vec![0; MAX + 1], "pdf", &[]),
            Err(AppError::PayloadTooLarge(_))
        ));
    }
}
