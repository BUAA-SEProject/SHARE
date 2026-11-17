"""Generate a checked business-operation index, state tables and acceptance cases."""
from pathlib import Path
import json,re
R=Path(__file__).resolve().parents[1];D=R/'docs/dev/design-input';C=D/'contracts';C.mkdir(parents=True,exist_ok=True)
def save(n,x):(C/n).write_text(json.dumps(x,ensure_ascii=False,indent=2),encoding='utf-8')
ops=[]
def op(id,fr,uc,role,inputs,result,rules,success,errors='422 invalid_input; 409 version_or_state_conflict',mutates=True):
 ops.append(dict(id=id,requirements=fr.split(),use_cases=uc.split(),actor=role,input_fields=inputs.split(),output=result,rules=rules.split(),success=success,exceptions=errors,mutates=mutates))
op('register','FR01','UC01','visitor','username password email display_name','AccountPending','DI02','创建pending并发送激活邮件；用户名邮箱暂留24小时','409 duplicate; 422 invalid; 429 rate; 503 smtp_unavailable')
op('activate_account','FR01','UC01','token_holder','activation_token','AccountActive','DI02','一次消费令牌，账号active','410 expired; 409 used; 422 invalid')
op('resend_activation','FR01','UC01','visitor','email','Acknowledgement','DI02','满足限速后替换激活令牌并发送邮件；不暴露账号是否存在','429 rate; 503 smtp_unavailable')
op('login','FR01','UC01','visitor','username password','SessionView','DI02','建立会话并限制最多5个会话','401 invalid_credentials; 403 pending_or_disabled; 429 locked')
op('get_session','FR01','UC01','authenticated','','SessionView','DI02 DI04','返回当前账号、角色、到期时间及有效绑定摘要','401 expired_or_disabled',False)
op('logout','FR01','UC01','authenticated','','Acknowledgement','DI02','撤销当前会话','401 invalid_session')
op('change_password','FR01','UC01','self','old_password new_password','Acknowledgement','DI02 DI03','修改密码并撤销全部会话','401 wrong_password; 422 invalid')
op('request_password_reset','FR01','UC01','visitor','email','Acknowledgement','DI03','统一应答，给符合条件账号发送15分钟令牌','429 rate; 503 smtp_unavailable')
op('confirm_password_reset','FR01','UC01','token_holder','reset_token new_password','Acknowledgement','DI03','一次消费并撤销全部会话','410 expired; 409 used; 403 disabled')
op('set_account_status','FR01 FR15','UC01 UC12','admin','account_id expected_version status reason','AccountView','DI01 DI03','禁用/恢复账号，禁用撤销会话，保留公开门户','403 self_or_last_admin; 409 version')
op('set_admin_role','FR01 FR15','UC01 UC12','deployment_operator','account_id expected_version administrator operator_id reason','AccountView','DI01','受限维护命令授予或收回角色并留审计','403 last_admin; 409 version')
op('list_sources','FR02','UC02','admin','page_size cursor','SourcePage','DI07 DI09','返回来源条件和最近执行情况','422 invalid; 400 invalid_cursor',False)
op('save_source','FR02 FR14','UC02','admin','source_id source_spec expected_version reason','DataSource','DI07 DI09','source_id为空且版本0为创建；有ID且版本>=1为更新；密钥只存引用')
op('set_source_status','FR02 FR14','UC02','admin','source_id expected_version source_status reason','DataSource','DI07 DI09','禁用时停止当前任务；启用须准入条件满足')
op('preview_import','FR02 FR03','UC02','admin','source_id file_ref mapping_version data_scope','ImportPreview','DI09','验证文件并预览最多20条，不写公开成果','413 oversized; 422 unsupported_or_invalid; 403 unauthorized')
op('create_collection_task','FR02 FR14','UC02','admin','source_id scope batch_size data_scope preview_id mapping_version','CollectionTask','DI09','文件任务须有未过期预览并校验文件哈希/来源/映射；API任务无preview_id；创建待执行任务','409 active_source_task_or_preview_changed; 422 disabled_source; 410 preview_expired; 503 missing_configuration')
op('get_collection_task','FR02 FR14','UC02','admin','task_id','CollectionTask','DI09','返回状态、四类计数、进度和错误','404 missing',False)
op('stop_collection_task','FR02 FR14','UC02','admin','task_id expected_version reason','CollectionTask','DI09','待执行/运行中/重试转已停止，撤销执行版本')
op('resume_collection_task','FR02 FR14','UC02','admin','task_id expected_version','CollectionTask','DI09','仅失败/已停止可恢复，新任务引用父任务和最后进度')
op('process_batch','FR03 FR04 FR14','UC02','source_worker','task_id execution_version source_envelopes cursor','BatchResult','DI08 DI09 DI13','原子提交规范数据、来源、计数、进度和发布待办','409 stopped_or_stale_execution; 503 storage_failure')
op('list_review_cases','FR03 FR04 FR16','UC03','admin','case_type page_size cursor','ReviewCasePage','DI15','按严重度、创建时间、ID列待复核项','422 invalid',False)
op('resolve_review_case','FR03 FR04 FR16','UC03','admin','case_id expected_version decision decision_payload evidence reason','ReviewCase','DI13 DI15','按schema校验分支载荷，核对发布条件，保存选择及依据，必要时建立学者或成果')
op('create_scholar','FR04 FR08','UC03 UC06','admin_or_source_worker','scholar_spec evidence','Scholar','DI10','按强来源标识或管理员确认建立候选，满足公开条件才发布')
op('link_contributor','FR04 FR08 FR16','UC03','admin','contribution_id scholar_id expected_version evidence reason','Contribution','DI10 DI13','确认来源人员与学者关系并更新门户/网络')
op('save_topic','FR05','UC03','admin','topic_spec expected_version reason','Topic','DI15','校验体系版本和无环父关系后保存')
op('save_classification_mapping','FR05','UC03','admin','mapping_spec expected_version reason','Mapping','DI15','保存draft；批准后供新数据使用，旧记录分类不变')
op('approve_classification_mapping','FR05','UC03','admin','mapping_id expected_version reason','Mapping','DI15','draft转approved，旧版可retired；不自动重写存量')
op('reclassify_records','FR05 FR14','UC03','admin','mapping_id achievement_ids reason','ReclassificationTask','DI15','后台重分类非人工冻结项，完成后切换公开版本')
op('search_achievements','FR06','UC04','public','search_query','AchievementSearchResult','DI20 DI21','先过滤后按SPEC排序，精确total和10分钟快照','422 invalid; 400 bad_cursor; 409 query_changed; 410 expired_or_revoked',False)
op('search_scholars','FR06 FR08','UC04','public','search_query','ScholarSearchResult','DI20 DI21','不同学者ID分行，代表成果为最新2项','422 invalid; 400 bad_cursor; 409 query_changed; 410 expired_or_revoked',False)
op('get_achievement','FR07','UC05','public','achievement_id data_scope','AchievementDetailOrRedirect','DI11 DI20','返回公开详情或合并拆分说明','404 hidden_or_missing',False)
op('get_scholar','FR08','UC06','public','scholar_id data_scope','ScholarDetailOrRedirect','DI10 DI20','返回公开门户及四类成果入口','404 hidden_or_missing',False)
op('list_scholar_achievements','FR08','UC06','public','scholar_id search_query','AchievementSearchResult','DI20 DI21','仅已确认关联且已发布成果；沿用查询范围','404 hidden; 400 bad_cursor; 409 query_changed; 410 expired_or_revoked',False)
op('edit_portal','FR11','UC09','active_owner','scholar_id expected_version biography display_topic_ids ordered_achievement_ids','Scholar','DI12','仅修改本人展示信息，不改全局成果归属')
op('create_claim','FR09','UC07','authenticated','scholar_id control_channel materials email','ClaimApplication','DI18','创建已提交/unverified，两个版本均为1','409 bound_or_existing_pending; 422 missing_materials')
op('get_claim','FR09 FR10','UC07 UC08','self_or_reviewer','claim_id','ClaimApplication','DI18','返回双状态、两个版本、有效期、材料和下一步','404 private_or_missing',False)
op('list_claims','FR09 FR10','UC07 UC08','self_or_admin','claim_status page_size cursor','ClaimPage','DI18','本人全部申请，管理员待办排除自审项','403 invalid_scope',False)
op('request_email_challenge','FR09','UC07','claim_owner','claim_id email evidence_version','ChallengeView','DI18','校验机构域名，创建5分钟验证码挑战','422 domain_not_allowed; 429 rate; 503 smtp_unavailable')
op('verify_email_challenge','FR09','UC07','claim_owner','claim_id challenge_id code evidence_version','ClaimApplication','DI18','一次消费，写7天证明；材料齐全则待审核','410 expired; 422 wrong_code; 409 stale_or_used')
op('start_orcid','FR09','UC07','claim_owner','claim_id evidence_version','AuthorizationRedirect','DI18','建立10分钟state并跳转授权','409 terminal; 503 channel_unavailable')
op('complete_orcid','FR09','UC07','same_logged_in_account','state code','ClaimApplication','DI18','抢占state、事务外换码、重检版本后保存控制证明','401 logged_out; 403 account_mismatch; 410 expired; 409 used_or_stale; 503 upstream')
op('record_manual_proof','FR09 FR10','UC07 UC08','non_applicant_admin','claim_id evidence_version contact_method public_source_url checked_at note','ClaimApplication','DI18','服务端记录核实人，材料完整则进入待审核')
op('supplement_claim','FR09','UC07','claim_owner','claim_id expected_version control_channel materials email','ClaimApplication','DI18','材料变化时两个版本各加1，旧证明失效并回验证中')
op('withdraw_claim','FR09','UC07','claim_owner','claim_id expected_version','ClaimApplication','DI18','未决申请转已撤回，迟到操作拒绝')
op('decide_claim','FR10 FR15','UC08 UC12','non_applicant_admin','claim_id expected_version decision reason','ClaimApplication','DI18 DI19','批准需有效证明及唯一门户绑定；其他决定有理由','403 self_review; 409 proof_or_version_or_ownership_conflict')
op('create_ownership_dispute','FR16','UC03','authenticated','scholar_id expected_binding_version materials reason','OwnershipDispute','DI14 DI18','创建open争议，旧绑定暂有效')
op('withdraw_ownership_dispute','FR16','UC03','dispute_owner','dispute_id expected_version','OwnershipDispute','DI18','open转withdrawn，不改变绑定')
op('decide_ownership_dispute','FR16 FR15','UC03 UC12','uninvolved_admin','dispute_id expected_binding_version decision reason','OwnershipDispute','DI14 DI18','dismiss或revoke；撤销收回权限而不转移','403 involved; 409 stale_binding')
op('save_submission','FR11','UC09','active_owner','scholar_id submission_id expected_version achievement_spec materials','Submission','DI12','创建或编辑draft/needs_changes，不发布')
op('submit_submission','FR11','UC09','submission_owner','submission_id expected_version','Submission','DI12','校验材料，进入submitted并冻结内容')
op('withdraw_submission','FR11','UC09','submission_owner','submission_id expected_version','Submission','DI12','未决单转withdrawn')
op('decide_submission','FR11 FR15','UC09 UC12','non_submitter_admin','submission_id expected_version decision reason','Submission','DI11 DI12','approve发布或关联成果，reject终结，request_changes待补正')
op('save_correction','FR11 FR16','UC09 UC03','active_owner','correction_id expected_version target_id target_version patch materials','Correction','DI12 DI13','建立/编辑草稿，明确目标和字段修改')
op('submit_correction','FR11 FR16','UC09 UC03','correction_owner','correction_id expected_version','Correction','DI12','进入submitted，冻结目标版本和证据')
op('withdraw_correction','FR11 FR16','UC09 UC03','correction_owner','correction_id expected_version','Correction','DI12','未决单转withdrawn')
op('decide_correction','FR11 FR16 FR15','UC09 UC03 UC12','non_submitter_admin','correction_id expected_version target_version decision reason','Correction','DI12 DI13','重检目标版本后应用字段级决定，保存ChangeRecord')
op('get_submission_or_correction','FR11 FR16','UC09 UC03','self_or_reviewer','record_type record_id','SubmissionOrCorrection','DI12','读取材料、状态、原因和版本','404 private_or_missing',False)
op('list_submissions_and_corrections','FR11 FR16','UC09 UC03','self_or_admin','record_type status page_size cursor','SubmissionPage','DI12','本人记录或管理员待办','403 invalid_scope',False)
op('set_publication','FR07 FR08 FR16','UC03','admin','target_type target_id expected_version published reason','PublicationResult','DI10 DI11 DI21','隐藏立即提高公开可见版本，恢复重新发布')
op('merge_achievements','FR04 FR16','UC03','admin','survivor_id absorbed_ids expected_versions field_choices reason','MergeResult','DI13 DI14','类型及范围一致，原子迁移来源关系，旧ID返回更正说明')
op('split_achievement','FR04 FR16','UC03','admin','achievement_id expected_version source_partitions field_choices reason','SplitResult','DI14','完整不重叠分组生成新成果，旧ID变split')
op('merge_scholars','FR04 FR08 FR16','UC03','uninvolved_admin','survivor_id absorbed_ids expected_versions field_choices reason','MergeResult','DI14','被吸收者无active绑定且无未决认领/争议；按明确字段选择合并')
op('split_scholar','FR04 FR08 FR16','UC03','uninvolved_admin','scholar_id expected_version contribution_partitions retained_partition reason','SplitResult','DI14','旧ID保留绑定，新ID全部未认领')
op('clear_manual_override','FR16','UC03','admin','target_id field_name expected_version source_record_version reason','Achievement','DI13','明确选用来源版本后解除该字段人工冻结')
op('get_statistics','FR12','UC10','public','statistics_query','StatisticsResult','DI21 DI22','返回计数、排名、缺失量、覆盖率、版本和截止日期','422 invalid; 503 view_rebuilding',False)
op('get_collaboration_graph','FR12 FR13','UC10 UC11','public','graph_query','GraphResult','DI21 DI23','完整图计数，确定性选择最多200展示节点','422 range_too_large; 503 view_rebuilding',False)
op('get_shortest_path','FR13','UC11','public','source_scholar_id target_scholar_id graph_query','PathResult','DI21 DI23','完整过滤子图上BFS；过长路径返回完整列表','422 range_too_large_or_endpoint_outside; 503 view_rebuilding',False)
op('get_edge_evidence','FR13','UC11','public','source_scholar_id target_scholar_id data_version public_visibility_version page_size cursor','AchievementPage','DI21 DI23','返回构成边权的去重论文','410 version_revoked; 422 invalid',False)
op('list_notifications','FR09 FR10 FR11 FR15 FR16','UC07 UC08 UC09 UC12 UC03','self','unread_only page_size cursor','NotificationPage','DI19','返回本人站内通知与未读数','401 logged_out',False)
op('read_notification','FR15','UC12','self','notification_id','Notification','DI19','首次写read_at，重复标读不增副作用','404 private_or_missing')
op('retry_dead_letter','FR15','UC12','admin','delivery_attempt_id reason','DeliveryAttempt','DI19','重发该事件该收件人的死信，不重复业务操作或其他收件人投递')
op('query_audit','FR15','UC12','admin','actor_id target_id action time_from time_to page_size cursor','AuditPage','DI19','只读分页返回最小化审计内容','422 date_range; 403 unauthorized',False)
op('list_topics','FR05 FR06','UC03 UC04','public','system system_version','TopicPage','DI15 DI20','返回指定体系生效的分类树及未分类选项','422 unknown_system',False)
op('search_organizations','FR06 FR12','UC04 UC10','public','q page_size cursor','OrganizationPage','DI20 DI22','公开机构名称检索，仅返回已确认字典项','422 invalid',False)
op('get_capabilities','FR01 FR09','UC01 UC07','public','','Capabilities','DI24','返回注册/邮箱认领/ORCID/人工渠道是否开放，不返回配置或凭据','503 core_dependency',False)
op('list_accounts','FR01 FR15','UC01 UC12','admin','q status page_size cursor','AccountPage','DI01 DI04','查询用户名/显示名及状态，不返回凭据摘要','403 unauthorized',False)
op('list_collection_tasks','FR02 FR14','UC02','admin','source_id task_status page_size cursor','CollectionTaskPage','DI09','按创建时间降序、ID升序查询任务','422 invalid',False)
op('get_review_case','FR03 FR04 FR16','UC03','admin','case_id','ReviewCase','DI15','读取当前及历史依据和候选对象','404 missing',False)
op('list_mappings','FR05','UC03','admin','system mapping_status page_size cursor','MappingPage','DI15','返回映射版本、状态和依据','422 invalid',False)
op('get_reclassification_task','FR05 FR14','UC03','admin','task_id','ReclassificationTask','DI15','读取进度、人工冻结跳过项和错误','404 missing',False)
op('list_disputes','FR16','UC03','self_or_admin','status page_size cursor','DisputePage','DI18','本人争议或管理员待办，审查人回避双方','403 unauthorized',False)
op('get_dispute','FR16','UC03','self_or_reviewer','dispute_id','OwnershipDispute','DI18','读取争议依据、状态及当前绑定版本','404 private_or_missing',False)
op('list_dead_letters','FR15','UC12','admin','page_size cursor','DeliveryAttemptPage','DI19','列出需重发的邮件事件、失败原因和尝试次数','403 unauthorized',False)
op('upload_import_file','FR02 FR03','UC02','admin','file_bytes declared_format','StoredImportFile','DI09','校验大小和格式，保存私有文件并返回引用/哈希/大小/格式','413 oversized; 422 invalid_format')
op('set_manual_override','FR16','UC03','admin','target_type target_id field_name value_choice evidence expected_version reason','AdminAchievementOrScholar','DI13','显式采用来源版本或人工值；主标识冲突不能绕过复核')
op('reject_candidate','FR03 FR04 FR08 FR16','UC03','admin','target_type target_id expected_version reason','CandidateResult','DI10 DI11','pending_review成果或candidate学者转rejected，保留来源，禁止公开')
op('set_contribution_status','FR04 FR08 FR16','UC03','admin','contribution_id expected_version contribution_status evidence reason','Contribution','DI10 DI13','confirmed/unresolved/rejected明确转换；拒绝时撤除学者关联并重建公开视图')
op('retire_classification_mapping','FR05','UC03','admin','mapping_id expected_version reason','Mapping','DI15','approved转retired，禁止新任务使用，旧数据可追溯')
op('expire_pending_accounts','FR01 FR15','UC01 UC12','maintenance_worker','now','MaintenanceResult','DI02','只清理超过24小时且仍pending无业务关联的账号，释放用户名邮箱，失效全部激活令牌')
optional_by_op={
 'submit_governance_issue':[],
'save_source':['source_id'],'create_collection_task':['preview_id'],'save_submission':['submission_id'],'save_correction':['correction_id'],
'list_claims':['claim_status'],'list_review_cases':['case_type'],'list_accounts':['q','status'],'list_collection_tasks':['source_id','task_status'],
'list_mappings':['system','mapping_status'],'list_disputes':['status'],'query_audit':['actor_id','target_id','action'],
'list_submissions_and_corrections':['status'],'search_organizations':['q'],'list_notifications':['unread_only']}
op('submit_governance_issue','FR04 FR05 FR11 FR16','UC03 UC09','active_owner','target_type target_id target_version governance_proposal materials reason','ReviewCase','DI12 DI13 DI15 DI30','关联本人门户的对象才可提交；记录申请人供审核回避，不立即改变公开内容')
for o in ops:
 if o['id']=='get_review_case':o['actor']='self_or_reviewer';o['success']='提交者只读本人提案、状态和公开决定，内部candidates为空且evidence只含本人材料；无利益冲突管理员读取完整依据；其他人404'
 if o['id']=='set_publication':o['success']='published=false仅published转hidden；published=true允许candidate/pending_review满足DI10/DI11发布条件后转published，或hidden复核后恢复；rejected/merged/split拒绝；可见性变化按DI21处理'
 if o['id']=='save_source':o['success']+='；新建一律disabled，仅显式启用后允许计划及手动采集；更新不改变状态'
 if o['id'] in ['search_achievements','search_scholars','list_scholar_achievements']:
  mode='scholar' if o['id']=='search_scholars' else 'achievement'
  o['success']+=f'；search_query.mode必填且只能为{mode}，不匹配422'
 if o['id']=='set_contribution_status':o['success']='仅将已有人员关联设为unresolved或rejected并清空scholar_id；confirmed须另走link_contributor'
 if o['id']=='get_shortest_path':o['exceptions']='422 RANGE_TOO_LARGE; 422 ENDPOINT_OUTSIDE_SCOPE; 503 VIEW_REBUILDING'
 if o['id']=='save_topic':o['input_fields'].insert(0,'topic_id');optional_by_op['save_topic']=['topic_id']
 if o['id']=='save_classification_mapping':o['input_fields'].insert(0,'mapping_id');optional_by_op['save_classification_mapping']=['mapping_id']
 if o['id'] in ['save_correction','clear_manual_override']:o['input_fields'].insert(0,'target_type')
 if o['id']=='clear_manual_override':o['output']='AdminAchievementOrScholar'
 if o['id']=='record_manual_proof':o['input_fields'].append('expected_version')
