use std::sync::Arc;

use async_trait::async_trait;
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use share_core::{
    AppError, AppState, RequestContext,
    tx_handoffs::{NotificationEnqueueInput, NotificationTxWriter, TxServices},
};
use share_domain::{AccountId, ClaimId, ScholarId};
use share_mod_claim::{
    claims::{ClaimView, ClaimWriter, WriteResult, get, list},
    input::{CreateClaim, SupplementClaim, Withdraw},
    run_claim_maintenance_tick,
};
use share_storage::{AppConfig, PgTx, VerifiedSession, ensure_initial_schema};
use sqlx::PgPool;
use uuid::Uuid;

struct TestNotifications;

#[async_trait]
impl NotificationTxWriter for TestNotifications {
    async fn enqueue_in_app_and_email(
        &self,
        tx: &mut PgTx<'_>,
        input: NotificationEnqueueInput,
    ) -> Result<Uuid, AppError> {
        let notice = sqlx::query_scalar("INSERT INTO notifications(recipient_account_id,event_id,template_code,target_kind,target_public_id,summary) SELECT id,$2,$3,$4,$5,$6 FROM accounts WHERE public_id=$1 RETURNING public_id")
            .bind(input.recipient_account_id.0).bind(input.event_id).bind(&input.template_code)
            .bind(input.target_kind).bind(input.target_public_id).bind(input.summary)
            .fetch_one(&mut **tx).await.unwrap();
        sqlx::query("INSERT INTO fixture_notifications VALUES ($1,$2,$3,$4)")
            .bind(input.event_id)
            .bind(input.recipient_account_id.0)
            .bind(input.template_code)
            .bind(input.enqueue_email)
            .execute(&mut **tx)
            .await
            .expect("fixture notification insert");
        Ok(notice)
    }
}

async fn setup(pool: PgPool) -> AppState {
    ensure_initial_schema(&pool).await.unwrap();
    sqlx::query("CREATE TABLE fixture_notifications(event_id uuid, recipient uuid, template text, email_requested boolean, PRIMARY KEY(recipient,event_id))")
        .execute(&pool).await.unwrap();
    let mut services = TxServices::unimplemented();
    services.binding = share_mod_claim::binding_tx_writer();
    services.notification = Arc::new(TestNotifications);
    AppState::with_tx_services(pool, AppConfig::from_env().unwrap(), services)
}

async fn account(pool: &PgPool, name: &str, admin: bool) -> RequestContext {
    let (account_db_id,public_id):(i64,Uuid)=sqlx::query_as("INSERT INTO accounts(username,username_lower,display_name,email,email_normalized,password_hash,status,is_admin) VALUES ($1,$1,$1,$1||'@example.edu',$1||'@example.edu','test-disabled','active',$2) RETURNING id,public_id")
        .bind(name).bind(admin).fetch_one(pool).await.unwrap();
    let expiry = Utc::now() + Duration::hours(1);
    RequestContext {
        request_id: Uuid::new_v4().to_string(),
        session: Some(VerifiedSession {
            account_db_id,
            account_public_id: AccountId(public_id),
            session_public_id: Uuid::new_v4(),
            is_admin: admin,
            csrf_token_hash: String::new(),
            idle_expires_at: expiry,
            absolute_expires_at: expiry,
        }),
    }
}

async fn scholar(pool: &PgPool, status: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO scholars(name,normalized_name,publication_status,data_scope) VALUES ('模拟学者','模拟学者',$1,'simulated') RETURNING public_id").bind(status).fetch_one(pool).await.unwrap()
}

fn material() -> Value {
    json!({"kind":"institution_page","url":"https://example.edu/people","explanation":"公开署名"})
}

fn request(id: Uuid) -> CreateClaim {
    serde_json::from_value(
        json!({"scholar_id":id,"control_channel":"manual","materials":[material()]}),
    )
    .unwrap()
}

