"""Versioned JSON Schema for business payloads; not an implementation API."""
from pathlib import Path
import json
R=Path(__file__).resolve().parents[1]; C=R/'docs/dev/design-input/contracts'
def string(n=200):return {'type':'string','minLength':1,'maxLength':n}
def enum(*v):return {'enum':list(v)}
def arr(item,n=100,minimum=0):return {'type':'array','items':item,'minItems':minimum,'maxItems':n}
def obj(props,required=None):return {'type':'object','properties':props,'required':list(props) if required is None else required,'additionalProperties':False}
def ref(n):return {'$ref':'#/$defs/'+n}
def nullable(s):return {'anyOf':[s,{'type':'null'}]}
uid={'type':'string','format':'uuid'}; ver={'type':'integer','minimum':1}; count={'type':'integer','minimum':0}
url={**string(2048),'pattern':'^https://[^\\s]+$'}; year={'type':'integer','minimum':1000,'maximum':9999}
dt={'type':'string','format':'date-time'}; day={'type':'string','format':'date'}
D={}
D['Evidence']= {'oneOf':[obj({'kind':{'const':'public_url'},'url':url,'explanation':string(1000)}),obj({'kind':{'const':'source_record'},'source_record_id':uid,'source_version':ver,'explanation':string(1000)})]}
evidence=arr(ref('Evidence'),5,1)
D['Material']=obj({'kind':enum('institution_page','achievement','other_public'),'url':url,'explanation':string(1000)})
D['ValueChoice']={'oneOf':[obj({'kind':{'const':'source'},'source_record_id':uid,'source_version':ver}),obj({'kind':{'const':'manual'},'value':{'type':['string','number','boolean','array','null']},'evidence':evidence})]}
D['PaperDetails']=obj({'type':{'const':'paper'},'paper_kind':enum('article','conference-paper','preprint'),'doi':nullable(string(255)),'venue':nullable(string(500)),'published_on':nullable(day),'abstract':nullable(string(20000)),'open_access_url':nullable(url)})
D['PatentDetails']=obj({'type':{'const':'patent'},'office':{'type':'string','pattern':'^[A-Z]{2}$'},'application_number':string(64),'publication_numbers':arr(string(64),30,1),'patent_kind':enum('invention','utility_model','design','unknown'),'applied_on':nullable(day),'granted_on':nullable(day),'grant_evidence_url':url,'legal_status':nullable(string(200))})
D['ProjectDetails']=obj({'type':{'const':'project'},'funder':string(300),'approval_number':string(128),'program':nullable(string(300)),'start_on':nullable(day),'end_on':nullable(day),'status':enum('planned','ongoing','completed','terminated','unknown'),'amount':nullable({'type':'number','minimum':0}),'currency':nullable({'type':'string','pattern':'^[A-Z]{3}$'})})
D['AwardDetails']=obj({'type':{'const':'award'},'award_system':string(300),'award_year':year,'category':string(200),'grade':nullable(string(100)),'official_entry_id':string(200),'announcement_url':url})
D['AchievementTypeDetails']={'oneOf':[ref(n+'Details') for n in ['Paper','Patent','Project','Award']]}
D['OrganizationRelation']=obj({'organization_id':nullable(uid),'display_name':string(300),'role':enum('author_affiliation','applicant','rights_owner','host','completion'),'evidence':evidence})
D['PersonInput']=obj({'source_person_key':nullable(string(200)),'name':string(200),'role':enum('author','inventor','principal_investigator','contributor'),'order':nullable(ver),'scholar_id':nullable(uid),'evidence':evidence})
D['AchievementSpec']=obj({'type':enum('paper','patent','project','award'),'title':string(1000),'statistical_year':nullable(year),'date_precision':enum('day','month','year','unknown'),'data_scope':enum('real','simulated'),'type_details':ref('AchievementTypeDetails'),'source_url':url,'source_explanation':string(1000),'people':arr(ref('PersonInput'),5000),'organizations':arr(ref('OrganizationRelation'),500),'topic_ids':arr(uid,20),'keywords':arr(string(100),100)})
D['ScholarSpec']=obj({'name':string(200),'aliases':arr(string(200),50),'biography':{'type':'string','maxLength':2000},'topic_ids':arr(uid,20),'source_author_key':nullable(string(300)),'orcid':nullable({'type':'string','pattern':'^\\d{4}-\\d{4}-\\d{4}-[\\dX]{4}$'}),'evidence':evidence})
D['FieldPatch']=arr(obj({'field_name':string(100),'current_value':{},'proposed_value':{},'evidence':evidence}),30,1)
D['ReviewDecisionPayload']={'oneOf':[
 obj({'decision':{'const':'link'},'target_type':enum('achievement','scholar'),'target_id':uid,'target_version':ver}),
 obj({'decision':{'const':'create'},'target_type':{'const':'achievement'},'achievement_spec':ref('AchievementSpec')}),
 obj({'decision':{'const':'create'},'target_type':{'const':'scholar'},'scholar_spec':ref('ScholarSpec')}),
 obj({'decision':{'const':'retain_separate'},'candidate_ids':arr(uid,100,1),'expected_versions':{'type':'object','additionalProperties':ver,'minProperties':1}}),
 obj({'decision':{'const':'correct'},'target_type':enum('achievement','scholar'),'target_id':uid,'target_version':ver,'patch':ref('FieldPatch')}),
 obj({'decision':enum('quarantine','out_of_scope'),'source_record_ids':arr(uid,1000,1)})]}