for o in ops:
 optional=set(optional_by_op.get(o['id'],[]))|({'page_size','cursor'}&set(o['input_fields']))
 if o['id'] in ['create_claim','supplement_claim']:optional.add('email')
 o['required_inputs']=[n for n in o['input_fields'] if n not in optional]
 o['optional_inputs']=[n for n in o['input_fields'] if n in optional]
 o['conditional_inputs']=[]
 if o['id'] in ['create_claim','supplement_claim']:o['conditional_inputs'].append('email required iff control_channel=email')
 if o['id']=='create_collection_task':o['conditional_inputs'].append('preview_id required iff source acquisition method is file; data_scope is real or simulated, never mixed')
 if o['id'].startswith('save_') and 'expected_version' in o['input_fields']:o['conditional_inputs'].append('create expected_version=0, update expected_version>=1 and explicit object ID')
save('operations.json',{'version':'2.0','input_semantics':'Per-operation required_inputs/optional_inputs/conditional_inputs are authoritative. All fields reject unknown attributes; fields.json supplies type/constraints only.','operations':ops})

state={
'account':{'states':['pending','active','disabled'],'transitions':[['pending','activate','active'],['active','disable','disabled'],['disabled','restore','active']]},
'task':{'states':['待执行','运行中','重试','成功','失败','已停止'],'transitions':[['待执行','start','运行中'],['运行中','temporary_failure','重试'],['重试','retry','运行中'],['运行中','all_pages_committed','成功'],['运行中','terminal_failure','失败'],['重试','budget_exhausted','失败'],['待执行','stop','已停止'],['运行中','stop','已停止'],['重试','stop','已停止']]},
'claim':{'states':['已提交','验证中','待补充','待审核','已通过','已驳回','已撤回'],'transitions':[['已提交','start_verification','验证中'],['验证中','valid_proof_complete_materials','待审核'],['验证中','failure_or_missing','待补充'],['待补充','supplement','验证中'],['待审核','supplement','验证中'],['待审核','expired_or_request_supplement','待补充'],['待审核','approve_all_guards','已通过'],['待审核','reject','已驳回'],['待审核','ownership_conflict','待审核']]+[[s,'withdraw','已撤回'] for s in ['已提交','验证中','待补充','待审核']]},
'submission':{'states':['draft','submitted','needs_changes','approved','rejected','withdrawn'],'transitions':[['draft','submit','submitted'],['needs_changes','submit','submitted'],['submitted','approve','approved'],['submitted','reject','rejected'],['submitted','request_changes','needs_changes']]+[[s,'withdraw','withdrawn'] for s in ['draft','submitted','needs_changes']]},
'achievement':{'states':['pending_review','published','hidden','merged','split','rejected'],'transitions':[['pending_review','approve','published'],['pending_review','reject_candidate','rejected'],['published','hide','hidden'],['hidden','restore','published']]+[[s,'merge','merged'] for s in ['published','hidden']]+[[s,'split','split'] for s in ['published','hidden']]},
'scholar':{'states':['candidate','published','hidden','merged','rejected'],'transitions':[['candidate','confirm_publish','published'],['candidate','reject_candidate','rejected'],['published','hide','hidden'],['hidden','restore','published'],['published','merge','merged'],['hidden','merge','merged']]},
'dispute':{'states':['open','dismissed','revoked','withdrawn'],'transitions':[['open','dismiss','dismissed'],['open','revoke','revoked'],['open','withdraw','withdrawn']]},
'binding':{'states':['active','revoked'],'transitions':[['active','revoke','revoked']]},
'mapping':{'states':['draft','approved','retired'],'transitions':[['draft','approve','approved'],['approved','retire','retired']]},
'delivery':{'states':['pending','sending','sent','dead'],'transitions':[['pending','send','sending'],['sending','success','sent'],['sending','retry_available','pending'],['sending','retry_exhausted','dead'],['dead','manual_retry','pending']]}}
save('states.json',state)
state['claim']['transitions'] += [['已提交','manual_verified_complete','待审核'],['待补充','manual_verified_complete_same_evidence_version','待审核']]
state['account']['maintenance']=[{'from':'pending','event':'older_than_24h_and_no_business_links','result':'removed; username/email released; activation tokens invalidated; audit event retained'}]
save('states.json',state)

