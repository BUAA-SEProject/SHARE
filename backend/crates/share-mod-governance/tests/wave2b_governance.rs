mod support;

use async_trait::async_trait;
use serde_json::{Value, json};
use share_mod_governance::{SourcePersonMappingIds, VerifiedContactMailer};
use share_storage::sha256_hex;
use std::sync::{Arc, Mutex};
use support::{Fixture, User, proof};
use uuid::Uuid;

const WORKS: &str = "/admin/achievements/merge";
const PEOPLE: &str = "/admin/scholars/merge";
const PRIVACY: &str = "/privacy-requests";

fn materials() -> Value {
    json!([{"kind":"institution_page","url":"https://example.org/scholar","explanation":"机构主页"}])
}

async fn post(
    fixture: &Fixture,
    user: Option<&User>,
    path: &str,
    body: Value,
    status: u16,
) -> Value {
    fixture
        .request(user, path, Some(body), Some(Uuid::new_v4()), true, status)
        .await
}

async fn scholar(fixture: &Fixture, name: &str) -> (i64, Uuid) {
    sqlx::query_as("INSERT INTO scholars(name,normalized_name,publication_status) VALUES($1,lower($1),'published') RETURNING id,public_id")
        .bind(name).fetch_one(&fixture.pool).await.unwrap()
}

async fn bind(fixture: &Fixture, key: i64, owner: &User) -> i64 {
    sqlx::query_scalar("WITH claim AS (INSERT INTO claim_applications(scholar_id,applicant_account_id,claim_status,control_channel,materials,reviewer_account_id,reviewed_at)
        VALUES($1,$2,'approved','manual',$3,$4,now()) RETURNING id) INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) SELECT $1,$2,id FROM claim RETURNING id")
        .bind(key).bind(owner.id).bind(materials()).bind(fixture.admin.id).fetch_one(&fixture.pool).await.unwrap()
}

async fn link(fixture: &Fixture, work: i64, person: i64, evidence: Value) -> Uuid {
    sqlx::query_scalar("INSERT INTO contributions(achievement_id,scholar_id,raw_name,role_code,status,evidence) VALUES($1,$2,'署名','author','confirmed',$3) RETURNING public_id")
        .bind(work).bind(person).bind(evidence).fetch_one(&fixture.pool).await.unwrap()
}

async fn record(fixture: &Fixture, source: i64, work: i64) -> Uuid {
    sqlx::query_scalar("INSERT INTO source_records(source_id,source_record_key,payload_hash,raw_object_key,use_basis,data_scope,rule_version,quality_status,achievement_id,fetched_at)
        VALUES($1,$2,repeat('a',64),'目录','公开','real','v1','normalized',$3,now()) RETURNING public_id")
        .bind(source).bind(Uuid::new_v4().to_string()).bind(work).fetch_one(&fixture.pool).await.unwrap()
}

async fn event(fixture: &Fixture, id: Uuid, kind: &str, priority: i16) -> Value {
    sqlx::query_scalar("SELECT payload FROM outbox_events WHERE object_public_id=$1 AND event_type=$2 AND priority=$3")
        .bind(id).bind(kind).bind(priority).fetch_one(&fixture.pool).await.unwrap()
}

fn merge(kept: Uuid, other: Uuid) -> Value {
    json!({"survivor_id":kept,"absorbed_ids":[other],"expected_versions":{(kept.to_string()):1,(other.to_string()):1},"field_choices":{},"reason":"同一实体"})
}

fn manual(value: &str) -> Value {
    json!({"kind":"manual","value":value,"evidence":proof()})
}

#[tokio::test]
async fn ac21_ac53_merge_moves_sources_and_combines_confirmed_evidence() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let (first, kept) = fixture.paper("published").await;
    let (second, other) = fixture.paper("hidden").await;
    let (source, _) = fixture.source().await;
    let moved = record(&fixture, source, second).await;
    let (person, _) = scholar(&fixture, "王明").await;
    let original = link(&fixture, first, person, proof()).await;
    let folded = link(&fixture, second, person, proof()).await;
    let request = merge(kept, other);
    let mut stale = request.clone();
    stale["expected_versions"][other.to_string()] = json!(2);
    fixture.post(WORKS, stale, 409).await;
    let result = fixture.post(WORKS, request, 200).await;
    assert_eq!(result["new_version"], 2);
    let moved_to: i64 =
        sqlx::query_scalar("SELECT achievement_id FROM source_records WHERE public_id=$1")
            .bind(moved)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(moved_to, first);
    let rows:Vec<(Uuid,i32)>=sqlx::query_as("SELECT public_id,jsonb_array_length(evidence) FROM contributions WHERE achievement_id=$1 AND status='confirmed'").bind(first).fetch_all(&fixture.pool).await.unwrap();
    assert_eq!(rows, [(original, 2)]);
    assert_eq!(
        sqlx::query_scalar::<_, Uuid>(
            "SELECT original_public_id FROM contribution_history WHERE decision_id IS NULL"
        )
        .fetch_one(&fixture.pool)
        .await
        .unwrap(),
        folded
    );
    assert_eq!(
        event(&fixture, kept, "ACHIEVEMENT_MERGED", 1).await,
        json!({"survivor_id":kept,"absorbed_ids":[other]})
    );
    fixture.finish().await;
}

