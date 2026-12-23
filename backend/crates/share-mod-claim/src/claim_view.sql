SELECT claim.public_id AS id, applicant.public_id AS account_id, scholar.public_id AS scholar_id,
       claim.claim_status, claim.control_status, claim.version, claim.evidence_version,
       claim.control_channel, claim.materials,
       (SELECT MAX(proof.expires_at) FROM control_proofs proof
        WHERE proof.claim_id = claim.id AND proof.account_id = claim.applicant_account_id
          AND proof.evidence_version = claim.evidence_version AND proof.invalidated_at IS NULL) AS proof_expires_at,
       claim.reason, claim.multi_portal_reason, claim.ownership_conflict, claim.created_at, claim.updated_at,
       claim.manual_requested_at AS manual_verification_requested_at,
       verifier.public_id AS manual_verification_requested_by
FROM claim_applications claim
JOIN scholars scholar ON scholar.id = claim.scholar_id
JOIN accounts applicant ON applicant.id = claim.applicant_account_id
LEFT JOIN accounts verifier ON verifier.id = claim.manual_requested_by
