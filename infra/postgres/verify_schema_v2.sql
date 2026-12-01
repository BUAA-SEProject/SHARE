-- Schema v2 约束验证脚本（在测试库执行后回滚，不留脏数据）
BEGIN;

-- 1. 创建账号（管理员 A、管理员 B、普通科研人员 U）
INSERT INTO accounts (username, username_lower, display_name, email, email_normalized, password_hash, status, is_admin)
VALUES
  ('admin_a', 'admin_a', '管理员甲', 'admin_a@buaa.edu.cn', 'admin_a@buaa.edu.cn', 'argon2id$stub', 'active', true),
  ('admin_b', 'admin_b', '管理员乙', 'admin_b@buaa.edu.cn', 'admin_b@buaa.edu.cn', 'argon2id$stub', 'active', true),
  ('scholar_u', 'scholar_u', '科研人员丙', 'scholar_u@buaa.edu.cn', 'scholar_u@buaa.edu.cn', 'argon2id$stub', 'active', false);

-- 2. 验证：缺申请号专利作为待关联来源（achievement_id IS NULL）可合法入库（DI08），且 manual_public 允许无采集入口（DI12）
INSERT INTO data_sources (source_code, name, acquisition_method, allowed_types, entrypoints, allowed_hosts, use_basis, mapping_version)
VALUES
  ('nhri_patents', '南京水科院专利线索', 'html', ARRAY['patent'], ARRAY['https://hlha.nhri.cn/list'], ARRAY['hlha.nhri.cn'], '公开科研成果目录', 'topic-v1'),
  ('manual_public_default', '人工核实公开补录', 'manual_public', ARRAY['paper','patent','project','award'], ARRAY[]::text[], ARRAY[]::text[], '管理员核验公开链接', 'topic-v1');

INSERT INTO source_records (source_id, source_record_key, content_version, payload_hash, raw_object_key, use_basis, data_scope, rule_version, quality_status, quarantine_reason, achievement_id, fetched_at)
VALUES (
  (SELECT id FROM data_sources WHERE source_code = 'nhri_patents'),
  'nhri:row-001',
  1,
  repeat('a', 64),
  'raw/nhri/001.json',
  '公开科研成果目录',
  'real',
  'sp01-v2.2',
  'pending_link',
  'MISSING_APPLICATION_NUMBER',
  NULL,
  now()
);

-- 3. 验证：同来源同键新内容版本可共存（DI08）
INSERT INTO source_records (source_id, source_record_key, content_version, payload_hash, raw_object_key, use_basis, data_scope, rule_version, quality_status, achievement_id, fetched_at)
VALUES (
  (SELECT id FROM data_sources WHERE source_code = 'nhri_patents'),
  'nhri:row-001',
  2,
  repeat('b', 64),
  'raw/nhri/001-v2.json',
  '公开科研成果目录',
  'real',
  'sp01-v2.2',
  'pending_link',
  NULL,
  now()
);

-- 4. 验证：未消歧原始署名（scholar_id IS NULL, status='unresolved'）可合法入库（DI30）
INSERT INTO achievements (type, title, normalized_title, statistical_year, date_precision, data_scope, publication_status)
VALUES ('paper', 'Graph Systems', 'graph systems', 2025, 'year', 'real', 'published');

INSERT INTO contributions (achievement_id, scholar_id, raw_name, role_code, author_order, status)
VALUES ((SELECT id FROM achievements LIMIT 1), NULL, '张伟', 'author', 1, 'unresolved');

-- 5. 验证：批次回执 (task_id, batch_seq) 唯一约束（ADR02）
INSERT INTO collection_tasks (source_id, data_scope, mapping_version, created_by)
VALUES ((SELECT id FROM data_sources WHERE source_code = 'nhri_patents'), 'real', 'topic-v1', (SELECT id FROM accounts WHERE username = 'admin_a'));

INSERT INTO collection_batch_receipts (task_id, batch_seq, execution_version, processed_count, new_count, updated_count, duplicate_count, quarantined_count)
VALUES ((SELECT id FROM collection_tasks LIMIT 1), 1, 1, 10, 6, 1, 2, 1);