#[tokio::test]
async fn ac53_rejects_unresolved_fields_and_incompatible_identities() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let (_, kept) = fixture.paper("published").await;
    let (_, other) = fixture.paper("published").await;
    let mut request = merge(kept, other);
    sqlx::query("UPDATE achievements SET title='新标题' WHERE public_id=$1")
        .bind(other)
        .execute(&fixture.pool)
        .await
        .unwrap();
    fixture.post(WORKS, request.clone(), 422).await;
    request["field_choices"] = json!({"title":manual("新标题")});
    sqlx::query("UPDATE achievements SET data_scope='simulated' WHERE public_id=$1")
        .bind(other)
        .execute(&fixture.pool)
        .await
        .unwrap();
    fixture.post(WORKS, request.clone(), 409).await;
    sqlx::query("UPDATE achievements SET data_scope='real',doi=CASE WHEN public_id=$1 THEN '10.1/a' ELSE '10.1/b' END").bind(kept).execute(&fixture.pool).await.unwrap();
    fixture.post(WORKS, request.clone(), 409).await;
    sqlx::query("UPDATE achievements SET doi=NULL WHERE public_id=$1")
        .bind(kept)
        .execute(&fixture.pool)
        .await
        .unwrap();
    fixture.post(WORKS, request, 200).await;
    let row: (String, String) =
        sqlx::query_as("SELECT title,doi FROM achievements WHERE public_id=$1")
            .bind(kept)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(row, ("新标题".into(), "10.1/b".into()));
    fixture.finish().await;
}

fn partition(ids: &[Uuid], title: &str, doi: Option<&str>) -> Value {
    json!({"source_record_ids":ids,"achievement_spec":{"type":"paper","title":title,"statistical_year":2025,"date_precision":"year","data_scope":"real",
        "type_details":{"type":"paper","paper_kind":"article","doi":doi,"venue":null,"published_on":null,"abstract":null,"open_access_url":null},
        "source_url":"https://example.org/work","source_explanation":"公开记录","keywords":[],"organizations":[],"topic_ids":[],"people":[]}})
}

#[tokio::test]
async fn ac22_complete_partition_reuses_identity_and_distributes_links() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let (work, id) = fixture.paper("published").await;
    sqlx::query("UPDATE achievements SET doi='10.1/a',primary_identifier='10.1/a'")
        .execute(&fixture.pool)
        .await
        .unwrap();
    let (source, _) = fixture.source().await;
    let mut sources = Vec::new();
    for _ in 0..4 {
        sources.push(record(&fixture, source, work).await);
    }
    let (person, _) = scholar(&fixture, "李明").await;
    link(&fixture,work,person,json!([{"kind":"source_record","source_record_id":sources[0],"source_version":1,"explanation":"作者"}])).await;
    let path = format!("/admin/achievements/{id}/split");
    let request = |second: &[Uuid]| json!({"expected_version":1,"field_choices":{},"source_partitions":[partition(&sources[..2],"甲",Some("10.1/a")),partition(second,"乙",None)],"reason":"分离误合并记录"});
    for bad in [&sources[2..3], &sources[1..], &sources[..0]] {
        fixture.post(&path, request(bad), 422).await;
    }
    let before: (i64, i64) = sqlx::query_as("SELECT count(*),max(version) FROM achievements")
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(before, (1, 1));
    let result = fixture.post(&path, request(&sources[2..]), 200).await;
    let ids: Vec<Uuid> = serde_json::from_value(result["replacement_ids"].clone()).unwrap();
    assert_eq!(ids.len(), 2);
    for (index, &replacement) in ids.iter().enumerate() {
        let assigned:Vec<Uuid>=sqlx::query_scalar("SELECT r.public_id FROM source_records r JOIN achievements a ON a.id=r.achievement_id WHERE a.public_id=$1 ORDER BY r.id").bind(replacement).fetch_all(&fixture.pool).await.unwrap();
        assert_eq!(assigned, sources[index * 2..index * 2 + 2]);
        event(&fixture, replacement, "ACHIEVEMENT_UPSERTED", 10).await;
    }
    let linked:Vec<Uuid>=sqlx::query_scalar("SELECT a.public_id FROM contributions c JOIN achievements a ON a.id=c.achievement_id WHERE c.status='confirmed' AND a.publication_status='published'").fetch_all(&fixture.pool).await.unwrap();
    assert_eq!(linked, [ids[0]]);
    assert_eq!(
        event(&fixture, id, "ACHIEVEMENT_SPLIT", 1).await,
        json!({"original_id":id,"replacement_ids":ids})
    );
    fixture.finish().await;
}

