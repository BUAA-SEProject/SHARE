use sqlx::PgPool;
use uuid::Uuid;

// Cross-module writes are fixtures in the isolated sqlx test database only.
pub async fn seed_binding(db: &PgPool, owner: i64, reviewer: i64) -> (Uuid, Uuid) {
    let (scholar, scholar_public_id): (i64, Uuid) = sqlx::query_as(
        "INSERT INTO scholars (name, normalized_name, publication_status)
         VALUES ('Scholar', 'scholar', 'published') RETURNING id, public_id",
    )
    .fetch_one(db)
    .await
    .unwrap();
    let claim: i64 = sqlx::query_scalar(
        "INSERT INTO claim_applications (scholar_id, applicant_account_id, claim_status, control_channel,
             control_status, materials, reviewer_account_id, reviewed_at)
         VALUES ($1, $2, 'approved', 'manual', 'manual_verified', '[{}]'::jsonb, $3, now()) RETURNING id",
    ).bind(scholar).bind(owner).bind(reviewer).fetch_one(db).await.unwrap();
    let binding = sqlx::query_scalar(
        "INSERT INTO ownership_bindings (account_id, scholar_id, approved_claim_id, status, version)
         VALUES ($1, $2, $3, 'active', 3) RETURNING public_id",
    ).bind(owner).bind(scholar).bind(claim).fetch_one(db).await.unwrap();
    (binding, scholar_public_id)
}
