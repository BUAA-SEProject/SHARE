mod support;

use serde_json::{Value, json};
use share_core::tx_handoffs::AutoReviewCaseInput;
use share_mod_governance::review_case_tx_writer;
use support::{Fixture, User, proof};
use uuid::Uuid;

#[tokio::test]
async fn topics_organizations_merge_and_replay() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    sqlx::query("INSERT INTO topics(system,system_version,code,name) VALUES('topic','topic-v1','01','计算机科学'),('topic','topic-v1','02','数据管理')").execute(pool).await.unwrap();
    let page = fixture
        .get(
            None,
            "/topics?system=topic&system_version=topic-v1&page_size=1",
            200,
        )
        .await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["next_cursor"], "1");
    fixture.get(None, "/organizations?cursor=abc", 422).await;
    let path = "/admin/organizations";
    let (_, source) = fixture.source().await;
    let first = json!({"expected_version":0,"reason":"登记","organization_spec":{"name":"甲大学","aliases":["甲校"],"country_code":"CN","source_mappings":[]}});
    let key = Uuid::new_v4();
    fixture
        .request(
            Some(&fixture.admin),
            path,
            Some(first.clone()),
            Some(key),
            false,
            403,
        )
        .await;
    let survivor = fixture
        .request(
            Some(&fixture.admin),
            path,
            Some(first.clone()),
            Some(key),
            true,
            200,
        )
        .await;
    let replay = fixture
        .request(
            Some(&fixture.admin),
            path,
            Some(first.clone()),
            Some(key),
            true,
            200,
        )
        .await;
    assert_eq!(survivor, replay);
    let mut second = first;
    second["organization_spec"] = json!({"name":"旧校名","aliases":["Old School"],"country_code":null,
        "source_mappings":[{"source_id":source,"source_name":"公开目录","source_organization_key":"001","evidence":proof()}],
        "email_domains":[{"domain":"OLD.EXAMPLE.ORG","public_basis":"公开网站","verified_at":"2025-01-01T00:00:00Z","status":"active"}]});
    let conflict = fixture
        .request(
            Some(&fixture.admin),
            path,
            Some(second.clone()),
            Some(key),
            true,
            409,
        )
        .await;
    assert_eq!(conflict["code"], "IDEMPOTENCY_KEY_REUSED");
    let old = fixture.post(path, second.clone(), 200).await;
    assert!(old.get("email_domains").is_none());
    second["organization_spec"]["source_mappings"] = json!([]);
    fixture.post(path, second, 409).await;
    let winner = survivor["id"].as_str().unwrap();
    let loser = old["id"].as_str().unwrap();
    let (paper, _) = fixture.paper("published").await;
    sqlx::query("INSERT INTO achievement_organizations(achievement_id,organization_id,raw_organization_name,role_code,confirmed,evidence)
        SELECT $1,id,canonical_name,'affiliation',true,$2 FROM organizations").bind(paper).bind(proof()).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO contributions(achievement_id,raw_name,role_code,affiliation_org_id) SELECT $1,'作者','author',id FROM organizations WHERE public_id::text=$2")
        .bind(paper).bind(loser).execute(pool).await.unwrap();
    let mut merge = json!({"organization_ids":[loser],"survivor_id":winner,"expected_versions":{(winner):1,(loser):2},"reason":"同一单位"});
    fixture
        .post("/admin/organizations/merge", merge.clone(), 409)
        .await;
    merge["expected_versions"][loser] = json!(1);
    let result = fixture
        .post("/admin/organizations/merge", merge.clone(), 200)
        .await;
    assert_eq!(result["new_version"], 2);
    let affected:Vec<Uuid>=sqlx::query_scalar("SELECT jsonb_array_elements_text(payload->'affected_org_ids')::uuid FROM outbox_events WHERE event_type='ACHIEVEMENT_UPSERTED'")
        .fetch_all(pool).await.unwrap();
    assert!(
        affected.contains(&winner.parse().unwrap()) && affected.contains(&loser.parse().unwrap())
    );
    fixture.post("/admin/organizations/merge", merge, 409).await;
    let page = fixture
        .get(None, "/organizations?q=old%20school", 200)
        .await;
    assert_eq!(page["items"][0]["id"], winner);
    assert_eq!(
        page["items"][0]["source_mappings"][0]["source_id"],
        json!(source)
    );
    for path in ["/organizations", "/organizations?status=merged"] {
        let page = fixture.get(None, path, 200).await;
        assert_eq!(page["items"][0]["id"], winner);
    }
    for literal in ["%25", "_", "%5C"] {
        let page = fixture
            .get(None, &format!("/organizations?q={literal}"), 200)
            .await;
        assert_eq!(page["total"], 0);
    }
    let migrated:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM organizations o JOIN organizations old ON old.merged_into_id=o.id
        JOIN organization_email_domains d ON d.organization_id=o.id JOIN contributions c ON c.affiliation_org_id=o.id
        JOIN achievement_organizations rel ON rel.organization_id=o.id WHERE o.public_id::text=$1 AND d.domain='old.example.org'
        AND old.status='merged' AND jsonb_array_length(rel.evidence)=2) AND (SELECT count(*) FROM achievement_organizations)=1")
        .bind(winner).fetch_one(pool).await.unwrap();
    assert!(migrated);
    fixture.finish().await;
}

