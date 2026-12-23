SELECT recipient.public_id, claim.public_id, current_proof.public_id, recipient.status = 'active'
FROM claim_applications claim
JOIN LATERAL (
    SELECT proof.public_id, proof.expires_at FROM control_proofs proof
    WHERE proof.claim_id = claim.id AND proof.account_id = claim.applicant_account_id
      AND proof.evidence_version = claim.evidence_version AND proof.invalidated_at IS NULL
    ORDER BY proof.expires_at DESC, proof.id DESC LIMIT 1
) current_proof ON true
JOIN accounts recipient ON recipient.id = claim.applicant_account_id OR (recipient.is_admin AND recipient.status = 'active')
WHERE claim.id = $1 AND claim.claim_status = 'pending_review'
  AND current_proof.expires_at > statement_timestamp()
  AND current_proof.expires_at <= statement_timestamp() + interval '24 hours'
  AND NOT EXISTS (SELECT 1 FROM notifications notice WHERE notice.recipient_account_id = recipient.id
                  AND notice.event_id = current_proof.public_id)
ORDER BY recipient.id