D['ReviewCandidate']=obj({'target_type':enum('achievement','scholar'),'target_id':uid,'version':ver,'display_name':string(1000),'matched_fields':arr(string(100),30),'conflicting_fields':arr(string(100),30),'evidence':evidence})
D['ImportIssue']=obj({'code':string(80),'field':nullable(string(100)),'message':string(1000),'severity':enum('warning','error')})
D['ImportPreviewRow']=obj({'locator':string(200),'raw_fields':{'type':'object'},'mapped_fields':nullable(ref('AchievementSpec')),'issues':arr(ref('ImportIssue'),100),'disposition':enum('ready','quarantine','out_of_scope')})
D['InstitutionRankingRow']=obj({'kind':{'const':'institution_ranking'},'organization_id':uid,'name':string(300),'role':enum('author_affiliation','applicant','rights_owner','host','completion'),'count':count,'rank':ver})
D['TopicDistributionRow']=obj({'kind':{'const':'topic_distribution'},'topic_id':nullable(uid),'name':string(200),'system':enum('topic','moe-2022'),'system_version':string(64),'count':count})
D['KeywordTrendRow']=obj({'kind':{'const':'keyword_trend'},'keyword':string(100),'year':year,'count':count,'year_total':count,'keyword_coverage':{'type':'number','minimum':0,'maximum':1}})
D['StatisticsRow']={'oneOf':[ref(n) for n in ['InstitutionRankingRow','TopicDistributionRow','KeywordTrendRow']]}
filters={'year_from':year,'year_to':year,'topic_ids':arr(uid,20),'organization_ids':arr(uid,20),'data_scope':{**enum('real','simulated','mixed'),'default':'real'}}
D['SearchQuery']=obj({**filters,'mode':enum('achievement','scholar'),'q':{'type':'string','maxLength':200,'default':''},'types':arr(enum('paper','patent','project','award'),4),'sort':enum('relevance','time'),'page_size':{'type':'integer','minimum':1,'maximum':50,'default':20},'cursor':string(4096)},[])
D['StatisticsQuery']=obj({**filters,'type':{**enum('paper','patent','project','award'),'default':'paper'},'statistic':enum('institution_ranking','topic_distribution','keyword_trend'),'institution_role':enum('author_affiliation','applicant','rights_owner','host','completion'),'top_n':{'type':'integer','minimum':1,'maximum':50,'default':20},'system':enum('topic','moe-2022'),'system_version':string(64)},['statistic'])
D['GraphQuery']=obj({**filters,'data_version':string(128)},[])
D['TopicSpec']=obj({'system':enum('topic','moe-2022'),'system_version':string(64),'code':string(64),'name':string(200),'parent_id':nullable(uid),'active':{'type':'boolean'}})
D['MappingSpec']=obj({'source_system':string(100),'source_version':string(64),'source_code':string(100),'target_topic_id':uid,'mapping_version':string(64),'evidence_url':url})
D['SourceSpec']=obj({'name':string(200),'kind':enum('api','html','file','manual_public'),'allowed_types':arr(enum('paper','patent','project','award'),4,1),'entrypoints':arr(url,50),'allowed_hosts':arr(string(253),50),'use_basis':string(2000),'credential_ref':nullable(string(200)),'mapping_version':string(64),'schedule':nullable(obj({'cron':string(100),'timezone':{'const':'Asia/Shanghai'}})),'budget':obj({'requests_per_minute':ver,'daily_requests':ver,'timeout_seconds':{'type':'integer','minimum':1,'maximum':120}})})
D['SourceEnvelope']=obj({'source_record_key':string(500),'source_version':string(128),'payload':{'type':'object'},'use_basis':string(2000),'data_scope':enum('real','simulated'),'captured_at':dt,'content_hash':{'type':'string','pattern':'^[a-f0-9]{64}$'}})
D['FieldChoices']={'type':'object','minProperties':1,'maxProperties':100,'additionalProperties':ref('ValueChoice')}
D['SourcePartition']=obj({'source_record_ids':arr(uid,10000,1),'achievement_spec':ref('AchievementSpec')})
D['ContributionPartition']=obj({'source_person_mapping_ids':arr(uid,10000),'contribution_ids':arr(uid,10000),'scholar_spec':ref('ScholarSpec')})
D['PublicSourceReference']=obj({'public_url':url,'source_name':string(200),'captured_at':dt})
D['PublicAchievement']=obj({'id':uid,'type':enum('paper','patent','project','award'),'title':string(1000),'statistical_year':nullable(year),'date_precision':enum('day','month','year','unknown'),'data_scope':enum('real','simulated'),'type_details':ref('AchievementTypeDetails'),'identifiers':{'type':'object','additionalProperties':string(500)},'authors_display':arr(string(200),5000),'confirmed_scholars':arr(obj({'id':uid,'name':string(200),'role':enum('author','inventor','principal_investigator','contributor')}),5000),'organization_relations':arr(obj({'role':enum('author_affiliation','applicant','rights_owner','host','completion'),'id':nullable(uid),'name':string(300)}),500),'classifications':arr(obj({'system':string(100),'version':string(64),'code':string(100),'name':string(200)}),100),'keywords':arr(string(100),100),'source_refs':arr(ref('PublicSourceReference'),1000),'updated_at':dt})
D['PublicScholar']=obj({'id':uid,'name':string(200),'aliases':arr(string(200),50),'biography':{'type':'string','maxLength':2000},'topic_ids':arr(uid,20),'claim_state':enum('unclaimed','claimed'),'public_updated_at':dt})
for n in ['AchievementSpec','PublicAchievement']:
 D[n]['properties']['title']=string(500);D[n]['properties']['keywords']=arr(string(100),50)