fn resolve(payload: Value) -> Value {
    json!({"decision":payload["decision"],"expected_version":1,"decision_payload":payload,"reason":"人工核实","evidence":proof()})
}

#[tokio::test]
async fn create_and_link_only_case_sources() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let (source, _) = fixture.source().await;
    let records:Vec<Uuid>=sqlx::query_scalar("INSERT INTO source_records(source_id,source_record_key,payload_hash,raw_object_key,use_basis,data_scope,rule_version,quality_status,fetched_at)
        SELECT $1,seq::text,repeat('a',64),'fixture','公开资料','real','v1','pending_link',now() FROM generate_series(1,3) seq RETURNING public_id")
        .bind(source).fetch_all(pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let writer = review_case_tx_writer();
    let mut cases = Vec::new();
    for record in &records {
        let case = writer
            .open_auto_case(
                &mut tx,
                AutoReviewCaseInput {
                    case_type: "identity_unknown".into(),
                    severity: "S2".into(),
                    target_type: Some("source_record".into()),
                    target_public_id: Some(*record),
                    source_record_ids: vec![*record],
                    quarantine_reason: None,
                    candidates: json!([]),
                },
            )
            .await
            .unwrap();
        cases.push(format!("/admin/review-cases/{}/resolve", case.0));
    }
    tx.commit().await.unwrap();
    let mut create = resolve(
        json!({"decision":"create","target_type":"achievement","achievement_spec":{
            "type":"paper","title":"公开论文","statistical_year":2024,"date_precision":"year","data_scope":"real",
            "type_details":{"type":"paper","paper_kind":"article","doi":"10.1/EXAMPLE","venue":null,"published_on":null,"abstract":null,"open_access_url":null},
            "source_url":"https://example.org/paper","source_explanation":"公开目录","people":[],"organizations":[],"topic_ids":[],"keywords":[]
        }}),
    );
    create["decision_payload"]["achievement_spec"]["type_details"]["unknown"] = json!(1);
    fixture.post(&cases[0], create.clone(), 422).await;
    create["decision_payload"]["achievement_spec"]["type_details"]
        .as_object_mut()
        .unwrap()
        .remove("unknown");
    let created = fixture.post(&cases[0], create, 200).await;
    let paper = created["target_id"].as_str().unwrap();
    let mut link = resolve(
        json!({"decision":"link","target_type":"achievement","target_id":paper,"target_version":2}),
    );
    fixture.post(&cases[1], link.clone(), 409).await;
    link["decision_payload"]["target_version"] = json!(1);
    fixture.post(&cases[1], link, 200).await;
    fixture
        .post(
            &cases[2],
            resolve(json!({"decision":"out_of_scope","source_record_ids":[records[2]]})),
            200,
        )
        .await;
    let linked:Vec<Uuid>=sqlx::query_scalar("SELECT r.public_id FROM source_records r JOIN achievements a ON a.id=r.achievement_id WHERE a.public_id::text=$1 AND a.doi='10.1/example'")
        .bind(paper).fetch_all(pool).await.unwrap();
    assert_eq!(linked.len(), 2);
    assert!(linked.contains(&records[0]) && linked.contains(&records[1]));
    fixture.finish().await;
}

#[tokio::test]
async fn automatic_case_atomic_patch_and_case_scope() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let (_, paper) = fixture.paper("published").await;
    let writer = review_case_tx_writer();
    let mut tx = pool.begin().await.unwrap();
    let mut input = AutoReviewCaseInput {
        case_type: "field_missing".into(),
        severity: "S4".into(),
        target_type: Some("achievement".into()),
        target_public_id: Some(paper),
        source_record_ids: vec![],
        quarantine_reason: None,
        candidates: json!([]),
    };
    assert!(writer.open_auto_case(&mut tx, input.clone()).await.is_err());
    input.severity = "S2".into();
    let rolled = writer.open_auto_case(&mut tx, input.clone()).await.unwrap();
    tx.rollback().await.unwrap();
    fixture
        .get(
            Some(&fixture.admin),
            &format!("/review-cases/{}", rolled.0),
            404,
        )
        .await;
    let mut tx = pool.begin().await.unwrap();
    let id = writer.open_auto_case(&mut tx, input).await.unwrap().0;
    tx.commit().await.unwrap();
    let page = fixture
        .get(
            Some(&fixture.admin),
            "/admin/review-cases?severity=S2&case_type=field_missing",
            200,
        )
        .await;
    assert_eq!(page["items"][0]["id"], json!(id));
    let path = format!("/admin/review-cases/{id}/resolve");
    for name in [
        "link",
        "create",
        "correct",
        "retain_separate",
        "quarantine",
        "out_of_scope",
    ] {
        fixture
            .post(&path, resolve(json!({"decision":name})), 422)
            .await;
    }
    fixture
        .post(
            &path,
            resolve(json!({"decision":"quarantine","source_record_ids":[Uuid::new_v4()]})),
            422,
        )
        .await;
    let mut patch = resolve(
        json!({"decision":"correct","target_type":"achievement","target_id":paper,"target_version":1,
        "patch":[{"field_name":"title","current_value":"旧值","proposed_value":"新题名","evidence":proof()}]}),
    );
    let key = Uuid::new_v4();
    fixture
        .request(
            Some(&fixture.admin),
            &path,
            Some(patch.clone()),
            Some(key),
            true,
            409,
        )
        .await;
    patch["decision_payload"]["patch"][0]["current_value"] = json!("论文");
    let result = fixture
        .request(
            Some(&fixture.admin),
            &path,
            Some(patch.clone()),
            Some(key),
            true,
            200,
        )
        .await;
    assert_eq!(result["status"], "resolved");
    assert_eq!(result["version"], 2);
    fixture.post(&path, patch, 409).await;
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM field_decisions d JOIN achievements a ON a.public_id=d.target_public_id WHERE a.title='新题名' AND a.version=2 AND d.active").fetch_one(pool).await.unwrap();
    assert_eq!(count, 1);
    fixture.finish().await;
}

