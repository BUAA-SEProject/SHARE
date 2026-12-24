SELECT claim.public_id AS id, applicant.public_id AS account_id, scholar.public_id AS scholar_id,
       scholar.name AS scholar_name, org.canonical_name AS scholar_organization_name,
       applicant.username AS applicant_username, applicant.display_name AS applicant_display_name,
       concat('***@',split_part(applicant.email,'@',2)) AS applicant_email_masked,
       claim.control_channel AS verification_channel,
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
LEFT JOIN organizations org ON org.id = (
    SELECT c.affiliation_org_id FROM contributions c
    WHERE c.scholar_id=scholar.id AND c.status='confirmed' AND c.affiliation_org_id IS NOT NULL
    GROUP BY c.affiliation_org_id ORDER BY count(*) DESC, max(c.created_at) DESC, c.affiliation_org_id LIMIT 1
)
JOIN accounts applicant ON applicant.id = claim.applicant_account_id
LEFT JOIN accounts verifier ON verifier.id = claim.manual_requested_by