D['GovernanceProposal']={'oneOf':[
 obj({'kind':{'const':'identity'},'identifier_kind':enum('doi','orcid','application_number','approval_number','official_entry_id'),'current_value':nullable(string(500)),'proposed_value':string(500),'evidence':evidence}),
 obj({'kind':{'const':'person_relation'},'contribution_id':uid,'expected_version':ver,'action':enum('unlink','link'),'proposed_scholar_id':nullable(uid),'evidence':evidence}),
 obj({'kind':{'const':'organization_relation'},'relation_id':nullable(uid),'organization_id':nullable(uid),'organization_name':string(300),'role':enum('affiliation','applicant','rightsholder','host','implementer','completing_organization'),'action':enum('add','remove','replace'),'evidence':evidence}),
 obj({'kind':{'const':'classification'},'topic_id':uid,'action':enum('add','remove'),'evidence':evidence})]}
D['ReviewDecisionPayload']['oneOf'].append(obj({'decision':{'const':'correct'},'target_type':enum('achievement','scholar'),'target_id':uid,'target_version':ver,'governance_proposal':ref('GovernanceProposal')}))
D['KeywordTrendRow']['properties']['rank']=ver
D['KeywordTrendRow']['required'].append('rank')
D['SearchQuery']['required']=['mode']
D['FieldChoices']['minProperties']=0
# Preserve the established domain role codes, including individual patent owners.
person_roles=enum('author','inventor','individual_applicant','individual_rightsholder','principal_investigator','participant','recipient')
org_roles=enum('affiliation','applicant','rightsholder','host','implementer','completing_organization')
D['PersonInput']['properties']['role']=person_roles
D['OrganizationRelation']['properties']['role']=org_roles
D['InstitutionRankingRow']['properties']['role']=org_roles
D['StatisticsQuery']['properties']['institution_role']=org_roles
D['PublicAchievement']['properties']['organization_relations']['items']['properties']['role']=org_roles
D['PublicAchievement']['properties']['confirmed_scholars']['items']['properties']['role']=person_roles
schema={'$schema':'https://json-schema.org/draft/2020-12/schema','$id':'urn:share:design-input:2.0:payloads','description':'SHARE设计输入。跨字段条件见DI30；类型通过不等于业务已获准。','$defs':D}
(C/'payload-schemas.json').write_text(json.dumps(schema,ensure_ascii=False,indent=2),encoding='utf8')
f=json.loads((C/'fields.json').read_text(encoding='utf8'))
f['governance_proposal'].update(type='object',schema='payload-schemas.json#/$defs/GovernanceProposal')
for field,typ in {'achievement_spec':'AchievementSpec','scholar_spec':'ScholarSpec','decision_payload':'ReviewDecisionPayload','value_choice':'ValueChoice','patch':'FieldPatch','search_query':'SearchQuery','statistics_query':'StatisticsQuery','graph_query':'GraphQuery','topic_spec':'TopicSpec','mapping_spec':'MappingSpec','source_spec':'SourceSpec','field_choices':'FieldChoices'}.items():f[field]['schema']='payload-schemas.json#/$defs/'+typ
for field,typ in {'source_envelopes':'SourceEnvelope','evidence':'Evidence','materials':'Material','source_partitions':'SourcePartition','contribution_partitions':'ContributionPartition'}.items():f[field]['items_schema']='payload-schemas.json#/$defs/'+typ
(C/'fields.json').write_text(json.dumps(f,ensure_ascii=False,indent=2),encoding='utf8')
r=json.loads((C/'responses.json').read_text(encoding='utf8'));r['types']['PublicScholar']=list(D['PublicScholar']['properties']);r['types']['ScholarDetailOrRedirect']=['kind=detail|merged','scholar:PublicScholar|null','replacement_ids','public_message|null']
r['nested_schemas']={n:'payload-schemas.json#/$defs/'+n for n in ['AchievementTypeDetails','ReviewCandidate','ImportPreviewRow','StatisticsRow','PublicAchievement','PublicScholar']}
r['types']['ImportPreview']=['preview_id','source_id','file_sha256','format','mapping_version','sample_rows:ImportPreviewRow[](max20)','invalid_rows','estimated_records|null','expires_at']
r['types']['StatisticsResult']=[x.replace('rows','rows:StatisticsRow[]') if x=='rows' else x for x in r['types']['StatisticsResult']]
r['types']['ReviewCase']=[x.replace('candidates','candidates:ReviewCandidate[]') if x=='candidates' else x for x in r['types']['ReviewCase']]
r['types']['ReviewCase']+=['submitted_by|null','target_type','target_version|null','proposal:GovernanceProposal|null','decision_payload:ReviewDecisionPayload|null']
r['types']['ImportPreview']=[x.replace('invalid_rows','invalid_rows:integer>=0') for x in r['types']['ImportPreview']]
(C/'responses.json').write_text(json.dumps(r,ensure_ascii=False,indent=2),encoding='utf8')
print(f'{len(D)} payload schemas')

