SELECT claim.id
FROM claim_applications claim
JOIN LATERAL (
    SELECT proof.public_id, proof.expires_at FROM control_proofs proof
    WHERE proof.claim_id = claim.id AND proof.account_id = claim.applicant_account_id
      AND proof.evidence_version = claim.evidence_version AND proof.invalidated_at IS NULL
    ORDER BY proof.expires_at DESC, proof.id DESC LIMIT 1
) current_proof ON true
WHERE claim.claim_status = 'pending_review'
  AND current_proof.expires_at > statement_timestamp()
  AND current_proof.expires_at <= statement_timestamp() + interval '24 hours'
  AND EXISTS (
      SELECT 1 FROM accounts recipient
      WHERE (recipient.id = claim.applicant_account_id OR (recipient.is_admin AND recipient.status = 'active'))
        AND NOT EXISTS (SELECT 1 FROM notifications notice
                        WHERE notice.recipient_account_id = recipient.id
                          AND notice.event_id = current_proof.public_id)
  )
ORDER BY current_proof.expires_at, claim.id
LIMIT 100 FOR UPDATE OF claim SKIP LOCKED
