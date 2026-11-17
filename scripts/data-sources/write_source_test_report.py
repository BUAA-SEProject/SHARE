from pathlib import Path
import json
R=Path(__file__).resolve().parents[2];B=R/'docs/dev/evidence/data-source-tests/2026-10-24'
def read(p):return json.loads(p.read_text(encoding='utf-8'))
catalog=[
('crossref','论文','Crossref','https://api.crossref.org/works','立即接入','两页10条、10个不同DOI；9条有作者，缺失作者保留为空。'),
('arxiv','论文','arXiv','https://export.arxiv.org/api/query','立即接入','两页10条、10个不同ID；预印本与正式发表版本分别记录。'),
('europepmc','论文','Europe PMC','https://www.ebi.ac.uk/europepmc/webservices/rest/search','领域补充','两页10条；适合生命科学，提供作者和开放全文链接字段。'),
('openalex','论文与人员关系','OpenAlex','https://api.openalex.org/works','取得免费Key后扩展','首批5条均含作者关联；游标续页401，不能以首批成功宣称连续采集已通过。'),
('dicp_patents','专利','大连化物所微型分析仪器研究组','https://105.dicp.ac.cn/yjcg/zlxx.htm','立即接入小规模样本','59条七列授权记录；包括申请号、发明人、授权日期，2条公告号缺种类代码需补核。范围限本研究组。'),
('google_patents','专利','Google Patents详情','https://patents.google.com/','条件接入','直连超时；使用本机现有代理后2个中美专利详情成功。尚未验证搜索结果分页与批量枚举。'),
('nhri_patents','专利','南京水科院名单','https://hlha.nhri.cn/kygz/kycg/fmzl/art/2021/art_5dd60b6762da4f12800e4ff72ef3588f.html','仅作补充线索','64条记录缺申请号，按SRS保留待关联来源；名单包含U种类记录，不能统一标成发明专利。'),
('nju_projects','项目','南京大学商学院NSFC项目名单','https://nubs.nju.edu.cn/8956/listm.htm','立即接入小规模样本','18条批准号、题名、负责人、类别、立项日期记录。仅代表本院公开名单。'),
('ahpu_projects','项目','安徽工程大学项目名单','https://www.ahpu.edu.cn/glgcxy/2026/0528/c1652a271448/page.htm','立即接入小规模样本','2条NSFC项目记录，含批准号、项目名称、负责人、类别和立项年份。'),
('nsf','项目','美国NSF','https://api.nsf.gov/services/v1/awards.json','国际项目补充','两页10个不同项目ID；这里的award是科研资助项目，归入project。'),
('nih','项目','NIH RePORTER','https://api.reporter.nih.gov/v2/projects/search','国际项目补充','两页10个不同申请ID；项目年度记录需按core_project_num关联，不能直接当成10个独立资助系列。'),
('most_award','获奖','科技部2023国家科技进步奖目录','https://www.most.gov.cn/cxfw/kjjlcx/kjjl2023/202406/t20240624_191174.html','立即接入','108个不同项目编号，具有名称、完成人、完成单位和提名单位。'),
('cie_award','获奖','中国电子学会2025正式授奖名单','https://www.cie.org.cn/list_43/15597.html','立即接入','20页PDF解析169项项目奖，排除18个人奖；分类和等级计数与公告一致。'),
('nobel','获奖','Nobel Prize API','https://api.nobelprize.org/2.1/nobelPrizes','国际获奖补充','两页10条物理奖年度记录；记录与获奖人是一对多关系，不按获奖人数膨胀奖项数。')]
validation=read(B/'validation.json')
entries=[]
for sid,kind,name,url,decision,note in catalog:
 entries.append({'source_id':sid,'kind':kind,'name':name,'url':url,'decision':decision,'observed_source_records':validation['by_source'].get(sid,0),'notes':note,'tested_on':'2026-10-24','test_scope':'small sample / specific public list; not sustained bulk test'})