async fn blocked_by_claim_or_dispute(
    fixture: &Fixture,
    path: &str,
    body: &Value,
    key: i64,
    binding: i64,
) {
    let applicant = User::new(&fixture.pool, false).await;
    sqlx::query("INSERT INTO claim_applications(scholar_id,applicant_account_id,control_channel,materials) VALUES($1,$2,'manual',$3)")
        .bind(key).bind(applicant.id).bind(materials()).execute(&fixture.pool).await.unwrap();
    fixture.post(path, body.clone(), 409).await;
    sqlx::query(
        "UPDATE claim_applications SET claim_status='withdrawn' WHERE claim_status='submitted'",
    )
    .execute(&fixture.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO ownership_disputes(scholar_id,target_binding_id,target_binding_version,initiator_account_id,evidence,reason) VALUES($1,$2,1,$3,$4,'归属存疑')")
        .bind(key).bind(binding).bind(applicant.id).bind(proof()).execute(&fixture.pool).await.unwrap();
    fixture.post(path, body.clone(), 409).await;
    sqlx::query("UPDATE ownership_disputes SET status='withdrawn'")
        .execute(&fixture.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn ac23_ac44_ac57_scholar_merge_never_transfers_ownership() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let (first, kept) = scholar(&fixture, "张三").await;
    let (second, other) = scholar(&fixture, "张山").await;
    let owner = User::new(pool, true).await;
    let binding = bind(&fixture, first, &owner).await;
    let absorbed = bind(&fixture, second, &User::new(pool, false).await).await;
    sqlx::query("UPDATE scholars SET aliases=ARRAY['Zhang',' zhang '],biography='旧简介',orcid='0000-0000-0000-0001' WHERE id=$1").bind(second).execute(pool).await.unwrap();
    let mut body = merge(kept, other);
    post(&fixture, Some(&owner), PEOPLE, body.clone(), 403).await;
    fixture.post(PEOPLE, body.clone(), 409).await;
    sqlx::query("UPDATE ownership_bindings SET status='revoked',revoke_reason='dispute',revoked_at=now() WHERE id=$1").bind(absorbed).execute(pool).await.unwrap();
    blocked_by_claim_or_dispute(&fixture, PEOPLE, &body, first, binding).await;
    fixture.post(PEOPLE, body.clone(), 422).await;
    body["field_choices"] = json!({"name":manual("张三")});
    fixture.post(PEOPLE, body.clone(), 422).await;
    body["field_choices"]["biography"] = manual("新简介");
    let (work, _) = fixture.paper("published").await;
    link(&fixture, work, first, proof()).await;
    link(&fixture, work, second, proof()).await;
    let (source, _) = fixture.source().await;
    sqlx::query("INSERT INTO scholar_source_mappings(source_id,external_author_key,scholar_id) VALUES($1,'p1',$2)").bind(source).bind(second).execute(pool).await.unwrap();
    fixture.post(PEOPLE, body, 200).await;
    let row:(Vec<String>,String,String,i64)=sqlx::query_as("SELECT aliases,biography,orcid,b.account_id FROM scholars s JOIN ownership_bindings b ON s.id=b.scholar_id AND b.status='active' WHERE s.id=$1").bind(first).fetch_one(pool).await.unwrap();
    assert_eq!(
        row,
        (
            vec!["Zhang".into(), "张山".into()],
            "新简介".into(),
            "0000-0000-0000-0001".into(),
            owner.id
        )
    );
    let moved:(i64,i64)=sqlx::query_as("SELECT (SELECT scholar_id FROM scholar_source_mappings WHERE status='active'),count(*) FROM contributions WHERE scholar_id=$1 AND jsonb_array_length(evidence)=2").bind(first).fetch_one(pool).await.unwrap();
    assert_eq!(moved, (first, 1));
    assert_eq!(
        event(&fixture, kept, "SCHOLAR_MERGED", 1).await["absorbed_ids"],
        json!([other])
    );
    fixture.finish().await;
}

#[tokio::test]
async fn ac24_retained_partition_alone_keeps_the_binding() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let (key, id) = scholar(&fixture, "陈一").await;
    let owner = User::new(pool, false).await;
    let binding = bind(&fixture, key, &owner).await;
    let (first, kept) = fixture.paper("published").await;
    let (second, moved) = fixture.paper("published").await;
    sqlx::query("UPDATE scholars SET ordered_achievement_ids=$1")
        .bind([moved, kept].as_slice())
        .execute(pool)
        .await
        .unwrap();
    let left = link(&fixture, first, key, proof()).await;
    let right = link(&fixture, second, key, proof()).await;
    let group = |name: &str, link: Uuid| json!({"source_person_mapping_ids":[],"contribution_ids":[link],"scholar_spec":{"name":name,"biography":"","aliases":[],"topic_ids":[],"orcid":null,"source_author_key":null,"evidence":proof()}});
    let path = format!("/admin/scholars/{id}/split");
    let mut request = json!({"expected_version":1,"contribution_partitions":[group("陈二",right),group("陈一",left)],"retained_partition":1,"reason":"同名不同人"});
    blocked_by_claim_or_dispute(&fixture, &path, &request, key, binding).await;
    request["contribution_partitions"][0]["contribution_ids"] = json!([left]);
    fixture.post(&path, request.clone(), 422).await;
    request["contribution_partitions"][0]["contribution_ids"] = json!([right]);
    let result = fixture.post(&path, request, 200).await;
    let new_id: Uuid = serde_json::from_value(result["replacement_ids"][0].clone()).unwrap();
    let rows:Vec<(Uuid,Option<i64>,Vec<Uuid>)>=sqlx::query_as("SELECT s.public_id,b.account_id,s.ordered_achievement_ids FROM scholars s LEFT JOIN ownership_bindings b ON b.scholar_id=s.id AND b.status='active' ORDER BY s.id").fetch_all(pool).await.unwrap();
    assert_eq!(
        rows,
        [(id, Some(owner.id), vec![kept]), (new_id, None, vec![])]
    );
    assert_eq!(
        event(&fixture, id, "SCHOLAR_UPSERTED", 1).await["claim_state"],
        "claimed"
    );
    assert_eq!(
        event(&fixture, new_id, "SCHOLAR_UPSERTED", 10).await["claim_state"],
        "unclaimed"
    );
    event(&fixture, moved, "ACHIEVEMENT_UPSERTED", 1).await;
    fixture.finish().await;
}

#[tokio::test]
async fn ac24_source_mappings_are_complete_and_only_moved_once() {
    let Some(mut fixture) = Fixture::new().await else {
        return;
    };
    let (key, id) = scholar(&fixture, "陈一").await;
    let (source, public) = fixture.source().await;
    let left = Uuid::new_v4();
    let right = Uuid::new_v4();
    let index = SourcePersonMappingIds(
        [
            ((public, "p1".into()), left),
            ((public, "p2".into()), right),
        ]
        .into(),
    );
    fixture.app = fixture.app.layer(axum::Extension(index));
    sqlx::query("INSERT INTO scholar_source_mappings(source_id,external_author_key,scholar_id) VALUES($1,'p1',$2),($1,'p2',$2)").bind(source).bind(key).execute(&fixture.pool).await.unwrap();
    let group = |mapping: Uuid| json!({"source_person_mapping_ids":[mapping],"contribution_ids":[],"scholar_spec":{"name":"陈一","biography":"","aliases":[],"topic_ids":[],"orcid":null,"source_author_key":null,"evidence":proof()}});
    let path = format!("/admin/scholars/{id}/split");
    let mut request = json!({"expected_version":1,"retained_partition":0,"contribution_partitions":[group(left),group(left)],"reason":"拆分来源作者"});
    fixture.post(&path, request.clone(), 422).await;
    request["contribution_partitions"][1] = group(right);
    let response = fixture.post(&path, request, 200).await;
    let moved:Uuid=sqlx::query_scalar("SELECT s.public_id FROM scholar_source_mappings m JOIN scholars s ON s.id=m.scholar_id WHERE external_author_key='p2' AND s.publication_status='candidate'").fetch_one(&fixture.pool).await.unwrap();
    assert_eq!(response["replacement_ids"], json!([moved]));
    fixture.finish().await;
}

#[tokio::test]
async fn ac49_ac50_only_an_independent_decision_changes_the_target() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let (person, _) = scholar(&fixture, "赵明").await;
    let owner = User::new(pool, true).await;
    bind(&fixture, person, &owner).await;
    let (work, id) = fixture.paper("published").await;
    let contribution = link(&fixture, work, person, proof()).await;
    sqlx::query("UPDATE achievements SET doi='10.5555/old',primary_identifier='10.5555/old'")
        .execute(pool)
        .await
        .unwrap();
    let proposals = [
        json!({"kind":"identity","identifier_kind":"doi","current_value":"10.5555/old","proposed_value":"10.5555/new","evidence":proof()}),
        json!({"kind":"person_relation","contribution_id":contribution,"expected_version":1,"action":"unlink","proposed_scholar_id":null,"evidence":proof()}),
    ];
    for (index, proposal) in proposals.iter().enumerate() {
        let version = index as i64 + 1;
        let issue = json!({"target_type":"achievement","target_id":id,"target_version":version,"governance_proposal":proposal,"materials":materials(),"reason":"请核查"});
        fixture.post("/governance-issues", issue.clone(), 403).await;
        let own = post(&fixture, Some(&owner), "/governance-issues", issue, 200).await;
        assert_eq!(own["candidates"], json!([]));
        assert_eq!(own["evidence"][1], materials()[0]);
        let unchanged:(i64,String,String)=sqlx::query_as("SELECT a.version,a.doi,c.status FROM achievements a JOIN contributions c ON c.achievement_id=a.id").fetch_one(pool).await.unwrap();
        assert_eq!(
            unchanged,
            (
                version,
                if index == 0 {
                    "10.5555/old"
                } else {
                    "10.5555/new"
                }
                .into(),
                "confirmed".into()
            )
        );
        let path = format!("/review-cases/{}", own["id"].as_str().unwrap());
        let full = fixture.get(Some(&fixture.admin), &path, 200).await;
        assert_eq!(full["submitted_by"], json!(owner.public_id));
        assert_eq!(full["proposal"], *proposal);
        assert_eq!(full["target_version"], version);
        assert_eq!(full["evidence"][0], proof()[0]);
        let action = format!("/admin{path}/resolve");
        let decision = json!({"expected_version":1,"decision":"correct","reason":"原记录有误","evidence":proof(),"decision_payload":{
            "decision":"correct","target_type":"achievement","target_id":id,"target_version":version,"governance_proposal":proposal}});
        post(&fixture, Some(&owner), &action, decision.clone(), 403).await;
        fixture.post(&action, decision, 200).await;
    }
    let unlinked: bool = sqlx::query_scalar(
        "SELECT status='rejected' AND scholar_id IS NULL FROM contributions WHERE public_id=$1",
    )
    .bind(contribution)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(unlinked);
    fixture.finish().await;
}