#[tokio::test]
async fn governance_recusal_redaction_identity_and_notification() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let submitter = User::new(pool, true).await;
    let (_, paper) = fixture.paper("published").await;
    sqlx::query(
        "UPDATE achievements SET doi='10.1/old',primary_identifier='10.1/old' WHERE public_id=$1",
    )
    .bind(paper)
    .execute(pool)
    .await
    .unwrap();
    let proposal = json!({"kind":"identity","identifier_kind":"doi","current_value":"10.1/old","proposed_value":"10.1/new","evidence":proof()});
    let candidate = json!([{"target_id":paper,"target_type":"achievement","version":1,"display_name":"论文","matched_fields":[],"conflicting_fields":["doi"],"evidence":proof()}]);
    let id:Uuid=sqlx::query_scalar("INSERT INTO review_cases(case_type,severity,target_type,target_public_id,submitter_account_id,proposal,candidates)
        VALUES('governance','S1','achievement',$1,$2,$3,$4) RETURNING public_id").bind(paper).bind(submitter.id).bind(&proposal).bind(candidate).fetch_one(pool).await.unwrap();
    let path = format!("/review-cases/{id}");
    let full = fixture.get(Some(&fixture.admin), &path, 200).await;
    assert_eq!(full["target_version"], 1);
    assert_eq!(full["submitted_by"], json!(submitter.public_id));
    let action = format!("/admin{path}/resolve");
    let request = resolve(
        json!({"decision":"correct","target_type":"achievement","target_id":paper,"target_version":1,"governance_proposal":proposal}),
    );
    fixture
        .request(
            Some(&submitter),
            &action,
            Some(request.clone()),
            Some(Uuid::new_v4()),
            true,
            403,
        )
        .await;
    let mut changed = request.clone();
    changed["decision_payload"]["governance_proposal"]["proposed_value"] = json!("10.1/other");
    fixture.post(&action, changed, 422).await;
    fixture.notifications.fail_next();
    fixture.post(&action, request.clone(), 503).await;
    let rolled_back: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM review_cases WHERE public_id=$1 AND status='open' AND version=1)
        AND EXISTS(SELECT FROM achievements WHERE public_id=$2 AND doi='10.1/old' AND version=1)
        AND NOT EXISTS(SELECT FROM audit_logs WHERE target_public_id=$1)
        AND NOT EXISTS(SELECT FROM outbox_events WHERE object_public_id=$2)",
    )
    .bind(id)
    .bind(paper)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(rolled_back);
    fixture.post(&action, request, 200).await;
    let own = fixture.get(Some(&submitter), &path, 200).await;
    assert_eq!(own["candidates"], json!([]));
    assert_eq!(own["evidence"], proof());
    assert!(own["decision_payload"].is_null());
    assert_eq!(
        fixture.notifications.0.lock().unwrap()[0]
            .recipient_account_id
            .0,
        submitter.public_id
    );
    let doi: String = sqlx::query_scalar("SELECT doi FROM achievements WHERE public_id=$1")
        .bind(paper)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(doi, "10.1/new");
    fixture.finish().await;
}

