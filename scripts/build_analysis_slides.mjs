/** 从课堂幻灯片JSON生成可编辑幻灯片；业务规则以原报告和完整模型为准。 */
import fs from 'node:fs/promises';
export async function populate(presentation, spec) {
  presentation.slides.keep([]);
  for (const [index, page] of spec.slides.entries()) {
    const slide = presentation.slides.add({width:spec.width,height:spec.height});
    slide.background.fill='#FFFFFF';
    for (const [i,e] of page.elements.entries()) {
      const name=`第${index+1}页-${e.type}-${i}`;
      if(e.type==='text') {
        const sh=slide.shapes.add({name,geometry:'textbox',position:{left:e.x,top:e.y,width:e.w,height:e.h},fill:e.fill??'none',line:{fill:'none',width:0}});
        sh.text=e.text;sh.text.style={typeface:spec.font,fontSize:e.size,bold:e.bold,color:e.color,alignment:e.align,verticalAlignment:'top',autoFit:'none',wrap:'square',insets:0};
      } else if(e.type==='shape') {
        slide.shapes.add({name,geometry:e.geometry,position:{left:e.x,top:e.y,width:e.w,height:e.h},fill:e.fill,line:{fill:e.stroke,width:1.6}});
      } else if(e.type==='line') {
        slide.shapes.add({name,geometry:'connector',kind:'straight',position:{left:Math.min(e.x1,e.x2),top:Math.min(e.y1,e.y2),width:Math.abs(e.x2-e.x1),height:Math.abs(e.y2-e.y1),horizontalFlip:e.x2<e.x1,verticalFlip:e.y2<e.y1},line:{fill:e.color,width:e.width,style:e.dashed?'dashed':'solid'},tail:e.arrow?{type:'arrow',width:'med',length:'med'}:undefined});
      } else if(e.type==='polygon') {
        const xs=e.points.map(p=>p[0]),ys=e.points.map(p=>p[1]);const x=Math.min(...xs),y=Math.min(...ys),w=Math.max(...xs)-x,h=Math.max(...ys)-y;
        slide.shapes.add({name,geometry:'custom',position:{left:x,top:y,width:w,height:h},fill:e.fill,line:{fill:e.stroke,width:1.6},customPaths:[{width:w,height:h,commands:e.points.map((p,j)=>j?{lineTo:{x:p[0]-x,y:p[1]-y}}:{moveTo:{x:p[0]-x,y:p[1]-y}}).concat({close:{}})}]});
      } else if(e.type==='table') {
        const t=slide.tables.add({rows:e.values.length,columns:e.values[0].length,left:e.x,top:e.y,width:e.w,height:e.h,columnWidths:e.widths,values:e.values});
        t.borders.assign({fill:'#C6D0CB',width:0.7,style:'solid'});
        for(let r=0;r<e.values.length;r++)for(let c=0;c<e.values[0].length;c++){
          const cell=t.getCell(r,c);cell.fill=r===0?'#EAF0EC':'#FFFFFF';cell.text.style={typeface:spec.font,fontSize:e.size,bold:r===0,color:'#263B35',verticalAlignment:'middle',autoFit:'none',insets:10};
        }
      }
    }
    slide.speakerNotes.text=page.notes+'\n\n材料依据：\n'+page.sources.map(p=>p).join('\n');
  }
  return presentation;
}

// 命令行导出使用与会话预览相同的JSON和排版函数。
if (typeof process !== 'undefined' && process.argv[1] && import.meta.url === (await import('node:url')).pathToFileURL(process.argv[1]).href) {
  const path = await import('node:path');
  const {createRequire} = await import('node:module');
  const args=process.argv.slice(2);
  const val=(flag,fallback)=>args.includes(flag)?args[args.indexOf(flag)+1]:fallback;
  const root=path.resolve(path.dirname((await import('node:url')).fileURLToPath(import.meta.url)),'..');
  const modules=val('--node-modules',process.env.ARTIFACT_NODE_MODULES);
  const req=createRequire(modules?path.join(modules,'package.json'):import.meta.url);
  const {Presentation,PresentationFile}=await import((await import('node:url')).pathToFileURL(req.resolve('@oai/artifact-tool')).href);
  const input=val('--source',path.join(root,'docs/dev/requirements/3-analysis/06-课堂幻灯片.json'));
  const output=val('--output',path.join(root,'tmp/classroom-ppt-2.2/candidate.pptx'));
  const spec=JSON.parse(await fs.readFile(input,'utf8'));
  if(args.includes('--notes-output')) {
    const notes=[spec.lectureHeader,...spec.slides.map((p,i)=>`## 第${i+1}页　${p.title}\n\n${p.notes}`),spec.lectureAppendix.trim()].join('\n\n')+'\n';
    await fs.writeFile(val('--notes-output'),notes);
  }
  const deck=Presentation.create({slideSize:{width:spec.width,height:spec.height}});
  await populate(deck,spec);
  await fs.mkdir(path.dirname(output),{recursive:true});
  await (await PresentationFile.exportPptx(deck)).save(output);
  console.log(JSON.stringify({输出:output,页数:deck.slides.items.length}));
}