fn privacy(id: Uuid, kind: &str) -> Value {
    json!({"scholar_id":id,"privacy_request_type":kind,"contact_email":"contact@example.org","control_channel":"manual","materials":materials(),"reason":"个人信息异议"})
}

fn approve() -> Value {
    json!({"decision":"approve","expected_version":1,"reason":"已核实"})
}

#[derive(Default)]
struct Mailbox(Mutex<Vec<(Uuid, String)>>);

#[async_trait]
impl VerifiedContactMailer for Mailbox {
    async fn send_withdraw_token(&self, id: Uuid, contact: &str, token: &str) {
        assert_eq!(contact, "contact@example.org");
        self.0.lock().unwrap().push((id, token.to_owned()));
    }
}

#[tokio::test]
async fn ac60_guest_delivery_once_and_withdrawal_is_terminal() {
    let Some(mut fixture) = Fixture::new().await else {
        return;
    };
    let mailbox = Arc::new(Mailbox::default());
    let sender: Arc<dyn VerifiedContactMailer> = mailbox.clone();
    fixture.app = fixture.app.layer(axum::Extension(sender));
    let (_, scholar) = scholar(&fixture, "黄一").await;
    let key = Some(Uuid::new_v4());
    let body = privacy(scholar, "other");
    let created = fixture
        .request(None, PRIVACY, Some(body.clone()), key, false, 201)
        .await;
    assert_eq!(
        created,
        fixture
            .request(None, PRIVACY, Some(body), key, false, 201)
            .await
    );
    assert!(created.get("withdraw_token").is_none());
    assert_eq!(created.as_object().unwrap().len(), 12);
    assert_eq!(created["scholar_name"], "黄一");
    assert!(created["applicant_username"].is_null() && created["applicant_display_name"].is_null());
    let (id, token) = mailbox.0.lock().unwrap().pop().unwrap();
    assert!(mailbox.0.lock().unwrap().is_empty());
    assert_eq!(created["id"], json!(id));
    let digest: String =
        sqlx::query_scalar("SELECT withdraw_token_hash FROM privacy_requests WHERE public_id=$1")
            .bind(id)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert!(digest == sha256_hex(token.as_bytes()));
    let path = format!("{PRIVACY}/{id}/withdraw");
    let request = json!({"expected_version":1,"withdraw_token":token});
    fixture.post(&path, request.clone(), 403).await;
    post(&fixture, None, &path, json!({"expected_version":1}), 403).await;
    post(
        &fixture,
        None,
        &path,
        json!({"expected_version":1,"withdraw_token":Uuid::new_v4()}),
        403,
    )
    .await;
    let withdrawn = post(&fixture, None, &path, request.clone(), 200).await;
    assert_eq!(withdrawn["status"], "withdrawn");
    post(&fixture, None, &path, request, 403).await;
    fixture
        .post(&format!("/admin{PRIVACY}/{id}/decision"), approve(), 409)
        .await;
    let cleared:bool=sqlx::query_scalar("SELECT withdraw_token_hash IS NULL AND version=2 AND NOT EXISTS(SELECT FROM audit_logs WHERE target_public_id=$1 AND (details::text LIKE '%withdraw_token%' OR actor_kind<>'system')) FROM privacy_requests WHERE public_id=$1").bind(id).fetch_one(&fixture.pool).await.unwrap();
    assert!(cleared);
    fixture.finish().await;
}

