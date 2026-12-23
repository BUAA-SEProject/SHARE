mod support;

use serde_json::{Value, json};
use support::{Fixture, User, proof};
use uuid::Uuid;

const MAPPINGS: &str = "/admin/classification-mappings";
const TASKS: &str = "/admin/reclassification-tasks";
const MANUAL: &str = "/admin/field-decisions/manual";
const CLEAR: &str = "/admin/field-decisions/clear";

fn id(row: &Value) -> &str {
    row["id"].as_str().unwrap()
}

async fn post(fixture: &Fixture, user: &User, path: &str, body: Value, status: u16) -> Value {
    fixture
        .request(
            Some(user),
            path,
            Some(body),
            Some(Uuid::new_v4()),
            true,
            status,
        )
        .await
}

#[tokio::test]
async fn ac10_ac45_replace_retire_and_preserve_manual_classification() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let mut topic = json!({"topic_spec":{"system":"topic","system_version":"topic-v1","code":"cs","name":"计算机","parent_id":null,"active":true},"expected_version":0,"reason":"登记分类"});
    let saved = fixture.post("/admin/topics", topic.clone(), 200).await;
    let topic_id = id(&saved);
    topic["topic_id"] = json!(topic_id);
    topic["expected_version"] = json!(1);
    topic["topic_spec"]["parent_id"] = json!(topic_id);
    fixture.post("/admin/topics", topic.clone(), 422).await;
    topic["topic_spec"]["parent_id"] = Value::Null;
    topic["topic_spec"]["name"] = json!("计算机科学");
    let updated = fixture.post("/admin/topics", topic, 200).await;
    assert_eq!(updated["version"], 2);
    let topics = fixture
        .get(None, "/topics?system=topic&system_version=topic-v1", 200)
        .await;
    assert_eq!(topics["items"][0], updated);
    let mut mapping = json!({"mapping_spec":{"source_system":"openalex","source_version":"v1","source_code":"123","target_topic_id":topic_id,"mapping_version":"map-v1","evidence_url":"https://example.org/map"},"expected_version":0,"reason":"分类映射"});
    let first = fixture.post(MAPPINGS, mapping.clone(), 200).await;
    let old = id(&first);
    let approve = json!({"expected_version":1,"reason":"已核对"});
    let (paper_key, paper) = fixture.paper("published").await;
    let (manual_key, manual) = fixture.paper("published").await;
    let mut task = json!({"mapping_id":old,"achievement_ids":[paper,manual],"reason":"使用新版本"});
    fixture.post(TASKS, task.clone(), 409).await;
    fixture
        .post(&format!("{MAPPINGS}/{old}/approve"), approve.clone(), 200)
        .await;
    mapping["mapping_spec"]["mapping_version"] = json!("map-v2");
    let second = fixture.post(MAPPINGS, mapping.clone(), 200).await;
    let new = id(&second);
    let approved = fixture
        .post(&format!("{MAPPINGS}/{new}/approve"), approve, 200)
        .await;
    assert_eq!(approved["status"], "approved");
    mapping["mapping_id"] = json!(new);
    mapping["expected_version"] = json!(2);
    fixture.post(MAPPINGS, mapping, 409).await;
    let retired = fixture
        .get(
            Some(&fixture.admin),
            &format!("{MAPPINGS}?system=topic&mapping_status=retired"),
            200,
        )
        .await;
    assert_eq!(retired["items"][0]["id"], old);
    assert_eq!(retired["items"][0]["version"], 3);
    fixture.post(TASKS, task.clone(), 409).await;
    sqlx::query("INSERT INTO achievement_classifications(achievement_id,topic_id,mapping_version,confirmed_by_human)
        SELECT a.id,t.id,'map-v1',a.id=$2 FROM achievements a CROSS JOIN topics t WHERE a.id IN ($1,$2) AND t.public_id=$3")
        .bind(paper_key).bind(manual_key).bind(Uuid::parse_str(topic_id).unwrap()).execute(&fixture.pool).await.unwrap();
    task["mapping_id"] = json!(new);
    let done = fixture.post(TASKS, task.clone(), 200).await;
    assert_eq!(done["status"], "succeeded");
    assert_eq!(done["total"], 2);
    assert_eq!(done["processed"], 2);
    assert_eq!(done["skipped_manual"], 1);
    assert_eq!(done["failed"], 0);
    assert_eq!(done["mapping_id"], new);
    let versions: Vec<String> = sqlx::query_scalar(
        "SELECT mapping_version FROM achievement_classifications ORDER BY achievement_id",
    )
    .fetch_all(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(versions, ["map-v2", "map-v1"]);
    let events: Vec<Uuid> = sqlx::query_scalar(
        "SELECT object_public_id FROM outbox_events WHERE event_type='ACHIEVEMENT_UPSERTED'",
    )
    .fetch_all(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(events, [paper]);
    fixture
        .post(
            &format!("{MAPPINGS}/{new}/retire"),
            json!({"expected_version":2,"reason":"停用"}),
            200,
        )
        .await;
    fixture.post(TASKS, task, 409).await;
    assert_eq!(
        fixture
            .get(Some(&fixture.admin), &format!("{TASKS}/{}", id(&done)), 200)
            .await,
        done
    );
    fixture
        .get(
            Some(&fixture.admin),
            &format!("{TASKS}/{}", Uuid::new_v4()),
            404,
        )
        .await;
    fixture.finish().await;
}

#[tokio::test]
async fn ac20_ac38_select_exact_source_and_restore_frozen_field() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let (key, paper) = fixture.paper("published").await;
    let (source, _) = fixture.source().await;
    let (record_key,record):(i64,Uuid)=sqlx::query_as("INSERT INTO source_records(source_id,source_record_key,content_version,payload_hash,raw_object_key,use_basis,data_scope,rule_version,quality_status,achievement_id,fetched_at)
        VALUES($1,'paper',3,repeat('a',64),'fixture','公开资料','real','v1','normalized',$2,now()) RETURNING id,public_id")
        .bind(source).bind(key).fetch_one(&fixture.pool).await.unwrap();
    sqlx::query("INSERT INTO field_decisions(target_type,target_public_id,field_name,value_kind,field_value,source_record_id,decided_by_account_id,evidence,reason)
        VALUES('achievement',$1,'title','source',$2,$3,$4,$5,'来源题名')").bind(paper).bind(json!("论文")).bind(record_key).bind(fixture.admin.id).bind(proof()).execute(&fixture.pool).await.unwrap();
    let mut request = json!({"target_type":"achievement","target_id":paper,"field_name":"title","value_choice":{"kind":"manual","value":"新题名","evidence":proof()},"evidence":proof(),"expected_version":1,"reason":"核对原文"});
    let mut forbidden = request.clone();
    forbidden["field_name"] = json!("type_details.doi");
    fixture.post(MANUAL, forbidden, 422).await;
    let set = fixture.post(MANUAL, request.clone(), 200).await;
    assert_eq!(set["achievement"]["title"], "新题名");
    assert_eq!(set["field_decisions"]["title"]["source_type"], "manual");
    let mut clear = json!({"target_type":"achievement","target_id":paper,"field_name":"title","expected_version":2,"reason":"恢复原文"});
    fixture.post(CLEAR, clear.clone(), 422).await;
    clear["source_record_version"] = json!({"source_record_id":record,"version":2});
    fixture.post(CLEAR, clear.clone(), 422).await;
    clear["source_record_version"]["version"] = json!(3);
    let restored = fixture.post(CLEAR, clear.clone(), 200).await;
    assert_eq!(restored["achievement"]["title"], "论文");
    assert_eq!(restored["achievement"]["version"], 3);
    assert_eq!(
        restored["field_decisions"]["title"]["source_type"],
        "source"
    );
    clear["expected_version"] = json!(3);
    fixture.post(CLEAR, clear, 409).await;
    request["expected_version"] = json!(3);
    request["value_choice"] = json!({"kind":"source","source_record_id":record,"source_version":3});
    let (_, other) = fixture.paper("published").await;
    let mut wrong = request.clone();
    wrong["target_id"] = json!(other);
    wrong["expected_version"] = json!(1);
    fixture.post(MANUAL, wrong, 422).await;
    let result = fixture.post(MANUAL, request, 200).await;
    assert_eq!(result["achievement"]["version"], 4);
    let counts:(i64,i64)=sqlx::query_as("SELECT count(*) FILTER(WHERE active),count(*) FILTER(WHERE NOT active AND version=2) FROM field_decisions").fetch_one(&fixture.pool).await.unwrap();
    assert_eq!(counts, (1, 3));
    fixture.finish().await;
}

async fn bound_owner(fixture: &Fixture) -> (User, Uuid) {
    let user = User::new(&fixture.pool, false).await;
    let (key,scholar):(i64,Uuid)=sqlx::query_as("INSERT INTO scholars(name,normalized_name,publication_status) VALUES('学者','学者','published') RETURNING id,public_id").fetch_one(&fixture.pool).await.unwrap();
    sqlx::query("WITH claim AS (INSERT INTO claim_applications(scholar_id,applicant_account_id,claim_status,control_channel,materials,reviewer_account_id,reviewed_at)
        VALUES($1,$2,'approved','manual',$3,$4,now()) RETURNING id) INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) SELECT $1,$2,id FROM claim")
        .bind(key).bind(user.id).bind(materials()).bind(fixture.admin.id).execute(&fixture.pool).await.unwrap();
    (user, scholar)
}

fn materials() -> Value {
    json!([{"kind":"achievement","url":"https://example.org/paper","explanation":"公开论文"}])
}

fn submission(scholar: Uuid) -> Value {
    json!({"expected_version":0,"scholar_id":scholar,"materials":materials(),"achievement_spec":{
        "type":"paper","title":"补录论文","statistical_year":2025,"date_precision":"year","data_scope":"real",
        "type_details":{"type":"paper","paper_kind":"article","doi":null,"venue":null,"published_on":null,"abstract":null,"open_access_url":null},
        "source_url":"https://example.org/paper","source_explanation":"公开论文","keywords":[],"organizations":[],"topic_ids":[],
        "people":[{"source_person_key":null,"name":"学者","role":"author","order":1,"scholar_id":scholar,"evidence":proof()}]}})
}

#[tokio::test]
async fn ac19_freeze_withdraw_approve_and_recheck_permission() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let (owner, scholar) = bound_owner(&fixture).await;
    let stranger = User::new(&fixture.pool, false).await;
    let draft = submission(scholar);
    post(&fixture, &stranger, "/submissions", draft.clone(), 403).await;
    let mut malformed = draft.clone();
    malformed["achievement_spec"]["type_details"]["extra"] = json!(true);
    post(&fixture, &owner, "/submissions", malformed, 422).await;
    let saved = post(&fixture, &owner, "/submissions", draft.clone(), 200).await;
    assert_eq!(saved["submitter_id"], json!(owner.public_id));
    assert_eq!(saved["materials"], materials());
    let record = id(&saved);
    let detail = format!("/change-requests/submission/{record}");
    assert_eq!(
        fixture.get(Some(&owner), &detail, 200).await["record"],
        saved
    );
    fixture.get(Some(&stranger), &detail, 403).await;
    let submit = format!("/submissions/{record}/submit");
    let submitted = post(
        &fixture,
        &owner,
        &submit,
        json!({"expected_version":1}),
        200,
    )
    .await;
    assert_eq!(submitted["status"], "submitted");
    let mut edit = draft.clone();
    edit["submission_id"] = json!(record);
    edit["expected_version"] = json!(2);
    post(&fixture, &owner, "/submissions", edit, 409).await;
    let list = "/change-requests?record_type=submission&status=submitted";
    assert_eq!(
        fixture.get(Some(&fixture.admin), list, 200).await["items"][0],
        submitted
    );
    assert_eq!(fixture.get(Some(&stranger), list, 200).await["total"], 0);
    let decision = format!("/admin/submissions/{record}/decision");
    let approve = json!({"expected_version":2,"decision":"approve","reason":"核对公开论文"});
    fixture.notifications.fail_next();
    fixture.post(&decision, approve.clone(), 503).await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM achievements")
            .fetch_one(&fixture.pool)
            .await
            .unwrap(),
        0
    );
    let approved = fixture.post(&decision, approve.clone(), 200).await;
    assert_eq!(approved["status"], "approved");
    let created:Uuid=sqlx::query_scalar("SELECT a.public_id FROM achievements a JOIN source_records r ON r.achievement_id=a.id JOIN data_sources d ON d.id=r.source_id
        JOIN contributions c ON c.achievement_id=a.id JOIN scholars s ON s.id=c.scholar_id WHERE s.public_id=$1 AND c.status='confirmed'
        AND d.acquisition_method='manual_public' AND a.publication_status='published'").bind(scholar).fetch_one(&fixture.pool).await.unwrap();
    assert_eq!(approved["result_achievement_id"], json!(created));
    let correction = json!({"target_type":"achievement","target_id":created,"target_version":1,"expected_version":0,
        "materials":materials(),"patch":[{"field_name":"title","current_value":"补录论文","proposed_value":"修订题名","evidence":proof()}]});
    post(&fixture, &stranger, "/corrections", correction.clone(), 403).await;
    let saved = post(&fixture, &owner, "/corrections", correction, 200).await;
    post(
        &fixture,
        &owner,
        &format!("/corrections/{}/submit", id(&saved)),
        json!({"expected_version":1}),
        200,
    )
    .await;
    fixture.post(&format!("/admin/corrections/{}/decision",id(&saved)),json!({"decision":"approve","expected_version":2,"target_version":1,"reason":"核对题名"}),200).await;
    let source: Uuid = sqlx::query_scalar("SELECT r.public_id FROM source_records r JOIN achievements a ON a.id=r.achievement_id WHERE a.public_id=$1 AND a.title='修订题名'")
        .bind(created).fetch_one(&fixture.pool).await.unwrap();
    let restored = fixture.post(CLEAR,json!({"target_type":"achievement","target_id":created,"field_name":"title","expected_version":2,
        "source_record_version":{"source_record_id":source,"version":1},"reason":"恢复补录原文"}),200).await;
    assert_eq!(restored["achievement"]["title"], "补录论文");
    assert_eq!(
        fixture.notifications.0.lock().unwrap()[0]
            .recipient_account_id
            .0,
        owner.public_id
    );
    let another = post(&fixture, &owner, "/submissions", draft.clone(), 200).await;
    let withdrawn = post(
        &fixture,
        &owner,
        &format!("/submissions/{}/withdraw", id(&another)),
        json!({"expected_version":1}),
        200,
    )
    .await;
    assert_eq!(withdrawn["status"], "withdrawn");
    let revoked = post(&fixture, &owner, "/submissions", draft, 200).await;
    post(
        &fixture,
        &owner,
        &format!("/submissions/{}/submit", id(&revoked)),
        json!({"expected_version":1}),
        200,
    )
    .await;
    sqlx::query("UPDATE ownership_bindings SET status='revoked',revoke_reason='released',revoked_at=now() WHERE account_id=$1").bind(owner.id).execute(&fixture.pool).await.unwrap();
    let path = format!("/admin/submissions/{}/decision", id(&revoked));
    let key = Uuid::new_v4();
    let error = fixture
        .request(
            Some(&fixture.admin),
            &path,
            Some(approve),
            Some(key),
            true,
            409,
        )
        .await;
    assert_eq!(error["code"], "PERMISSION_CHANGED");
    assert!(sqlx::query_scalar::<_,bool>("SELECT permission_changed AND status='submitted' AND version=2 FROM submissions WHERE public_id::text=$1").bind(id(&revoked)).fetch_one(&fixture.pool).await.unwrap());
    let changes = fixture
        .request(
            Some(&fixture.admin),
            &path,
            Some(json!({"expected_version":2,"decision":"request_changes","reason":"重新核实"})),
            Some(key),
            true,
            200,
        )
        .await;
    assert_eq!(changes["status"], "needs_changes");
    fixture.finish().await;
}

#[tokio::test]
async fn ac48_correction_versions_ownership_drift_and_manual_decision() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let (owner, scholar) = bound_owner(&fixture).await;
    let mut input = json!({"target_type":"scholar","target_version":1,"expected_version":0,"materials":materials(),
        "patch":[{"field_name":"name","current_value":"学者","proposed_value":"新姓名","evidence":proof()}]});
    post(&fixture, &owner, "/corrections", input.clone(), 422).await;
    input["target_id"] = json!(scholar);
    input["expected_version"] = json!(1);
    post(&fixture, &owner, "/corrections", input.clone(), 422).await;
    input["expected_version"] = json!(0);
    let saved = post(&fixture, &owner, "/corrections", input.clone(), 200).await;
    let other = post(&fixture, &owner, "/corrections", input.clone(), 200).await;
    let withdrawn = post(&fixture, &owner, "/corrections", input.clone(), 200).await;
    post(
        &fixture,
        &owner,
        &format!("/corrections/{}/withdraw", id(&withdrawn)),
        json!({"expected_version":1}),
        200,
    )
    .await;
    input["correction_id"] = saved["id"].clone();
    post(&fixture, &owner, "/corrections", input.clone(), 422).await;
    input["expected_version"] = json!(1);
    let updated = post(&fixture, &owner, "/corrections", input, 200).await;
    for row in [&updated, &other] {
        post(
            &fixture,
            &owner,
            &format!("/corrections/{}/submit", id(row)),
            json!({"expected_version":row["version"]}),
            200,
        )
        .await;
    }
    let list = fixture
        .get(
            Some(&owner),
            "/change-requests?record_type=correction&status=submitted&page_size=1",
            200,
        )
        .await;
    assert_eq!(list["total"], 2);
    assert_eq!(list["next_cursor"], "1");
    fixture.get(Some(&owner), "/change-requests", 422).await;
    fixture
        .get(
            Some(&owner),
            &format!("/change-requests/bad/{}", id(&saved)),
            422,
        )
        .await;
    let decision = format!("/admin/corrections/{}/decision", id(&saved));
    sqlx::query("UPDATE accounts SET is_admin=true WHERE id=$1")
        .bind(owner.id)
        .execute(&fixture.pool)
        .await
        .unwrap();
    post(
        &fixture,
        &owner,
        &decision,
        json!({"expected_version":3,"target_version":1,"decision":"approve","reason":"自行审核"}),
        403,
    )
    .await;
    let conflicted = fixture
        .get(Some(&owner), "/change-requests?record_type=correction", 200)
        .await;
    assert_eq!(conflicted["total"], 0);
    let mut approve =
        json!({"expected_version":3,"target_version":2,"decision":"approve","reason":"已核实"});
    fixture.post(&decision, approve.clone(), 409).await;
    approve["target_version"] = json!(1);
    let approved = fixture.post(&decision, approve.clone(), 200).await;
    assert_eq!(approved["status"], "approved");
    assert_eq!(
        fixture
            .get(
                Some(&fixture.admin),
                &format!("/change-requests/correction/{}", id(&saved)),
                200
            )
            .await["record"],
        approved
    );
    approve["expected_version"] = json!(2);
    fixture
        .post(
            &format!("/admin/corrections/{}/decision", id(&other)),
            approve,
            409,
        )
        .await;
    assert!(sqlx::query_scalar::<_,bool>("SELECT s.name='新姓名' AND s.version=2 AND d.value_kind='manual' FROM scholars s JOIN field_decisions d ON d.target_public_id=s.public_id WHERE s.public_id=$1 AND d.active AND d.field_name='name'").bind(scholar).fetch_one(&fixture.pool).await.unwrap());
    assert_eq!(fixture.notifications.0.lock().unwrap().len(), 1);
    fixture.finish().await;
}

