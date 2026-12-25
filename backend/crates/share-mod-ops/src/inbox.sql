-- 审批收件箱两阶段查询：
-- 1. 轻量化 pending 仅提取计数/过滤/排序所需的最小列（走 0018 待办部分索引），避免全量拼装 jsonb 与 LATERAL 子查询；
-- 2. 仅对当前分页 page（最多 100 条）回填 detail、allowed_actions 与回避判定。
WITH pending AS (
    SELECT c.id AS row_id, c.public_id AS id, 'claim' AS kind, c.claim_status AS status, c.version,
           '认领学者门户 · ' || s.name AS title, coalesce(c.reason,c.multi_portal_reason,'申请认领学者门户') AS summary,
           c.applicant_account_id AS applicant, s.public_id AS target_id, 'scholar' AS target_type,
           s.name AS target_name, c.created_at, false AS related
    FROM claim_applications c JOIN scholars s ON s.id=c.scholar_id
    WHERE c.claim_status IN ('submitted','verifying','needs_supplement','pending_review')
    UNION ALL
    SELECT r.id, r.public_id,'submission',r.status,r.version,
           '成果补录 · ' || coalesce(r.achievement_payload->'achievement_spec'->>'title',s.name),'为 ' || s.name || ' 补录成果',
           r.submitter_account_id,s.public_id,'scholar',s.name,r.created_at,false
    FROM submissions r JOIN scholars s ON s.id=r.scholar_id
    WHERE r.status='submitted'
    UNION ALL
    SELECT r.id, r.public_id,'correction',r.status,r.version,'信息更正 · ' || coalesce(a.title,s.name,'原记录'),
           concat('申请更正 ',jsonb_array_length(r.patch),' 项信息'),r.submitter_account_id,
           r.target_public_id,r.target_type,coalesce(a.title,s.name,'原记录'),r.created_at,false
    FROM corrections r
    LEFT JOIN achievements a ON r.target_type='achievement' AND a.public_id=r.target_public_id
    LEFT JOIN scholars s ON r.target_type='scholar' AND s.public_id=r.target_public_id
    WHERE r.status='submitted'
    UNION ALL
    SELECT p.id, p.public_id,'privacy',p.status,p.version,'个人信息异议 · ' || s.name,p.reason,
           p.requester_account_id,s.public_id,'scholar',s.name,p.created_at,false
    FROM privacy_requests p JOIN scholars s ON s.id=p.scholar_id
    WHERE p.status='submitted'
    UNION ALL
    SELECT d.id, d.public_id,'dispute',d.status,d.version,'门户归属争议 · ' || s.name,d.reason,
           d.initiator_account_id,s.public_id,'scholar',s.name,d.created_at,b.account_id=$1
    FROM ownership_disputes d JOIN scholars s ON s.id=d.scholar_id
    JOIN ownership_bindings b ON b.id=d.target_binding_id
    WHERE d.status='open'
), matched AS MATERIALIZED (
    SELECT p.*,coalesce(u.display_name,'未登录申请人') AS applicant_name,u.username AS applicant_username,
           coalesce(p.applicant=$1,false) AS self_submitted
    FROM pending p LEFT JOIN accounts u ON u.id=p.applicant
    WHERE $3::text='' OR strpos(lower(concat_ws(' ',p.title,u.display_name,u.username,p.target_name)),lower($3))>0
), counts AS (
    SELECT count(*) AS "all",count(*) FILTER(WHERE kind='claim') AS claim,
           count(*) FILTER(WHERE kind='submission') AS submission,count(*) FILTER(WHERE kind='correction') AS correction,
           count(*) FILTER(WHERE kind='privacy') AS privacy,count(*) FILTER(WHERE kind='dispute') AS dispute
    FROM matched
), page AS MATERIALIZED (
    SELECT * FROM matched WHERE $2='all' OR kind=$2
    ORDER BY created_at DESC,kind,id LIMIT $5 OFFSET $4
), page_details AS (
    SELECT pg.kind, pg.row_id,
           jsonb_build_object('proof',c.control_status,'control_status',c.control_status,
               'channel',c.control_channel,'verification_channel',c.control_channel,
               'email_masked',concat('***@',split_part(u.email,'@',2)),
               'proof_expires_at',p.expires_at,'evidence_version',c.evidence_version,
               'materials',c.materials,'manual_reason',p.manual_reason,'multi_portal_reason',c.multi_portal_reason) AS detail,
           CASE WHEN c.claim_status='pending_review' AND p.expires_at>now()
                     AND u.status='active' AND s.publication_status='published'
                     AND NOT EXISTS (SELECT FROM ownership_bindings b WHERE b.status='active'
                          AND (b.scholar_id=s.id OR (c.multi_portal_reason IS NULL AND b.account_id=u.id)))
                THEN ARRAY['approve','request_supplement','reject']
                WHEN c.claim_status='pending_review' THEN ARRAY['request_supplement','reject']
                WHEN c.claim_status='needs_supplement' THEN ARRAY['record_manual_proof','reject']
                ELSE ARRAY['record_manual_proof','request_supplement','reject'] END AS actions
    FROM page pg
    JOIN claim_applications c ON pg.kind='claim' AND c.id=pg.row_id
    JOIN scholars s ON s.id=c.scholar_id
    JOIN accounts u ON u.id=c.applicant_account_id
    LEFT JOIN LATERAL (
        SELECT expires_at,CASE WHEN channel='manual' THEN summary->>'note' END AS manual_reason
        FROM control_proofs
        WHERE claim_id=c.id AND account_id=u.id AND evidence_version=c.evidence_version AND invalidated_at IS NULL
        ORDER BY expires_at DESC LIMIT 1
    ) p ON true
    UNION ALL
    SELECT pg.kind, pg.row_id,
           jsonb_build_object('achievement_type',spec->'type','title',spec->'title','year',spec->'statistical_year',
                              'spec',spec,'evidence',r.achievement_payload->'materials'),
           CASE WHEN r.permission_changed THEN ARRAY['request_changes','reject']
                ELSE ARRAY['approve','request_changes','reject'] END
    FROM page pg
    JOIN submissions r ON pg.kind='submission' AND r.id=pg.row_id
    CROSS JOIN LATERAL (SELECT r.achievement_payload->'achievement_spec' AS spec) payload
    UNION ALL
    SELECT pg.kind, pg.row_id,
           jsonb_build_object('target_type',r.target_type,'target_name',pg.target_name,
               'target_version',r.target_version,'patch',r.patch,'evidence',r.evidence),
           CASE WHEN coalesce(a.version,s.version)=r.target_version THEN ARRAY['approve','request_changes','reject']
                ELSE ARRAY['request_changes','reject'] END
    FROM page pg
    JOIN corrections r ON pg.kind='correction' AND r.id=pg.row_id
    LEFT JOIN achievements a ON r.target_type='achievement' AND a.public_id=r.target_public_id
    LEFT JOIN scholars s ON r.target_type='scholar' AND s.public_id=r.target_public_id
    UNION ALL
    SELECT pg.kind, pg.row_id,
           jsonb_build_object('request_type',p.request_type,'reason',p.reason,'contact_verified',NULL,
               'patch',p.applied_patch,'materials',CASE WHEN p.materials_purged_at IS NULL THEN p.materials ELSE '[]'::jsonb END),
           CASE WHEN s.publication_status IN ('merged','rejected') THEN ARRAY['reject'] ELSE ARRAY['approve','reject'] END
    FROM page pg
    JOIN privacy_requests p ON pg.kind='privacy' AND p.id=pg.row_id
    JOIN scholars s ON s.id=p.scholar_id
    UNION ALL
    SELECT pg.kind, pg.row_id,
           jsonb_build_object('reason',d.reason,'materials',d.evidence,'current_holder_name',holder.display_name,
               'binding_id',b.public_id,'binding_version',b.version,'expected_binding_version',d.target_binding_version),
           CASE WHEN b.status='active' AND b.version=d.target_binding_version THEN ARRAY['dismiss','revoke']
                ELSE ARRAY['dismiss'] END
    FROM page pg
    JOIN ownership_disputes d ON pg.kind='dispute' AND d.id=pg.row_id
    JOIN ownership_bindings b ON b.id=d.target_binding_id
    JOIN accounts holder ON holder.id=b.account_id
), items AS (
    SELECT p.id,p.kind,p.status,p.version,p.title,concat_ws(' · ',p.applicant_name,p.target_name) AS subtitle,
           CASE WHEN rights.recused AND NOT p.self_submitted THEN '须由其他管理员审核' ELSE p.summary END AS summary,
           p.applicant_name,p.applicant_username,p.target_id,p.target_type,p.target_name,p.created_at,p.self_submitted,
           CASE p.status WHEN 'verifying' THEN '验证中' WHEN 'needs_supplement' THEN '待补充材料'
                WHEN 'open' THEN '待处理' WHEN 'submitted' THEN '已提交' ELSE '待审核' END AS status_label,
           CASE WHEN p.self_submitted OR rights.recused THEN '{}'::text[] ELSE d.actions END AS allowed_actions,
           CASE WHEN p.self_submitted THEN '本人提交，须由其他管理员审核'
                WHEN rights.recused THEN '涉及本人绑定的门户，须由其他管理员审核' END AS blocked_reason,
           CASE WHEN rights.recused AND NOT p.self_submitted THEN '{}'::jsonb ELSE d.detail END AS detail
    FROM page p
    JOIN page_details d ON d.kind=p.kind AND d.row_id=p.row_id
    CROSS JOIN LATERAL (
        SELECT p.related OR (p.kind IN ('submission','correction','privacy') AND EXISTS (
            SELECT FROM ownership_bindings b JOIN scholars s ON s.id=b.scholar_id
            WHERE b.account_id=$1 AND b.status='active' AND (s.public_id=p.target_id OR
                (p.target_type='achievement' AND EXISTS (
                    SELECT FROM contributions c JOIN achievements a ON a.id=c.achievement_id
                    WHERE c.scholar_id=s.id AND c.status='confirmed' AND a.public_id=p.target_id)))
        )) AS recused
    ) rights
)
SELECT jsonb_build_object('items',coalesce((SELECT jsonb_agg(i ORDER BY created_at DESC,kind,id) FROM items i),'[]'),
       'total',to_jsonb(counts)->$2::text,'offset',$4::bigint,'limit',$5::bigint,'counts',counts)
FROM counts
