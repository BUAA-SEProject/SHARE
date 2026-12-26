from pathlib import Path
import json,math
import fitz
from PIL import Image,ImageDraw,ImageFont
R=Path(__file__).resolve().parents[2];Q=R/'tmp/design-readiness/qa';P=Q/'pages';P.mkdir(parents=True,exist_ok=True)
def load_font(size=14):
 for candidate in [
  Path.home()/'Library/Fonts/msyh.ttc',
  Path('/System/Library/Fonts/STHeiti Medium.ttc'),
  Path('/System/Library/Fonts/PingFang.ttc'),
  Path('C:/Windows/Fonts/msyh.ttc'),
 ]:
  if candidate.exists():
   try:return ImageFont.truetype(str(candidate),size)
   except OSError:continue
 return ImageFont.load_default()
font=load_font(14); records=[];thumbs=[];issues=[]
for i,file in enumerate(sorted(Q.glob('*.pdf'))):
 d=fitz.open(file);texts=[]
 for j,page in enumerate(d):
  pix=page.get_pixmap(matrix=fitz.Matrix(1.2,1.2));p=P/f'{i:02}-{j+1:02}.png';pix.save(p)
  text=page.get_text();texts.append(text)
  for b in page.get_text('blocks'):
   if b[0]<-1 or b[1]<-1 or b[2]>page.rect.width+1 or b[3]>page.rect.height+1:issues.append({'file':file.name,'page':j+1,'issue':'text_outside_page'})
  if len(text.strip())<15:issues.append({'file':file.name,'page':j+1,'issue':'near_empty'})
  im=Image.open(p).convert('RGB');im.thumbnail((265,375));tile=Image.new('RGB',(285,410),'#dfe5e0');tile.paste(im,((285-im.width)//2,22));dr=ImageDraw.Draw(tile);dr.text((6,2),f'{i:02} {file.stem[:15]} / {j+1}',fill='black',font=font);thumbs.append(tile)
 records.append({'file':file.name,'pages':len(d),'text_characters':sum(map(len,texts)),'page_prefix':f'{i:02}'})
 (Q/(file.stem+'.txt')).write_text('\n'.join(texts),encoding='utf8')
for k in range(0,len(thumbs),20):
 group=thumbs[k:k+20];sheet=Image.new('RGB',(285*5,410*math.ceil(len(group)/5)),'white')
 for n,t in enumerate(group):sheet.paste(t,((n%5)*285,(n//5)*410))
 sheet.save(Q/f'contact-{k//20+1}.png')
out={'documents':records,'total_pages':sum(x['pages'] for x in records),'bounds_issues':issues,'render_method':'Microsoft Word PDF export; PyMuPDF pages; visual review recorded separately'}
(Q/'render-checks.json').write_text(json.dumps(out,ensure_ascii=False,indent=2),encoding='utf8')
print(json.dumps(out,ensure_ascii=False,indent=2))