#[tokio::test]
async fn reviewer_bound_to_another_confirmed_contributor_must_recuse() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let (owner, scholar) = bound_owner(&fixture).await;
    let (reviewer, other) = bound_owner(&fixture).await;
    sqlx::query("UPDATE accounts SET is_admin=true WHERE id=$1")
        .bind(reviewer.id)
        .execute(&fixture.pool)
        .await
        .unwrap();
    let (key, paper) = fixture.paper("published").await;
    sqlx::query(
        "INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,status)
        SELECT $1,id,name,'author','confirmed' FROM scholars WHERE public_id IN ($2,$3)",
    )
    .bind(key)
    .bind(scholar)
    .bind(other)
    .execute(&fixture.pool)
    .await
    .unwrap();
    let input = json!({"target_type":"achievement","target_id":paper,"target_version":1,"expected_version":0,"materials":materials(),
        "patch":[{"field_name":"title","current_value":"论文","proposed_value":"修订题名","evidence":proof()}]});
    let saved = post(&fixture, &owner, "/corrections", input, 200).await;
    let record = id(&saved);
    post(
        &fixture,
        &owner,
        &format!("/corrections/{record}/submit"),
        json!({"expected_version":1}),
        200,
    )
    .await;
    fixture
        .get(
            Some(&reviewer),
            &format!("/change-requests/correction/{record}"),
            403,
        )
        .await;
    let page = fixture
        .get(
            Some(&reviewer),
            "/change-requests?record_type=correction",
            200,
        )
        .await;
    assert_eq!(page["total"], 0);
    let decision =
        json!({"expected_version":2,"target_version":1,"decision":"reject","reason":"证据不足"});
    let path = format!("/admin/corrections/{record}/decision");
    post(&fixture, &reviewer, &path, decision.clone(), 403).await;
    let rejected = fixture.post(&path, decision, 200).await;
    assert_eq!(rejected["status"], "rejected");
    fixture.finish().await;
}