(B/'source-catalog.json').write_text(json.dumps(entries,ensure_ascii=False,indent=2),encoding='utf-8')
rows='\n'.join(f'| {kind} | [{name}]({url}) | {validation["by_source"].get(sid,0)} | {decision} | {note} |' for sid,kind,name,url,decision,note in catalog)
repos=read(B/'tools/repositories.json');tests={x['package']:x for x in read(B/'tools/client-tests.json')}
purpose={
'J535D165/pyalex':('OpenAlex客户端','已实测0.21，返回3条；仍受API Key与额度限制'),
'sckott/habanero':('Crossref客户端','已实测2.9.2，返回3条；适合论文主采集'),
'lukasschwab/arxiv.py':('arXiv客户端','已实测4.0.1，返回3条；保留客户端限速'),
'danielnsilva/semanticscholar':('Semantic Scholar客户端','仓库已核对，未运行；底层API本次429'),
'scholarly-python-package/scholarly':('Google Scholar网页采集','仓库已核对，未运行；页面和验证机制会影响稳定性'),
'scrapy/scrapy':('通用网页采集框架','适合高校和科研院所列表；本轮用requests与BeautifulSoup完成实际解析'),
'zaytoun/scihub.py':('Sci-Hub全文下载工具','仓库已核对，未执行下载；README明确提示验证码可能阻断'),
'wenyalintw/Google-Patents-Scraper':('Google Patents检索及PDF下载','仓库已核对，未运行；本轮使用自行实现的详情页解析'),
'google/patents-public-data':('BigQuery专利分析示例','仓库已归档；数据集和查询环境需另行配置，未运行云查询'),
'zjnno996/NSFC':('NSFC结题项目采集','仓库存在；API未实测，目标站robots禁止抓取，本轮未执行。未检出许可证'),
'ropensci/patentsview':('R语言PatentsView客户端','仓库已核对，未运行；当前API需Key，本机连接亦未成功')}
toolsrows='\n'.join(f'| [{x["repo"]}]({x["url"]}) | {purpose[x["repo"]][0]} | {x.get("license") or "未识别"} | {(x.get("pushed_at") or "未知")[:10]} | {purpose[x["repo"]][1]} |' for x in repos)
text='''# SHARE 数据源选型与爬取测试

测试日期：2026年10月24日，北京时间。测试由本机脚本实际发出请求，原始响应、请求参数、时间、状态码与解析结果保存在本目录。

## 1 可以采用的数据源

本轮已经为论文、专利、科研项目和获奖四类成果取得真实记录。第一版可以采用Crossref和arXiv采集论文，使用大连化物所的公开专利名单、高校公布的NSFC项目名单，以及科技部和中国电子学会的正式授奖目录。OpenAlex适合补充学者、机构与成果关系，但应先取得免费API Key再测试连续采集。

共整理487条来源级记录：论文35条、专利125条、项目40条、获奖287条。这个数量按来源统计，尚未跨来源去重。其中南京水科院64条专利缺申请号，只进入待关联记录。客户端试运行得到的9条论文单独保存，没有重复加入487条。

| 类别 | 数据源 | 来源记录数 | 选择 | 实测结果及范围 |
| --- | --- | --- | --- | --- |
'''+rows+'''

## 2 失败和受限入口

| 入口 | 本次观察 | 处理 |
| --- | --- | --- |
| DBLP publication API | HTTP 202，返回验证页面，0条有效书目 | 暂不作为可直接使用的API；官方XML快照另行验证。 |
| Semantic Scholar API | HTTP 429 | 本轮停止请求，留作取得适用额度后再测的候选。 |
| NSFC知识管理门户 | robots.txt明确Disallow:/ | 未继续调用网页或项目检索接口。采用高校公开名单作为国内项目入口。 |
| 国家知识产权局检索入口 | HTTP 412 | 未取得有效记录；未绕过验证。 |
| PatentsView API | 直连与现有代理均发生连接错误 | 官方文档同时要求API Key。本次不能归因于Key，因为请求尚未得到HTTP鉴权响应。 |
| 西华大学专利名单 | HTTP 412 | 本次未取得列表，使用其他机构公开名单。 |
| Google Patents直连 | 连接超时；第二次探测在100秒总时限停止 | 使用Windows已经配置的127.0.0.1:7897代理后取得详情，需在运行环境保留可用网络路径。 |

OpenAlex首批成功而续页401，与[官方认证说明](https://help.openalex.org/api/authentication/)和[分页说明](https://help.openalex.org/api/paging/)一致。免费API Key是后续连续分页的接入条件，不需要据本次结果放弃OpenAlex。

## 3 Sci-Hub及全文来源

本轮读取了Sci-Hub首页，返回HTTP 200，页面标题为Sci-Hub。没有下载论文全文，也没有据首页成功认定下载功能可用。

找到了[zaytoun/scihub.py](https://github.com/zaytoun/scihub.py)。工具主要按论文标识或检索结果取得PDF，README提示验证码会阻断检索或下载。本轮GitHub元数据中的最后推送时间是2021-11-25。因此，Sci-Hub和该工具列入全文工具调查，不承担SHARE的结构化成果库主来源。论文题名、作者、机构、领域以及专利、项目、获奖信息仍由上表来源提供。

开放全文入口可以先利用Europe PMC返回的开放全文链接，以及arXiv条目对应的正文入口。需要保存每篇材料的开放状态和使用条件，不能把元数据开放直接理解为任意全文都可重新发布。本轮只验证元数据与链接字段，未做全文下载测试。Unpaywall和CORE作为后续开放全文检索候选，本轮未调用其数据接口。

## 4 现成采集工具

共核对11个仓库的地址、README、许可证字段、归档状态和最近推送时间。下表的“最近推送”仅说明GitHub记录，不保证适配当前网站。仓库信息与README快照在tools目录。

| 工具 | 用途 | GitHub许可证字段 | 最近推送 | 本轮使用建议与验证 |
| --- | --- | --- | --- | --- |
'''+toolsrows+'''

三个客户端曾安装在项目临时虚拟环境中运行，没有修改全局Python环境。临时环境已在本次目录整理后移除；精确版本和依赖见[requirements-tested.txt](tools/requirements-tested.txt)，运行结果见[client-tests.json](tools/client-tests.json)。其余工具完成仓库调查，未将README的能力说明写成运行成功。

## 5 数据质量检查

Crossref、arXiv、Europe PMC、NSF、NIH和Nobel API均完成两页各5条的读取，各来源本次取得10个不同记录ID，相邻两页没有重复。小样本只确认当前请求、结构和翻页可用，尚未测试长时间稳定性、全库完整性与规模上限。Crossref的10条样本中有1条没有作者字段，因此不能仅凭题名和DOI建立学者关系。

中国电子学会PDF的169项项目奖分为自然科学奖24项、技术发明奖30项、科技进步奖115项，按等级分为一等奖40项、二等奖54项、三等奖75项，与[正式公告](https://www.cie.org.cn/list_43/15597.html)一致。另有18项个人奖，单独排除。已渲染检查第1、3页，确认自然科学奖的完成人和单位存在合并单元格；这24项保留原单元格文本，不把人员括号中的单位自动写成项目完成单位。未逐页人工核对全部姓名。

大连化物所页面重新解析后取得59条七列授权专利记录。最初正则没有接受申请号末尾的X校验位，导致部分记录漏选；修正解析后使用缓存原文重新生成结果。两条记录的公告号缺少种类代码，保留缺项待核对。南京水科院64条记录没有申请号，保留为待关联来源，其中U种类公告不能统一当作发明专利。另外发现CN109580514B和CN110147646B分别重复出现，64行仅含62个不同公告号；本次按名单行保留证据，不能将64行当作64项独立成果。

Google Patents第一版解析器寻找inventionTitle字段而未取到题名。检查实际HTML后改用DC.title，并从缓存成功解析中美两个专利详情。原始result.json保留初次解析结果，修正结果以normalized-records.jsonl和validation.json为准。授权公告日期来自公开文本，当前法律状态尚未单独核验。

NIH的申请ID和核心项目编号分别保存，NSF的award按资助项目处理，Nobel的一项年度奖和多名获奖人分别建模。高校名单的发布日期、资助年度、立项日期也分别解释，不能互相替代。

## 6 文件与复现

- [统一结构的来源记录](normalized-records.jsonl)：487条，可供字段映射、清洗和导入开发使用。
- [数据源登记表](source-catalog.json)：来源、用途、数量、决定及限制。
- [检查结果](validation.json)：记录数、来源内唯一ID、PDF分类计数与解析修正。
- [文件校验和](manifest.sha256.json)：核对原始证据和结果文件。
- round1：API及首轮网页请求；round2：直连总时限复测；proxy-check：Google Patents与PatentsView网络复测；round3：高校/院所表格与电子学会PDF。
- tools：11个仓库的README、元数据，以及3个客户端的实际运行记录。

在项目根目录安装[requirements-tested.txt](tools/requirements-tested.txt)中需要的依赖后运行以下脚本。新网络测试应使用新的输出目录，保留既有证据；不要将已有结果目录当作可覆盖缓存。程序不读取项目密钥，不自动注册账号。

```powershell
# 普通API和网页探测，输出目录自行换成本次新目录
python scripts/data-sources/probe_research_sources.py --out docs/dev/evidence/data-source-tests/new-run --sources crossref arxiv europepmc nsf nih

# 使用当前已保存的原始数据重新解析，不发送网络请求
python scripts/data-sources/summarize_source_tests.py

# 已安装客户端的轻量试运行
python scripts/data-sources/test_research_clients.py
```

采集脚本依赖requests、beautifulsoup4，PDF解析使用PyMuPDF，客户端版本见requirements-tested.txt。每来源顺序请求，通常间隔至少1.2秒，arXiv另保留3秒等待。主探测器每来源设置100秒进程上限；遇到鉴权、验证页或限流不持续重试。代码与报告归档在同一个项目中。

## 7 本期接入顺序

先接入Crossref与arXiv，完成论文字段映射和DOI/来源ID去重。使用已取得的院所专利、高校项目和正式授奖名单补齐四类成果功能。随后配置OpenAlex免费API Key，补测连续分页和作者机构关联，再扩大真实数据规模。Google Patents用于少量专利详情补全；全国专利库、全国NSFC项目库及稳定批量全文下载仍需独立接入工作。

原先材料中的“100万条容量目标”继续作为性能测试目标，不能用本次487条来源记录宣称已经实现。测试源的覆盖范围随记录保留，界面中的统计应明确是当前采集范围的结果。
'''
(B/'README.md').write_text(text,encoding='utf-8')
print('report and source catalog written')