fn applied(result: WriteResult) -> ClaimView {
    match result {
        WriteResult::Applied(view) => *view,
        WriteResult::Conflict { code, .. } => panic!("unexpected {code}"),
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn create_visibility_binding_and_pagination(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let other = account(&state.pool, "other", false).await;
    let admin = account(&state.pool, "reviewer", true).await;
    let first = scholar(&state.pool, "published").await;
    let second = scholar(&state.pool, "published").await;
    let hidden = scholar(&state.pool, "hidden").await;
    let mut tx = state.pool.begin().await.unwrap();
    let writer = ClaimWriter::new(&state, &owner).unwrap();
    assert_eq!(
        writer
            .create(&mut tx, &request(hidden))
            .await
            .unwrap_err()
            .status_code()
            .as_u16(),
        404
    );
    let mut invalid = request(first);
    invalid.materials.clear();
    assert_eq!(
        writer
            .create(&mut tx, &invalid)
            .await
            .unwrap_err()
            .status_code()
            .as_u16(),
        422
    );
    let created = applied(writer.create(&mut tx, &request(first)).await.unwrap());
    let contract: Value =
        serde_json::from_str(include_str!("../../../../docs/dev/contracts/openapi.json")).unwrap();
    let required = contract["components"]["schemas"]["Resp_ClaimApplication"]["required"]
        .as_array()
        .unwrap();
    let serialized = json!(&created);
    assert_eq!(serialized.as_object().unwrap().len(), required.len());
    assert!(
        required
            .iter()
            .all(|key| serialized.get(key.as_str().unwrap()).is_some())
    );
    assert_eq!((created.version, created.evidence_version), (1, 1));
    assert_eq!(
        (
            created.claim_status.as_str(),
            created.control_status.as_str()
        ),
        ("submitted", "unverified")
    );
    let WriteResult::Conflict { code, details } =
        writer.create(&mut tx, &request(first)).await.unwrap()
    else {
        panic!("duplicate created")
    };
    assert_eq!(code, "EXISTING_PENDING_CLAIM");
    assert_eq!(details["claim_id"], json!(created.id));
    let role:String=sqlx::query_scalar("SELECT details->>'actor_role' FROM audit_logs WHERE operation_id='create_claim' AND result='succeeded' AND target_public_id=$1").bind(created.id).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(role, "user");
    let private_error = ClaimWriter::new(&state, &other)
        .unwrap()
        .withdraw(
            &mut tx,
            ClaimId(created.id),
            &Withdraw {
                expected_version: 0,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(private_error.status_code().as_u16(), 404);
    assert_eq!(
        get(
            &mut tx,
            other.require_session().unwrap(),
            ClaimId(created.id)
        )
        .await
        .unwrap_err()
        .status_code()
        .as_u16(),
        404
    );
    assert_eq!(
        get(
            &mut tx,
            admin.require_session().unwrap(),
            ClaimId(created.id)
        )
        .await
        .unwrap()
        .id,
        created.id
    );
    sqlx::query("UPDATE claim_applications SET claim_status='approved',reviewer_account_id=$2,reviewed_at=now() WHERE public_id=$1").bind(created.id).bind(admin.require_session().unwrap().account_db_id).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO ownership_bindings (scholar_id,account_id,approved_claim_id) SELECT scholar_id,applicant_account_id,id FROM claim_applications WHERE public_id=$1").bind(created.id).execute(&mut *tx).await.unwrap();
    assert!(matches!(
        ClaimWriter::new(&state, &other)
            .unwrap()
            .create(&mut tx, &request(first))
            .await
            .unwrap(),
        WriteResult::Conflict {
            code: "PORTAL_ALREADY_CLAIMED",
            ..
        }
    ));
    let mut additional = request(second);
    assert_eq!(
        writer
            .create(&mut tx, &additional)
            .await
            .unwrap_err()
            .status_code()
            .as_u16(),
        422
    );
    additional.multi_portal_reason = Some("两个不同门户".into());
    applied(writer.create(&mut tx, &additional).await.unwrap());
    let page = list(&mut tx, owner.require_session().unwrap(), None, 1, None)
        .await
        .unwrap();
    assert_eq!((page.items.len(), page.total), (1, 2));
    let third = scholar(&state.pool, "published").await;
    let mut later = request(third);
    later.multi_portal_reason = Some("另一公开身份".into());
    let later_id = applied(writer.create(&mut tx, &later).await.unwrap()).id;
    sqlx::query("UPDATE claim_applications SET created_at=clock_timestamp() WHERE public_id=$1")
        .bind(later_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    let next = list(
        &mut tx,
        owner.require_session().unwrap(),
        None,
        1,
        page.next,
    )
    .await
    .unwrap();
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.total, page.total);
    assert_ne!(next.items[0].id, later_id);
    assert_ne!(page.items[0].id, next.items[0].id);
    assert!(next.next.is_none());
    assert_eq!(
        list(&mut tx, other.require_session().unwrap(), None, 20, None)
            .await
            .unwrap()
            .total,
        0
    );
    tx.rollback().await.unwrap();
    for table in ["claim_applications", "fixture_notifications", "audit_logs"] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(&state.pool)
                .await
                .unwrap(),
            0
        );
    }
}

async fn seed_evidence(tx: &mut PgTx<'_>, claim: ClaimId) {
    for statement in [
        "INSERT INTO claim_email_challenges(claim_id,account_id,evidence_version,target_email,code_hmac,expires_at) SELECT id,applicant_account_id,evidence_version,'lin@example.edu',repeat('0',64),now()+interval '5 minutes' FROM claim_applications WHERE public_id=$1",
        "INSERT INTO orcid_oauth_states(state_hash,claim_id,account_id,evidence_version,redirect_uri,status,expires_at) SELECT encode(digest(gen_random_uuid()::text,'sha256'),'hex'),id,applicant_account_id,evidence_version,'https://example.edu/callback','exchanging',now()+interval '10 minutes' FROM claim_applications WHERE public_id=$1",
        "INSERT INTO control_proofs(claim_id,account_id,evidence_version,channel,summary,verified_at,expires_at) SELECT id,applicant_account_id,evidence_version,'email','{}'::jsonb,now(),now()+interval '7 days' FROM claim_applications WHERE public_id=$1",
    ] {
        sqlx::query(statement)
            .bind(claim.0)
            .execute(&mut **tx)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn privacy_revoke_joins_governance_transaction(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let reviewer = account(&state.pool, "reviewer", true).await;
    let target = ScholarId(scholar(&state.pool, "published").await);
    let mut tx = state.pool.begin().await.unwrap();
    let binding = &state.tx_services.binding;
    assert_eq!(
        binding
            .revoke_for_privacy_hide(&mut tx, target)
            .await
            .unwrap(),
        None
    );
    let claim = applied(
        ClaimWriter::new(&state, &owner)
            .unwrap()
            .create(&mut tx, &request(target.0))
            .await
            .unwrap(),
    )
    .id;
    sqlx::query("UPDATE claim_applications SET claim_status='approved',reviewed_at=now(),reviewer_account_id=$2 WHERE public_id=$1").bind(claim).bind(reviewer.require_session().unwrap().account_db_id).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO ownership_bindings(scholar_id,account_id,approved_claim_id) SELECT scholar_id,applicant_account_id,id FROM claim_applications WHERE public_id=$1").bind(claim).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    for commit in [false, true] {
        let mut tx = state.pool.begin().await.unwrap();
        assert_eq!(
            binding
                .revoke_for_privacy_hide(&mut tx, target)
                .await
                .unwrap(),
            Some(owner.require_session().unwrap().account_public_id)
        );
        assert_eq!(
            binding
                .revoke_for_privacy_hide(&mut tx, target)
                .await
                .unwrap(),
            None
        );
        sqlx::query("UPDATE scholars SET publication_status='hidden' WHERE public_id=$1")
            .bind(target.0)
            .execute(&mut *tx)
            .await
            .unwrap();
        if commit {
            tx.commit().await.unwrap();
        } else {
            tx.rollback().await.unwrap();
        }
        let result:(String,String,i64,Option<String>,bool,String)=sqlx::query_as("SELECT scholar.publication_status,binding.status,binding.version,binding.revoke_reason,binding.revoked_at IS NOT NULL,claim.claim_status FROM ownership_bindings binding JOIN scholars scholar ON scholar.id=binding.scholar_id JOIN claim_applications claim ON claim.id=binding.approved_claim_id").fetch_one(&state.pool).await.unwrap();
        let expected = if commit {
            ("hidden", "revoked", 2, Some("privacy_hidden"), true)
        } else {
            ("published", "active", 1, None, false)
        };
        assert_eq!(
            (
                result.0.as_str(),
                result.1.as_str(),
                result.2,
                result.3.as_deref(),
                result.4
            ),
            expected
        );
        assert_eq!(result.5, "approved");
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn maintenance_retries_deduplicates_and_expires(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let admin = account(&state.pool, "reviewer", true).await;
    account(&state.pool, "retired", true).await;
    account(&state.pool, "outsider", false).await;
    let target = scholar(&state.pool, "published").await;
    let mut tx = state.pool.begin().await.unwrap();
    let claim = ClaimId(
        applied(
            ClaimWriter::new(&state, &owner)
                .unwrap()
                .create(&mut tx, &request(target))
                .await
                .unwrap(),
        )
        .id,
    );
    seed_evidence(&mut tx, claim).await;
    sqlx::query(
        "UPDATE claim_applications SET claim_status='pending_review',control_status='verified'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE accounts SET status='disabled' WHERE username IN ('owner','retired')")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(run_claim_maintenance_tick(&state).await.unwrap(), 0);
    let proof: Uuid = sqlx::query_scalar(
        "UPDATE control_proofs SET expires_at=now()+interval '23 hours' RETURNING public_id",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    let mut unavailable = state.clone();
    unavailable.tx_services.notification = TxServices::unimplemented().notification;
    assert!(run_claim_maintenance_tick(&unavailable).await.is_err());
    let (first, second) = tokio::join!(
        run_claim_maintenance_tick(&state),
        run_claim_maintenance_tick(&state)
    );
    assert_eq!(first.unwrap() + second.unwrap(), 2);
    assert_eq!(run_claim_maintenance_tick(&state).await.unwrap(), 0);
    let rows:Vec<(Uuid,bool)> = sqlx::query_as("SELECT f.recipient,f.email_requested FROM fixture_notifications f JOIN notifications n ON n.event_id=f.event_id JOIN accounts a ON a.id=n.recipient_account_id AND a.public_id=f.recipient WHERE n.event_id=$1 AND n.template_code='claim_proof_expiring' AND n.target_kind='claim' AND n.target_public_id=$2 ORDER BY f.email_requested").bind(proof).bind(claim.0).fetch_all(&state.pool).await.unwrap();
    assert_eq!(
        rows,
        vec![
            (owner.require_session().unwrap().account_public_id.0, false),
            (admin.require_session().unwrap().account_public_id.0, true)
        ]
    );
    sqlx::query("UPDATE control_proofs SET verified_at=now()-interval '7 days', expires_at=now()")
        .execute(&state.pool)
        .await
        .unwrap();
    assert_eq!(run_claim_maintenance_tick(&unavailable).await.unwrap(), 1);
    assert_eq!(run_claim_maintenance_tick(&state).await.unwrap(), 0);
    let mut tx = state.pool.begin().await.unwrap();
    let view = get(&mut tx, admin.require_session().unwrap(), claim)
        .await
        .unwrap();
    assert_eq!(
        (
            view.claim_status.as_str(),
            view.control_status.as_str(),
            view.version
        ),
        ("needs_supplement", "expired", 2)
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_logs WHERE operation_id='expire_claim_proof'"
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap(),
        1
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn reads_expire_only_visible_current_proofs_once(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let outsider = account(&state.pool, "outsider", false).await;
    let target = scholar(&state.pool, "published").await;
    let mut tx = state.pool.begin().await.unwrap();
    let id = ClaimId(
        applied(
            ClaimWriter::new(&state, &owner)
                .unwrap()
                .create(&mut tx, &request(target))
                .await
                .unwrap(),
        )
        .id,
    );
    seed_evidence(&mut tx, id).await;
    sqlx::query("UPDATE claim_applications SET claim_status='pending_review',control_status='verified',version=3 WHERE public_id=$1").bind(id.0).execute(&mut *tx).await.unwrap();
    let active = get(&mut tx, owner.require_session().unwrap(), id)
        .await
        .unwrap();
    assert_eq!(
        (active.version, active.control_status.as_str()),
        (3, "verified")
    );
    sqlx::query("UPDATE control_proofs SET verified_at=statement_timestamp()-interval '7 days',expires_at=statement_timestamp()").execute(&mut *tx).await.unwrap();
    assert!(
        get(&mut tx, outsider.require_session().unwrap(), id)
            .await
            .is_err()
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT version FROM claim_applications WHERE public_id=$1")
            .bind(id.0)
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        3
    );
    let page = list(
        &mut tx,
        owner.require_session().unwrap(),
        Some(share_domain::ClaimStatus::NeedsSupplement),
        20,
        None,
    )
    .await
    .unwrap();
    assert_eq!((page.total, page.items.len()), (1, 1));
    for _ in 0..2 {
        let expired = get(&mut tx, owner.require_session().unwrap(), id)
            .await
            .unwrap();
        assert_eq!(
            (
                expired.claim_status.as_str(),
                expired.control_status.as_str(),
                expired.version,
                expired.evidence_version
            ),
            ("needs_supplement", "expired", 4, 1)
        );
    }
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn concurrent_create_and_withdraw_commit_once(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let target = scholar(&state.pool, "published").await;
    let create_once = || async {
        let mut tx = state.pool.begin().await.unwrap();
        let result = ClaimWriter::new(&state, &owner)
            .unwrap()
            .create(&mut tx, &request(target))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        result
    };
    let (first, second) = tokio::join!(create_once(), create_once());
    let id = match (first, second) {
        (
            WriteResult::Applied(view),
            WriteResult::Conflict {
                code: "EXISTING_PENDING_CLAIM",
                details,
            },
        )
        | (
            WriteResult::Conflict {
                code: "EXISTING_PENDING_CLAIM",
                details,
            },
            WriteResult::Applied(view),
        ) => {
            assert_eq!(details["claim_id"], json!(view.id));
            ClaimId(view.id)
        }
        _ => panic!("expected exactly one committed application"),
    };
    let withdraw_once = || async {
        let mut tx = state.pool.begin().await.unwrap();
        let result = ClaimWriter::new(&state, &owner)
            .unwrap()
            .withdraw(
                &mut tx,
                id,
                &Withdraw {
                    expected_version: 1,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        result
    };
    let (first, second) = tokio::join!(withdraw_once(), withdraw_once());
    assert!(matches!(
        (first, second),
        (
            WriteResult::Applied(_),
            WriteResult::Conflict {
                code: "VERSION_CONFLICT",
                ..
            }
        ) | (
            WriteResult::Conflict {
                code: "VERSION_CONFLICT",
                ..
            },
            WriteResult::Applied(_)
        )
    ));
    let counts: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM claim_applications WHERE version=2 AND claim_status='withdrawn'),(SELECT count(*) FROM fixture_notifications),(SELECT count(*) FROM audit_logs WHERE result='failed')").fetch_one(&state.pool).await.unwrap();
    assert_eq!(counts, (1, 2, 2));
}

#[sqlx::test(migrations = false)]
#[ignore = "requires PostgreSQL 17 DATABASE_URL with CREATE DATABASE permission"]
async fn supplement_withdraw_and_invalidate(pool: PgPool) {
    let state = setup(pool).await;
    let owner = account(&state.pool, "owner", false).await;
    let stranger = account(&state.pool, "stranger", false).await;
    let target = scholar(&state.pool, "published").await;
    let writer = ClaimWriter::new(&state, &owner).unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    let created:CreateClaim=serde_json::from_value(json!({"scholar_id":target,"control_channel":"email","email":"lin@example.edu","materials":[material()]})).unwrap();
    let id = ClaimId(applied(writer.create(&mut tx, &created).await.unwrap()).id);
    sqlx::query("UPDATE claim_applications SET claim_status='pending_review',control_status='verified',version=3 WHERE public_id=$1").bind(id.0).execute(&mut *tx).await.unwrap();
    seed_evidence(&mut tx, id).await;
    let mut data = json!({"expected_version":3,"control_channel":"email","email":"Lin@EXAMPLE.EDU","materials":[material()]});
    let same: SupplementClaim = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(
        applied(writer.supplement(&mut tx, id, &same).await.unwrap()).version,
        3
    );
    data["email"] = json!("different@example.edu");
    let changed = serde_json::from_value(data.clone()).unwrap();
    let updated = applied(writer.supplement(&mut tx, id, &changed).await.unwrap());
    assert_eq!((updated.version, updated.evidence_version), (4, 2));
    assert_eq!(
        (
            updated.claim_status.as_str(),
            updated.control_status.as_str()
        ),
        ("verifying", "unverified")
    );
    assert!(updated.proof_expires_at.is_none());
    assert!(matches!(
        writer.supplement(&mut tx, id, &changed).await.unwrap(),
        WriteResult::Conflict {
            code: "VERSION_CONFLICT",
            ..
        }
    ));
    seed_evidence(&mut tx, id).await;
    let withdraw = Withdraw {
        expected_version: 4,
    };
    assert_eq!(
        ClaimWriter::new(&state, &stranger)
            .unwrap()
            .withdraw(&mut tx, id, &withdraw)
            .await
            .unwrap_err()
            .status_code()
            .as_u16(),
        404
    );
    let withdrawn = applied(writer.withdraw(&mut tx, id, &withdraw).await.unwrap());
    assert_eq!((withdrawn.version, withdrawn.evidence_version), (5, 2));
    assert_eq!(withdrawn.claim_status, "withdrawn");
    for (table, predicate) in [
        ("control_proofs", "invalidated_at IS NOT NULL"),
        ("claim_email_challenges", "invalidated_at IS NOT NULL"),
        ("orcid_oauth_states", "status='failed'"),
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(&format!(
                "SELECT count(*) FROM {table} WHERE {predicate}"
            ))
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            2
        );
    }
    data["expected_version"] = json!(5);
    assert!(matches!(
        writer
            .supplement(&mut tx, id, &serde_json::from_value(data).unwrap())
            .await
            .unwrap(),
        WriteResult::Conflict {
            code: "STATE_CONFLICT",
            ..
        }
    ));
    tx.commit().await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fixture_notifications")
            .fetch_one(&state.pool)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_logs WHERE result='succeeded'")
            .fetch_one(&state.pool)
            .await
            .unwrap(),
        3
    );
}