field_names=sorted({n for o in ops for n in o['input_fields']})
fields={n:{'type':'string','definition':'See DI rules on its operation'} for n in field_names}
optional={'cursor','file_ref','submission_id','correction_id','email','actor_id','target_id','action','unread_only','claim_status','case_type','page_size','q','task_status','mapping_status'}
for n in optional:
 if n in fields:fields[n]['optionality']='Defined per operation, not globally'
for n in fields:
 if n.endswith('_id') or n in ['survivor_id'] :fields[n].update(format='uuid')
 if n in ['expected_version','evidence_version','target_version','expected_binding_version','execution_version','public_visibility_version']:fields[n].update(type='integer',minimum=1)
 if n.endswith('_ids'):fields[n].update(type='array',items='uuid',max_items=100)
for n in ['administrator','published','unread_only']:fields[n].update(type='boolean')
fields['page_size'].update(type='integer',minimum=1,maximum=50,default=20)
fields['batch_size'].update(type='integer',minimum=1,maximum=1000,default=100)
fields['reason'].update(min_length=1,max_length=1000)
fields['username'].update(pattern='^[A-Za-z][A-Za-z0-9_]{2,31}$',case_insensitive_unique=True)
for n in ['password','new_password']:fields[n].update(min_length=12,max_length=128,secret=True)
for n in ['old_password','activation_token','reset_token','code','state']:fields[n]['secret']=True
fields['email'].update(max_length=254,format='email',condition='required for register/resend/reset and email channel; omitted for other claim channels')
fields['display_name'].update(min_length=1,max_length=80)
fields['biography'].update(max_length=2000)
fields['ordered_achievement_ids'].update(max_items=200)
fields['materials'].update(type='array',min_items=1,max_items=5,items={'kind':'institution_page|achievement|other_public','url':'HTTPS, max2048','explanation':'1..1000 characters'})
fields['data_scope'].update(enum=['real','simulated','mixed'],default='real',condition='write/ingest only real or simulated; mixed is query-only')
fields['control_channel'].update(enum=['email','orcid','manual'])
fields['status'].update(definition='Account target active/disabled; list filter uses the selected record state enum')
fields['source_status'].update(enum=['enabled','disabled','blocked'])
fields['decision'].update(definition='Claim approve/reject/request_supplement; submission/correction approve/reject/request_changes; dispute dismiss/revoke; review link/create/retain_separate/correct/quarantine/out_of_scope')
fields['expected_versions'].update(type='object',definition='map every participating UUID to current integer version; no extra/missing keys')
fields['source_partitions'].update(type='array',min_items=2,definition='Each group has source_record_ids and typed achievement fields; complete nonoverlapping partition of current source mappings')
fields['contribution_partitions'].update(type='array',min_items=2,definition='Each group has source_person_mapping_ids, contribution_ids and scholar fields; complete nonoverlapping partition')
fields['field_choices'].update(type='object',definition='For every conflicting field: source_record_id+source_version or manual value+evidence; no unspecified conflict allowed')
fields['patch'].update(type='array',definition='explicit field_name, current_value, proposed_value and evidence; fields limited by DI12')
fields['source_spec'].update(type='object',definition='DataSource fields in DI06/07; create expected_version=0, update >=1; includes HTTPS allowlist, legal/use basis, secret references, mapping version and schedule')
fields['scholar_spec'].update(type='object',definition='name, source_author_mapping or confirmed ORCID or admin public evidence; display profile fields per DI06')
fields['achievement_spec'].update(type='object',definition='type/title/source plus type-specific identity and publication fields in DI06/12; null allowed only for explicitly optional fields')
fields['topic_spec'].update(type='object',definition='id on update, system, system_version, code, name, parent_id nullable, active; no cyclic parent')
fields['mapping_spec'].update(type='object',definition='source_system/version/code, target_topic_id, evidence_url, mapping_version; create draft, update only draft')
fields['scope'].update(type='object',definition='source-specific query, allowed years or registered document URL/file; no arbitrary domains')
fields['source_envelopes'].update(type='array',max_items=1000,definition='SourceRecord envelopes: stable key, payload, use basis, real/simulated, captured_at, content_hash, source version')
fields['search_query'].update(type='object',definition='mode, q<=200 default empty, types<=4, years1000..current+1, topic_ids/org_ids<=20, scope real/simulated/mixed, sort relevance/time, page_size1..50, cursor optional; DI20')
fields['statistics_query'].update(type='object',definition='one achievement type, optional years/topics/orgs, scope, statistic institution_ranking/topic_distribution/keyword_trend, institution_role per type, top_n1..50 default20')
fields['graph_query'].update(type='object',definition='optional years/topics/orgs<=20, scope; maximum5000 nodes and200000 edges; display200; version optional on initial request')
fields['time_from'].update(format='date-time');fields['time_to'].update(format='date-time')
fields['q'].update(max_length=200,default='')
fields['task_status'].update(enum=state['task']['states'])
fields['mapping_status'].update(enum=state['mapping']['states'])
fields['system'].update(enum=['topic','moe-2022'])
fields['system_version'].update(definition='explicit published dictionary version; topic-v1 or moe-2022-v1 initially')
fields['decision_payload'].update(type='object',schema='payload-schemas.json#/$defs/ReviewDecisionPayload')
fields['value_choice'].update(type='object',schema='payload-schemas.json#/$defs/ValueChoice')
fields['file_bytes'].update(type='binary',max_bytes=20971520,definition='raw multipart file bytes; no caller-provided server path')
fields['declared_format'].update(enum=['jsonl','pdf'])
fields['contribution_status'].update(enum=['unresolved','rejected'],definition='confirmed requires link_contributor with scholar_id; this operation removes/rejects an existing link')
fields['retained_partition'].update(type='integer',minimum=0,definition='zero-based index into contribution_partitions')
fields['target_type'].update(enum=['achievement','scholar'])
fields['record_type'].update(enum=['submission','correction'])
fields['evidence'].update(type='array',min_items=1,max_items=5,definition='public URL or stored source_record_id+version, explanatory text; Evidence schema')
fields['field_name'].update(definition='whitelisted field path from DI12/DI13; scalar value or one explicit relationship item, not an arbitrary object patch')
fields['now'].update(format='date-time',definition='server clock supplied only by maintenance worker; public clients cannot set')
fields['contact_method'].update(enum=['institution_public_email','institution_public_phone','public_institution_confirmation'])
fields['public_source_url'].update(format='https-url',max_length=2048)
fields['checked_at'].update(format='date-time',definition='<=now, within current proof issuance; cannot backdate expiry extension')
fields['note'].update(min_length=1,max_length=1000)
fields['operator_id'].update(definition='authenticated deployment operator identity, never trusted from an ordinary HTTP client')
fields['source_record_version'].update(type='object',definition='source_record_id:uuid and version:integer>=1')
fields['data_version'].update(definition='opaque issued snapshot version string, max128')
fields['mapping_version'].update(max_length=64)
fields['task_status'].update(enum=state['task']['states'])
fields['expected_version'].update(minimum=0,definition='create source/topic/mapping/submission/correction uses0 when no object ID; existing-object mutation requires>=1')
save('fields.json',fields)
response={
'Acknowledgement':['request_id','message'],
'AccountPending':['id','status=pending','activation_expires_at','reservation_expires_at'],
'AccountActive':['id','status=active','username','display_name'],
'AccountView':['id','username','display_name','email(masked except self)','role','status','version','created_at'],
'SessionView':['account:AccountView','session_id','created_at','idle_expires_at','absolute_expires_at','active_bindings:[id,scholar_id,version]'],
'DataSource':['id','name','kind','allowed_types','entrypoints','use_basis','credential_configured:boolean','mapping_version','schedule','budget','status','stale:boolean','version','last_success_at','next_due_at'],
'CollectionTask':['id','source_id','parent_id|null','status','scope','batch_size','data_scope','processed_count','new_count','updated_count','duplicate_count','quarantined_count','cursor(masked admin only)','execution_version','version','error|null','created_at','ended_at|null','publication_progress'],
'ImportPreview':['preview_id','source_id','file_sha256','format','mapping_version','sample_rows(max20)','invalid_rows','estimated_records','expires_at'],
'BatchResult':['task_id','processed_count','new_count','updated_count','duplicate_count','quarantined_count','committed_cursor','saved_at','publication_pending:boolean'],
'Scholar':['id','name','aliases','biography','topic_ids','status','version','source_refs','claim_state','public_updated_at'],
'Contribution':['id','achievement_id','role','source_person_ref','scholar_id|null','order|null','status','evidence_ref','version'],
'Topic':['id','system','system_version','code','name','parent_id|null','active','version'],
'Mapping':['id','source_system','source_version','source_code','target_topic_id','mapping_version','evidence_url','status','version'],
'ReclassificationTask':['id','mapping_id','status','total','processed','skipped_manual','failed','created_at','ended_at|null'],
'ClaimApplication':['id','account_id','scholar_id','claim_status','control_status','version','evidence_version','control_channel','materials(self/reviewer only)','proof_expires_at|null','reason|null','ownership_conflict:boolean','created_at','updated_at'],
'ChallengeView':['challenge_id','expires_at','retry_after_seconds'],
'AuthorizationRedirect':['redirect_url(external registered authorization URL)','expires_at'],
'OwnershipDispute':['id','claimant_id','scholar_id','binding_id','expected_binding_version','materials(self/reviewer only)','status','decision|null','reason|null','version','created_at'],
'Submission':['id','submitter_id','scholar_id','achievement_spec','materials','status','version','result_achievement_id|null','reason|null','created_at','updated_at'],
'Correction':['id','submitter_id','target_type','target_id','target_version','patch','materials','status','version','reason|null','created_at','updated_at'],
'ReviewCase':['id','type','target_id','source_record_version','candidates','evidence','status','decision|null','reason|null','version','created_at','resolved_at|null'],
'Achievement':['id','type','title','statistical_year|null','date_precision','publication_status','data_scope','version','identifiers','type_details','contributions','organization_relations','classifications','keywords','source_refs','updated_at'],
'PublicationResult':['target_id','status','version','public_visibility_version','views_rebuilding:boolean'],
'MergeResult':['survivor_id','absorbed_ids','new_version','change_id','public_visibility_version'],
'SplitResult':['original_id','replacement_ids','change_id','public_visibility_version'],
'StatisticsResult':['statistic','rows','total_achievements','real_count','simulated_count','unknown_year_count','unknown_organization_count','keyword_coverage|null','has_more','filters','data_scope','data_version','public_visibility_version','generated_at','cutoff_at'],
'GraphResult':['nodes:[id,name,degree]','edges:[source_id,target_id,weight]','total_nodes','total_edges','display_truncated','data_version','public_visibility_version','filters','data_scope'],
'PathResult':['found:boolean','ordered_scholar_ids','edges:[source_id,target_id,evidence_total]','hops|null','graph_omitted','display_graph:GraphResult|null','data_version','public_visibility_version'],
'Notification':['id','event_id','recipient_id','summary','target_type','target_id','created_at','read_at|null'],
'DeliveryAttempt':['id','event_id','recipient_id','channel=email','status','attempt_count','last_error_code|null','next_attempt_at|null','created_at'],
'Capabilities':['registration:boolean','claim_email:boolean','claim_orcid:boolean','claim_manual:boolean','maintenance:boolean'],
'AchievementDetailOrRedirect':['kind=detail|merged|split','achievement:PublicAchievement|null','replacement_ids','public_message|null'],
'ScholarDetailOrRedirect':['kind=detail|merged','scholar:Scholar|null','replacement_ids','public_message|null'],
'SubmissionOrCorrection':['record_type=submission|correction','record:Submission|Correction'],
}
response.update({'StoredImportFile':['file_ref','sha256','size_bytes','format','uploaded_by','expires_at'],
'CandidateResult':['target_type','target_id','status=rejected','version','review_case_id|null'],
'MaintenanceResult':['processed_count','removed_count','skipped_count','run_id'],
'AdminAchievementOrScholar':['target_type','achievement:Achievement|null','scholar:Scholar|null','field_decisions'],
'PublicAchievement':['id','type','title','statistical_year|null','date_precision','data_scope','type_details:AchievementTypeDetails','identifiers','authors_display','confirmed_scholars','organization_relations(role,id,name)','classifications(system,version,code,name)','keywords','source_refs(public_url,source_name,captured_at)','updated_at']})
response['AchievementPage']=['items:PublicAchievement[]','next_cursor|null','page_size','total']
for typ,item in {'SourcePage':'DataSource','ReviewCasePage':'ReviewCase','ClaimPage':'ClaimApplication','SubmissionPage':'Submission|Correction','AchievementPage':'PublicAchievement','NotificationPage':'Notification','AuditPage':'AuditEntry','TopicPage':'Topic','OrganizationPage':'Organization','AccountPage':'AccountView','CollectionTaskPage':'CollectionTask','MappingPage':'Mapping','DisputePage':'OwnershipDispute','DeliveryAttemptPage':'DeliveryAttempt'}.items():response[typ]=[f'items:{item}[]','next_cursor|null','page_size','total(count current query at first page)']
for typ,item in [('AchievementSearchResult','AchievementSummary'),('ScholarSearchResult','ScholarSummary')]:response[typ]=[f'results:{item}[]','total','page_size','snapshot_id','expires_at','next_cursor|null','applied_filters','sort_explanation','data_scope','data_version']
response.update({'AuditEntry':['id','actor_id','role','target_type','target_id','action','reason','before_version|null','after_version|null','field_diff(no secrets)','request_id','occurred_at'],
'Organization':['id','name','source_mappings','version'],
'AchievementSummary':['id','type','title','statistical_year|null','authors_display','confirmed_scholar_ids','organization_roles','source_names','data_scope','missing_fields'],
'ScholarSummary':['id','name','source_affiliation_and_years','representative_achievements(max2)','claim_state','portal_url','missing_fields']})
save('responses.json',{'semantics':'Each named response lists required keys; |null means nullable; [] empty permitted; entity fields and nested type-specific content defined in DI06. Secrets excluded. HTTP envelope adds request_id.','types':response})