#[tokio::test]
async fn ac60_session_recusal_manual_patch_and_withdrawal() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let (key, scholar) = scholar(&fixture, "黄一").await;
    let owner = User::new(pool, true).await;
    let requester = User::new(pool, true).await;
    let outsider = User::new(pool, false).await;
    bind(&fixture, key, &owner).await;
    let body = privacy(scholar, "correct_profile");
    fixture
        .request(
            Some(&requester),
            PRIVACY,
            Some(body.clone()),
            Some(Uuid::new_v4()),
            false,
            403,
        )
        .await;
    let created = post(&fixture, Some(&requester), PRIVACY, body, 201).await;
    let path = format!("{PRIVACY}/{}", created["id"].as_str().unwrap());
    fixture.get(Some(&owner), &path, 403).await;
    fixture.get(Some(&outsider), &path, 404).await;
    fixture.get(None, &path, 401).await;
    assert_eq!(fixture.get(Some(&requester), &path, 200).await, created);
    let full = fixture.get(Some(&fixture.admin), &path, 200).await;
    assert_eq!(full["materials"], materials());
    assert_eq!(full["version"], 1);
    let decision = format!("/admin{path}/decision");
    let mut request = approve();
    fixture.post(&decision, request.clone(), 422).await;
    request["patch"] = json!([]);
    fixture.post(&decision, request.clone(), 422).await;
    request["patch"] = json!([{"field_name":"name","current_value":"黄一","proposed_value":"黄二","evidence":proof()}]);
    for actor in [&owner, &requester] {
        post(&fixture, Some(actor), &decision, request.clone(), 403).await;
    }
    assert_eq!(
        fixture.post(&decision, request, 200).await["status"],
        "approved"
    );
    let changed:bool=sqlx::query_scalar("SELECT s.name='黄二' AND s.version=2 AND d.active AND d.value_kind='manual' AND d.field_name='name' FROM scholars s JOIN field_decisions d ON d.target_public_id=s.public_id").fetch_one(pool).await.unwrap();
    assert!(changed);
    event(&fixture, scholar, "SCHOLAR_UPSERTED", 10).await;
    sqlx::query("UPDATE privacy_requests SET materials_purged_at=now()")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        fixture.get(Some(&requester), &path, 200).await["materials"],
        json!([])
    );
    let other = post(
        &fixture,
        Some(&requester),
        PRIVACY,
        privacy(scholar, "other"),
        201,
    )
    .await;
    let withdraw = format!("{PRIVACY}/{}/withdraw", other["id"].as_str().unwrap());
    let body = json!({"expected_version":1});
    fixture.post(&withdraw, body.clone(), 403).await;
    post(&fixture, None, &withdraw, body.clone(), 403).await;
    assert_eq!(
        post(&fixture, Some(&requester), &withdraw, body, 200).await["status"],
        "withdrawn"
    );
    fixture.finish().await;
}