DO $$
BEGIN
  BEGIN
    INSERT INTO collection_batch_receipts (task_id, batch_seq, execution_version, processed_count, new_count, updated_count, duplicate_count, quarantined_count)
    VALUES ((SELECT id FROM collection_tasks LIMIT 1), 1, 1, 10, 6, 1, 2, 1);
    RAISE EXCEPTION 'Expected duplicate batch_seq violation';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

-- 6. 验证：认领首次申请无 reason、email 渠道统一、自审拒绝、单活绑定唯一索引（BR02 / AC17）
INSERT INTO scholars (name, normalized_name, publication_status)
VALUES ('李明', '李明', 'published');

-- 7. 验证：ETL 自动建复核案（submitter=NULL, reviewer=NULL）与访客匿名隐私异议（requester=NULL, reviewer=NULL）均合法
INSERT INTO review_cases (case_type, severity, status, quarantine_reason)
VALUES ('identity_unknown', 'S2', 'open', 'MISSING_APPLICATION_NUMBER');

INSERT INTO privacy_requests (scholar_id, requester_account_id, request_type, contact_email, control_channel, materials, withdraw_token_hash, reason)
VALUES ((SELECT id FROM scholars LIMIT 1), NULL, 'hide_portal', 'visitor@buaa.edu.cn', 'email', '[{"url":"https://buaa.edu.cn/p"}]'::jsonb, repeat('c', 64), '不愿公开个人门户');

DO $$
DECLARE
  v_scholar bigint := (SELECT id FROM scholars LIMIT 1);
  v_admin_a bigint := (SELECT id FROM accounts WHERE username = 'admin_a');
  v_admin_b bigint := (SELECT id FROM accounts WHERE username = 'admin_b');
  v_user bigint := (SELECT id FROM accounts WHERE username = 'scholar_u');
  v_claim1 bigint;
  v_claim2 bigint;
BEGIN
  -- 自审必须被 CHECK 拦截
  BEGIN
    INSERT INTO claim_applications (scholar_id, applicant_account_id, claim_status, control_status, control_channel, materials, reason, reviewer_account_id, reviewed_at)
    VALUES (v_scholar, v_admin_a, 'approved', 'verified', 'email', '[{"url":"https://buaa.edu.cn/a"}]'::jsonb, NULL, v_admin_a, now());
    RAISE EXCEPTION 'Expected self-review check violation';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  -- 隐私异议本人自审必须被拦截
  BEGIN
    INSERT INTO privacy_requests (scholar_id, requester_account_id, request_type, contact_email, control_channel, materials, reason, status, decision, reviewer_account_id, decided_at)
    VALUES (v_scholar, v_admin_a, 'hide_portal', 'admin_a@buaa.edu.cn', 'email', '[{"url":"https://buaa.edu.cn/a"}]'::jsonb, '自审反例', 'approved', 'approve', v_admin_a, now());
    RAISE EXCEPTION 'Expected privacy self-review check violation';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  -- 正常插入两份已批准申请（首单 reason 可为 NULL），测试 active 绑定唯一索引
  INSERT INTO claim_applications (scholar_id, applicant_account_id, claim_status, control_status, control_channel, materials, reason, reviewer_account_id, reviewed_at)
  VALUES (v_scholar, v_user, 'approved', 'verified', 'email', '[{"url":"https://buaa.edu.cn/u"}]'::jsonb, NULL, v_admin_a, now())
  RETURNING id INTO v_claim1;

  INSERT INTO claim_applications (scholar_id, applicant_account_id, claim_status, control_status, control_channel, materials, reason, reviewer_account_id, reviewed_at)
  VALUES (v_scholar, v_admin_b, 'approved', 'verified', 'email', '[{"url":"https://buaa.edu.cn/b"}]'::jsonb, NULL, v_admin_a, now())
  RETURNING id INTO v_claim2;

  INSERT INTO ownership_bindings (scholar_id, account_id, approved_claim_id, status)
  VALUES (v_scholar, v_user, v_claim1, 'active');

  BEGIN
    INSERT INTO ownership_bindings (scholar_id, account_id, approved_claim_id, status)
    VALUES (v_scholar, v_admin_b, v_claim2, 'active');
    RAISE EXCEPTION 'Expected unique active binding violation';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

ROLLBACK;