#[tokio::test]
async fn bound_reviewer_cannot_read_or_decide_disputed_relation() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let owner = User::new(pool, true).await;
    let submitter = User::new(pool, false).await;
    let (paper_key, paper) = fixture.paper("published").await;
    let scholar:i64=sqlx::query_scalar("INSERT INTO scholars(name,normalized_name,publication_status) VALUES('作者','作者','published') RETURNING id")
        .fetch_one(pool).await.unwrap();
    sqlx::query("WITH claim AS (INSERT INTO claim_applications(scholar_id,applicant_account_id,claim_status,control_channel,materials,reviewer_account_id,reviewed_at)
        VALUES($1,$2,'approved','manual',$3,$4,now()) RETURNING id)
        INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) SELECT $1,$2,id FROM claim")
        .bind(scholar).bind(owner.id).bind(proof()).bind(fixture.admin.id).execute(pool).await.unwrap();
    let contribution:Uuid=sqlx::query_scalar("INSERT INTO contributions(achievement_id,scholar_id,role_code,raw_name,status) VALUES($1,$2,'author','作者','confirmed') RETURNING public_id")
        .bind(paper_key).bind(scholar).fetch_one(pool).await.unwrap();
    let proposal = json!({"kind":"person_relation","contribution_id":contribution,"action":"unlink","expected_version":1,"proposed_scholar_id":null,"evidence":proof()});
    let id:Uuid=sqlx::query_scalar("INSERT INTO review_cases(case_type,severity,target_type,target_public_id,submitter_account_id,proposal)
        VALUES('governance','S1','achievement',$1,$2,$3) RETURNING public_id").bind(paper).bind(submitter.id).bind(&proposal).fetch_one(pool).await.unwrap();
    let path = format!("/review-cases/{id}");
    fixture.get(Some(&owner), &path, 403).await;
    assert_eq!(
        fixture.get(Some(&owner), "/admin/review-cases", 200).await["total"],
        0
    );
    let action = format!("/admin{path}/resolve");
    let request = resolve(
        json!({"decision":"correct","target_type":"achievement","target_id":paper,"target_version":1,"governance_proposal":proposal}),
    );
    fixture
        .request(
            Some(&owner),
            &action,
            Some(request.clone()),
            Some(Uuid::new_v4()),
            true,
            403,
        )
        .await;
    fixture.post(&action, request, 200).await;
    let unlinked:bool=sqlx::query_scalar("SELECT scholar_id IS NULL AND status='rejected' AND version=2 FROM contributions WHERE public_id=$1")
        .bind(contribution).fetch_one(pool).await.unwrap();
    assert!(unlinked);
    fixture.finish().await;
}