#[tokio::test]
async fn ac55_privacy_hide_revokes_binding_but_preserves_public_work() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let pool = &fixture.pool;
    let (key, scholar) = scholar(&fixture, "黄一").await;
    let owner = User::new(pool, false).await;
    let requester = User::new(pool, false).await;
    bind(&fixture, key, &owner).await;
    let (work, _) = fixture.paper("published").await;
    link(&fixture, work, key, proof()).await;
    let row = post(
        &fixture,
        Some(&requester),
        PRIVACY,
        privacy(scholar, "hide_portal"),
        201,
    )
    .await;
    let path = format!("/admin{PRIVACY}/{}/decision", row["id"].as_str().unwrap());
    fixture.notifications.fail_next();
    fixture.post(&path, approve(), 503).await;
    let active: bool = sqlx::query_scalar("SELECT status='active' FROM ownership_bindings")
        .fetch_one(pool)
        .await
        .unwrap();
    assert!(active);
    fixture.post(&path, approve(), 200).await;
    let hidden:bool=sqlx::query_scalar("SELECT s.publication_status='hidden' AND b.status='revoked' AND b.revoke_reason='privacy_hidden' AND a.publication_status='published'
        AND (SELECT count(*) FROM audit_logs WHERE operation_id='decide_privacy_request')=1 FROM scholars s JOIN ownership_bindings b ON b.scholar_id=s.id CROSS JOIN achievements a").fetch_one(pool).await.unwrap();
    assert!(hidden);
    assert_eq!(
        event(&fixture, scholar, "SCHOLAR_HIDDEN", 1).await,
        json!({"data_scope":"real"})
    );
    let recipients: Vec<_> = fixture
        .notifications
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|item| item.template_code == "privacy_request_decided")
        .map(|item| item.recipient_account_id.0)
        .collect();
    assert_eq!(recipients, [requester.public_id, owner.public_id]);
    fixture.finish().await;
}