cases=[]
def case(n,fr,at,operation,given,when,then):cases.append(dict(id=f'AC{n:02}',requirements=fr.split(),original_acceptance=at.split(),operation=operation,given=given,when=when,then=then,status='not_executed'))
case(1,'FR01','AT01','register','无账号，SMTP测试替身可用','合法注册、激活、登录','pending不能登录；有效激活后active；普通用户没有管理权限')
case(2,'FR01 FR15','AT01 AT15','set_account_status','账号有会话及门户绑定','管理员禁用后用旧会话写门户','旧会话拒绝；门户仍公开；恢复须重新登录，不产生第二绑定')
case(3,'FR01','AT01','confirm_password_reset','已有登录会话和一个有效重置令牌','重置后重放令牌并使用旧会话','只第一次改密码；重放拒绝；所有旧会话失效')
case(4,'FR01','AT01','set_admin_role','只剩一个active管理员','执行撤角色或自禁','拒绝且保留管理员；记录管理失败审计')
case(5,'FR02 FR14','AT02 AT14','create_collection_task','OpenAlex未配置Key','创建采集任务','来源disabled，拒绝启动且不给出伪成功')
case(6,'FR02 FR03 FR14','AT02 AT03 AT14','process_batch','10000条输入分成10批，每批1000条，含重复来源','同批重放并注入写入失败','重放不增成果；失败不推进游标；四类计数可核对')
case(7,'FR02 FR14','AT02 AT14','stop_collection_task','旧工作进程正在获取批次','停止后旧进程提交，再请求恢复','拒绝旧执行版本；恢复生成新ID且保留父ID和最后进度')
case(8,'FR03 FR04','AT03 AT04','process_batch','无作者论文、缺申请号专利、合并单元格奖项','执行来源清洗','论文可入库且无虚构学者；专利待关联；奖项人员单位不冒充完成单位')
case(9,'FR04 FR08','AT04 AT08','link_contributor','两位同名学者与一个只有姓名的来源作者','人工确认前后分别检索','确认前不建同名合并/合作边；确认后只关联指定学者')
case(10,'FR05','AT05','approve_classification_mapping','旧记录使用v1，新映射v2已批准','新入库，再手动重分类','新记录用v2；旧记录仍v1直到重分类；人工分类不被覆盖')
case(11,'FR06','AT06','search_achievements','同一查询存在10个结果','两页读取期间普通新增一项成果','原total与顺序不变，无重无漏；新查询可见新增')
case(12,'FR06 FR07 FR12 FR13','AT06 AT07 AT12 AT13','set_publication','有活动搜索/统计/关系快照','下架一篇成果后读取旧游标与边','详情404，旧游标410，旧统计/边不返回；新视图排除该对象')
case(13,'FR06 FR08','AT06 AT08','search_scholars','同名学者、不同机构和3篇代表成果','按机构与年份联合筛选','同一成果须满足联合条件；不同ID分行；返回最新2篇代表成果')
case(14,'FR09','AT09','create_claim','登录账号，门户未绑定','缺关联材料创建；随后合法创建两次','缺材料422无申请；合法创建1份未决，重复新键返回已有申请冲突')
case(15,'FR09','AT09','supplement_claim','当前版本有有效证明和未决申请','更换材料后旧回调到达','两个版本各增1、unverified、旧回调拒绝；简介编辑不改证据版本')
case(16,'FR09 FR10','AT09 AT10','decide_claim','待审核证明到期时刻为T','T前一瞬批准及T时批准分别测试','T前可继续其他守卫；T时证明无效，转待补充；不能停表')
case(17,'FR10 FR15','AT10 AT15','decide_claim','100个有效申请，同一模拟门户，合格管理员','100个不同键并发批准，随后同键重放','1成功99冲突、1绑定、100尝试审计、1批准通知；重放不增副作用')
case(18,'FR09 FR10','AT09 AT10','withdraw_claim','一份待审申请','撤回与批准并发','仅先提交者生效，后到请求409；没有已撤回又新建绑定')
case(19,'FR11','AT11','submit_submission','已绑定用户有补录草稿','提交、修改冻结稿、管理员批准','提交前后均不公开；冻结稿不能改；合格批准后发布并记录来源')
case(20,'FR11 FR16','AT11 AT16','decide_correction','管理员人工改过题名','新来源改变题名并补充未知日期','题名保持人工值并建冲突，独立未知日期可补充；清除人工值须指定来源版本')
case(21,'FR16','AT16','merge_achievements','同类型两项成果、各有来源和作者','按明确保留ID合并','一个成果计数；旧ID给更正说明；原始来源和历史可追溯')
case(22,'FR16','AT16','split_achievement','一个误合并成果有4条来源','遗漏一条分组；然后完整分组','遗漏时拒绝；完整分组创建新ID，旧ID指向全部新ID且不计数')
case(23,'FR04 FR08 FR16','AT04 AT08 AT16','merge_scholars','两个学者都有active绑定','尝试合并；经独立争议撤销被吸收者绑定后再合并','先409；条件齐全后只保留原保留ID绑定，无自动转移权限')
case(24,'FR08 FR16','AT08 AT16','split_scholar','原学者已认领，无未决申请或争议','按完整来源和署名分组拆分','原ID保留绑定；新ID未认领，旧所有者不能编辑新门户')
case(25,'FR16','AT16','decide_ownership_dispute','存在open争议和active绑定','无涉事管理员revoke','旧编辑权立即失效；历史通过仍保留；公开成果保留；发起人需新申请')
case(26,'FR12','AT12','get_statistics','一成果两机构、多领域、未知年份及缺关键词记录','读取排名、领域分布和趋势','机构各计1全站计1；父领域并集去重；未知单列；覆盖率分母包含缺关键词项')
case(27,'FR12','AT12','get_statistics','两机构同分，下一机构低分，top_n=2','取得排名','rank为1,1；第三名rank3但不越过固定2条截断；顺序按ID')
case(28,'FR13','AT13','get_shortest_path','A-B、B-C；另有同长A-D-C，ID B小于D','查询A到C，再过滤去除B-C/D-C','先A-B-C两跳且证据可读；随后found=false；A到A为0跳')
case(29,'FR13','AT13','get_shortest_path','5001节点或200001边；另有250节点长路径','分别查询','超规模422；范围内长路径完整列表，graph_omitted=true，不截断成伪最短')
case(30,'FR15','AT15','retry_dead_letter','批准已提交，SMTP故障','首次及5次重试失败后人工重发','绑定不回滚；站内通知唯一；dead可见；重发不重复批准')
case(31,'FR15','AT15','query_audit','含验证码、密码、令牌的正常测试流程','管理员与普通账号分别查日志','管理员能查动作及版本，普通用户403；秘密和证明正文均不在日志')
case(32,'FR02 FR03','AT02 AT03','preview_import','包含内部地址URL或超大/图片PDF','预览或后台补全','拒绝网络访问内部地址；超限413；图片PDF明确不支持；无任意文件执行')
case(33,'FR06 FR12 FR13','AT06 AT12 AT13','get_statistics','公开对象下架后旧数据投影尚未重建','查询统计和关系网络','503 VIEW_REBUILDING，不返回旧聚合；60秒内新版本恢复，否则告警')
case(34,'FR01 FR10 FR11 FR16','AT01 AT10 AT11 AT16','decide_claim','旧请求已成功，但操作者权限已撤销','重放原幂等键','身份权限检查先执行，401/403，不返回旧敏感数据')
case(35,'FR02 FR14','AT02 AT14','resume_collection_task','运行进程崩溃、游标已过期','重启恢复','旧任务终结，新任务从记录时间前7天或分片开头重拉，重复不新建实体')
case(36,'FR01 FR15','AT01 AT15','get_session','备份后的账号/绑定已被撤销','隔离恢复并准备上线','重放安全撤销审计；不可用则全部会话失效并冻结编辑，不恢复旧权限')
case(37,'FR03 FR04 FR16','AT03 AT04 AT16','resolve_review_case','待复核需要create/link/correct','缺分支载荷后再补齐正确载荷','缺载荷422无变更；正确载荷只处理指定对象，返回确定候选/结果')
case(38,'FR16','AT16','set_manual_override','已有来源题名','管理员写人工值、后续自动更新、再明确解除','人工字段冻结，其他字段照常更新；清除采用明确来源版本')
case(39,'FR15','AT15','retry_dead_letter','同一事件两名接收人，一人已发送一人死信','按死信attempt_id重发','只重新发送失败收件人，站内通知和业务决定不增加')
case(40,'FR02 FR03','AT02 AT03','create_collection_task','文件上传并预览，随后更换文件或映射','无预览/过期/哈希或映射改变分别创建','无预览422，过期410，变更409；正确绑定才创建任务')
case(41,'FR03 FR04 FR08 FR16','AT03 AT04 AT08 AT16','reject_candidate','待复核成果和候选学者','管理员拒绝','状态rejected，公开查询统计不含，原始依据保留')
case(42,'FR09 FR10','AT09 AT10','record_manual_proof','已提交，材料齐全，申请未撤回','管理员直接登记有效人工证明','一次事务进入待审核，version只加1，evidence_version不变，审计一次')
case(43,'FR06 FR08','AT06 AT08','search_scholars','旧学者/门户成果游标','改变查询参数或损坏游标','参数变化409，损坏400，过期410，三种查询规则一致')
case(44,'FR04 FR08 FR16','AT04 AT08 AT16','merge_scholars','两个允许合并学者的姓名/简介不同','未明确字段选择再提供完整选择','未选择拒绝；明确后唯一结果，别名/领域规则可追踪')
case(45,'FR05','AT05','retire_classification_mapping','approved映射','退役后尝试新任务','新任务拒绝使用retired，旧记录保留版本和依据')
case(46,'FR07 FR15','AT07 AT15','get_achievement','成果有私有字段决定和质量备注','公众与管理员分别查看','公众只得到PublicAchievement，管理员可用授权治理入口查内部字段')
case(47,'FR01','AT01','expire_pending_accounts','pending超过24小时，没有业务关联','清理后重新注册同用户名邮箱','清理释放唯一性，旧激活令牌无效，保留最小审计')
case(48,'FR11 FR16','AT11 AT16','save_correction','修改目标与版本必需','缺target_id或错误创建/更新版本','422，不能产生无目标更正或不明确的更新')
case(49,'FR04 FR05 FR11 FR16','AT04 AT05 AT11 AT16','submit_governance_issue','本人被错误关联论文','提出解除本人关联异议，其他管理员核实处理','提交不直接删除关联；本人不可自审；依据不足保留并解释，确认错误后仅撤除指定关联并失效旧公开视图')
case(50,'FR11 FR16','AT11 AT16','submit_governance_issue','现有DOI A被确认录错','提交建议A到B后管理员读取复核单','回读包含原值A、建议B、依据及提交人；批准只改目标字段，审计关联提案')
case(51,'FR12','AT12','get_statistics','两关键词同数，下一词较少','查询年度热词top_n=2','前两项均rank1，下一项rank3且不越过固定2条边界')
case(52,'FR06 FR08','AT06 AT08','search_scholars','同一查询Schema供不同操作使用','省略mode或在学者检索传achievement','均422；正确模式才返回相应结果类型')
case(53,'FR04 FR16','AT04 AT16','merge_achievements','两条重复记录非身份字段无冲突','提供空field_choices合并','允许空对象；存在冲突时缺对应选择422')
case(54,'FR02 FR14','AT02 AT14','save_source','创建Crossref及未配置Key的OpenAlex','创建后自动计划及手动启动','新来源均disabled，启用Crossref后才可采集；OpenAlex缺凭据不能启用')
save('acceptance.json',{'version':'2.0','cases':cases})
save('coverage.json',{'functional':{f'FR{i:02}':{'operations':[o['id'] for o in ops if f'FR{i:02}' in o['requirements']],'cases':[c['id'] for c in cases if f'FR{i:02}' in c['requirements']]} for i in range(1,17)},'use_cases':{f'UC{i:02}':[o['id'] for o in ops if f'UC{i:02}' in o['use_cases']] for i in range(1,13)}})
print(f'{len(ops)} operations, {len(fields)} input fields, {len(cases)} acceptance cases')
