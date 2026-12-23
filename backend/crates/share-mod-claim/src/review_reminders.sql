WITH review_clock AS (
    SELECT $1::timestamptz AS checked_at,
           $1::timestamptz AT TIME ZONE 'Asia/Shanghai' AS local_now,
           string_to_array(nullif(current_setting('share.claim_review_holidays', true), ''), ',')::date[] AS holidays
), due AS MATERIALIZED (
    SELECT claim.public_id, claim.applicant_account_id, proof.event_id
    FROM claim_applications claim
    CROSS JOIN review_clock clock
    JOIN LATERAL (
        SELECT p.created_at AT TIME ZONE 'Asia/Shanghai' AS review_start,
               md5('claim_review_overdue:' || p.public_id::text)::uuid AS event_id
        FROM control_proofs p
        WHERE p.claim_id = claim.id AND p.account_id = claim.applicant_account_id
          AND p.evidence_version = claim.evidence_version AND p.invalidated_at IS NULL
          AND p.expires_at > clock.checked_at
        ORDER BY p.expires_at DESC, p.id DESC LIMIT 1
    ) proof ON true
    WHERE claim.claim_status = 'pending_review'
      AND (SELECT sum(greatest(interval '0',
                  least(clock.local_now, workday + interval '18 hours') -
                  greatest(proof.review_start, workday + interval '9 hours')))
           FROM generate_series(date_trunc('day', proof.review_start), clock.local_now, interval '1 day') workday
           WHERE extract(isodow FROM workday) <= 5
             AND NOT (workday::date = ANY(coalesce(clock.holidays, '{}'::date[])))) >= interval '9 hours'
      AND EXISTS (SELECT FROM accounts reviewer WHERE reviewer.is_admin AND reviewer.status = 'active'
                  AND reviewer.id <> claim.applicant_account_id
                  AND NOT EXISTS (SELECT FROM notifications n WHERE n.recipient_account_id = reviewer.id AND n.event_id = proof.event_id))
    ORDER BY proof.review_start, claim.id LIMIT 100 FOR UPDATE OF claim SKIP LOCKED
)
SELECT reviewer.public_id, due.public_id, due.event_id FROM due
JOIN accounts reviewer ON reviewer.is_admin AND reviewer.status = 'active' AND reviewer.id <> due.applicant_account_id
WHERE NOT EXISTS (SELECT FROM notifications n WHERE n.recipient_account_id = reviewer.id AND n.event_id = due.event_id)
ORDER BY due.public_id, reviewer.id