async fn latest_merge(fixture: &Fixture) -> Uuid {
    sqlx::query_scalar(
        "SELECT public_id FROM governance_decisions
        WHERE decision_kind='merge_scholar' AND decided_by_kind='human' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&fixture.pool)
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "需要本地 PostgreSQL 17"]
async fn undo_merge_restores_orcid_folded_evidence_and_later_paper() {
    use share_mod_governance::{UndoResult, undo_decision_tx};
    let f = Fixture::new().await.unwrap();
    let (b, kept) = scholar(&f, "李明").await;
    let (a, absorbed) = scholar(&f, "李明").await;
    let (work, paper) = f.paper("published").await;
    let (source, _) = f.source().await;
    let keeper = link(&f, work, b, json!([{"原始":1}])).await;
    let folded = link(&f, work, a, json!([{"原始":2}])).await;
    sqlx::query(
        "UPDATE scholars SET orcid='0000-0000-0000-0001',aliases=ARRAY['Ming Li'] WHERE id=$1",
    )
    .bind(a)
    .execute(&f.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO scholar_source_mappings(source_id,external_author_key,scholar_id) VALUES($1,'A',$2)")
        .bind(source).bind(a).execute(&f.pool).await.unwrap();
    f.post(PEOPLE, merge(kept, absorbed), 200).await;
    let decision = latest_merge(&f).await;
    let archived: bool = sqlx::query_scalar(
        "SELECT h.evidence=$1 AND h.original_public_id=$2 AND c.public_id=$3
        AND c.evidence=$4 AND d.public_id=$5 AND s.orcid='0000-0000-0000-0001'
        FROM contribution_history h JOIN contributions c ON c.id=h.kept_contribution_id
        JOIN governance_decisions d ON d.id=h.decision_id JOIN scholars s ON s.id=c.scholar_id",
    )
    .bind(json!([{"原始":2}]))
    .bind(folded)
    .bind(keeper)
    .bind(json!([{"原始":1},{"原始":2}]))
    .bind(decision)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(archived);
    let (later, new_paper) = f.paper("published").await;
    let source_record = record(&f, source, later).await;
    let fresh = link(&f, later, b, json!([{"source_record_id":source_record}])).await;
    sqlx::query("UPDATE contributions SET source_author_key='A' WHERE public_id=$1")
        .bind(fresh)
        .execute(&f.pool)
        .await
        .unwrap();
    let mut tx = f.pool.begin().await.unwrap();
    let result = undo_decision_tx(&mut tx, decision, f.admin.id, true, "拆回不同作者")
        .await
        .unwrap();
    let UndoResult::Undone {
        restored_contributions,
        affected_achievements,
        ..
    } = result
    else {
        panic!("{result:?}")
    };
    assert_eq!(restored_contributions, 3);
    assert!(affected_achievements.contains(&paper) && affected_achievements.contains(&new_paper));
    let restored:bool=sqlx::query_scalar("SELECT
        (SELECT orcid IS NULL AND aliases='{}' FROM scholars WHERE id=$1)
        AND (SELECT orcid='0000-0000-0000-0001' AND publication_status='published' FROM scholars WHERE id=$2)
        AND (SELECT scholar_id=$1 AND evidence=$3 FROM contributions WHERE public_id=$4)
        AND (SELECT scholar_id=$2 AND evidence=$5 FROM contributions WHERE public_id=$6)
        AND (SELECT scholar_id=$2 FROM contributions WHERE public_id=$7)
        AND (SELECT scholar_id=$2 AND origin_scholar_id=$2 AND version=3 FROM scholar_source_mappings)
        AND (SELECT count(*)=1 FROM disambiguation_exclusions WHERE pair_kind='scholar_pair')
        AND (SELECT count(*)=4 FROM outbox_events WHERE priority=1 AND jsonb_array_length(payload->'after_scholar_ids')=2)")
        .bind(b).bind(a).bind(json!([{"原始":1}])).bind(keeper).bind(json!([{"原始":2}])).bind(folded)
        .bind(fresh).fetch_one(&mut *tx).await.unwrap();
    assert!(restored);
    tx.commit().await.unwrap();
    f.finish().await;
}

#[tokio::test]
#[ignore = "需要本地 PostgreSQL 17"]
async fn chained_merge_requires_reverse_order_and_preserves_manual_owner() {
    use share_mod_governance::{UndoConflict, UndoResult, undo_decision_tx};
    let f = Fixture::new().await.unwrap();
    let (a, first) = scholar(&f, "周明").await;
    let (b, middle) = scholar(&f, "周明").await;
    let (_, last) = scholar(&f, "周明").await;
    let original = link(&f, f.paper("published").await.0, a, proof()).await;
    let manual = link(&f, f.paper("published").await.0, a, proof()).await;
    sqlx::query("UPDATE contributions SET scholar_id=$1,decision_source='human',version=version+1 WHERE public_id=$2")
        .bind(b).bind(manual).execute(&f.pool).await.unwrap();
    f.post(PEOPLE, merge(middle, first), 200).await;
    let ab = latest_merge(&f).await;
    let mut request = merge(last, middle);
    request["expected_versions"][middle.to_string()] = json!(2);
    f.post(PEOPLE, request, 200).await;
    let bc = latest_merge(&f).await;
    let mut tx = f.pool.begin().await.unwrap();
    assert!(
        matches!(undo_decision_tx(&mut tx,ab,f.admin.id,false,"顺序").await.unwrap(),
        UndoResult::Blocked{conflicts} if conflicts.contains(&UndoConflict::ChainedMerge))
    );
    assert!(matches!(
        undo_decision_tx(&mut tx, bc, f.admin.id, false, "撤回第二次")
            .await
            .unwrap(),
        UndoResult::Undone {
            restored_contributions: 2,
            ..
        }
    ));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM contributions WHERE scholar_id=$1")
            .bind(b)
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        2
    );
    assert!(matches!(
        undo_decision_tx(&mut tx, ab, f.admin.id, false, "撤回第一次")
            .await
            .unwrap(),
        UndoResult::Undone {
            restored_contributions: 1,
            ..
        }
    ));
    let owners: Vec<(Uuid, i64)> =
        sqlx::query_as("SELECT public_id,scholar_id FROM contributions ORDER BY id")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(owners, [(original, a), (manual, b)]);
    tx.commit().await.unwrap();
    f.finish().await;
}

#[tokio::test]
#[ignore = "需要本地 PostgreSQL 17"]
async fn undo_blocks_reassignment_hide_and_claim_before_any_write() {
    use share_mod_governance::{UndoConflict, UndoResult, undo_decision_tx};
    let f = Fixture::new().await.unwrap();
    let (a, first) = scholar(&f, "陈明").await;
    let (_, kept) = scholar(&f, "陈明").await;
    let (_, other) = scholar(&f, "陈乙").await;
    link(&f, f.paper("published").await.0, a, proof()).await;
    f.post(PEOPLE, merge(kept, first), 200).await;
    let decision = latest_merge(&f).await;
    for (sql,id,expected) in [
        ("UPDATE contributions SET scholar_id=(SELECT id FROM scholars WHERE public_id=$1),decision_source='human',version=version+1",other,UndoConflict::ContributionChanged),
        ("UPDATE scholars SET publication_status='hidden' WHERE public_id=$1",kept,UndoConflict::ScholarChanged),
        ("INSERT INTO claim_applications(scholar_id,applicant_account_id,control_channel,materials)
            SELECT id,(SELECT min(id) FROM accounts),'manual','[{}]' FROM scholars WHERE public_id=$1",kept,UndoConflict::OwnershipChanged),
    ] {
        let mut tx=f.pool.begin().await.unwrap();
        sqlx::query(sql).bind(id).execute(&mut *tx).await.unwrap();
        let result=undo_decision_tx(&mut tx,decision,f.admin.id,true,"检查依赖").await.unwrap();
        assert!(matches!(result,UndoResult::Blocked{conflicts} if conflicts.contains(&expected)));
        let clean:bool=sqlx::query_scalar("SELECT (SELECT count(*)=1 FROM governance_decisions)
            AND NOT EXISTS(SELECT FROM disambiguation_exclusions)
            AND (SELECT publication_status='merged' FROM scholars WHERE id=$1)")
            .bind(a).fetch_one(&mut *tx).await.unwrap();
        assert!(clean);
        tx.rollback().await.unwrap();
    }
    f.finish().await;
}