#[tokio::test]
async fn link_unlink_publication_and_terminal_rejection() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let (key, paper) = fixture.paper("published").await;
    let (source, _) = fixture.source().await;
    sqlx::query("INSERT INTO source_records(source_id,source_record_key,payload_hash,raw_object_key,use_basis,data_scope,rule_version,quality_status,achievement_id,fetched_at)
        VALUES($1,'paper',repeat('a',64),'fixture','公开依据','real','v1','normalized',$2,now())").bind(source).bind(key).execute(pool).await.unwrap();
    let scholar: Uuid = sqlx::query_scalar(
        "INSERT INTO scholars(name,normalized_name) VALUES('学者','学者') RETURNING public_id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let contribution:Uuid=sqlx::query_scalar("INSERT INTO contributions(achievement_id,raw_name,role_code) VALUES($1,'作者','author') RETURNING public_id").bind(key).fetch_one(pool).await.unwrap();
    let path = format!("/admin/contributions/{contribution}");
    let link =
        json!({"scholar_id":scholar,"expected_version":1,"reason":"确认作者","evidence":proof()});
    let linked = fixture
        .post(&format!("{path}/link"), link.clone(), 200)
        .await;
    assert_eq!(linked["scholar_id"], json!(scholar));
    assert_eq!(linked["status"], "confirmed");
    fixture.post(&format!("{path}/link"), link, 409).await;
    let promoted: String =
        sqlx::query_scalar("SELECT publication_status FROM scholars WHERE public_id=$1")
            .bind(scholar)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(promoted, "published");
    let status = json!({"expected_version":2,"contribution_status":"rejected","reason":"错误关联","evidence":proof()});
    let removed = fixture.post(&format!("{path}/status"), status, 200).await;
    assert!(removed["scholar_id"].is_null());
    let publish = "/admin/publications/status";
    let mut body = json!({"target_type":"achievement","target_id":paper,"expected_version":3,"published":false,"reason":"更正"});
    assert_eq!(
        fixture.post(publish, body.clone(), 200).await["status"],
        "hidden"
    );
    body["expected_version"] = json!(4);
    fixture.post(publish, body.clone(), 409).await;
    body["published"] = json!(true);
    assert_eq!(
        fixture.post(publish, body, 200).await["status"],
        "published"
    );
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE object_public_id=$1 AND priority=1 AND
        ((event_type='ACHIEVEMENT_HIDDEN' AND payload->'affected_years'='[2024]'::jsonb) OR event_type='ACHIEVEMENT_UPSERTED')").bind(paper).fetch_one(pool).await.unwrap();
    assert_eq!(count, 2);
    let (_, candidate) = fixture.paper("pending_review").await;
    let mut reject = json!({"target_type":"achievement","target_id":candidate,"expected_version":1,"reason":"依据不足"});
    assert_eq!(
        fixture
            .post("/admin/candidates/reject", reject.clone(), 200)
            .await["status"],
        "rejected"
    );
    reject["expected_version"] = json!(2);
    reject["published"] = json!(true);
    fixture.post(publish, reject, 409).await;
    fixture.finish().await;
}
