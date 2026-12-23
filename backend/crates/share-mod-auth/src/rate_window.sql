-- The 5th/20th newest charge must expire before another request fits. A denied
-- request is never a charge. If windows overlap, return the last one to open.
WITH recent AS (
    SELECT created_at, details->>'email_hash' = $1 AS same_email,
           details->>'ip_hash' = $2 AS same_ip
    FROM audit_logs
    WHERE operation_id IN ('register', 'resend_activation', 'request_password_reset')
      AND actor_kind = 'system' AND target_kind = 'account'
      AND created_at > now() - interval '1 hour'
      AND details @> '{"rate_bucket":"account_mail","rate_counted":true}'::jsonb
      AND (details->>'email_hash' = $1 OR details->>'ip_hash' = $2)
), limits(kind, opens_at) AS (VALUES
    ('email_hour', (SELECT created_at + interval '1 hour' FROM recent
                    WHERE same_email ORDER BY created_at DESC OFFSET 4 LIMIT 1)),
    ('ip_hour',    (SELECT created_at + interval '1 hour' FROM recent
                    WHERE same_ip ORDER BY created_at DESC OFFSET 19 LIMIT 1)),
    ('cooldown',   (SELECT max(created_at) + interval '60 seconds' FROM recent
                    WHERE same_email AND $3::boolean))
)
SELECT kind, ceil(extract(epoch FROM opens_at - now()))::bigint
FROM limits WHERE opens_at > now() ORDER BY opens_at DESC, kind LIMIT 1
