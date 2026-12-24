 // IPTVCraft: the track part of the subtitle panel and the subtitle files. checks/player-patch.cjs puts this into craft-media.js.
 // Loaded files become SubRip text, the one form every browser player here takes.
 window.craftSubtitle=text=>{
  text=String(text).replace(/^\uFEFF/,'').replace(/\r\n?/g,'\n');
  const time=s=>{const ms=Math.max(0,Math.round(s*1000)),n=(v,l=2)=>String(v).padStart(l,'0');return n(Math.floor(ms/36e5))+':'+n(Math.floor(ms/6e4)%60)+':'+n(Math.floor(ms/1000)%60)+','+n(ms%1000,3)};
  const srt=rows=>rows.filter(r=>r[1]>r[0]&&r[2].trim()).map((r,i)=>(i+1)+'\n'+time(r[0])+' --> '+time(r[1])+'\n'+r[2].trim().replace(/\n{2,}/g,'\n')+'\n').join('\n');
  const clock=t=>{const p=t.trim().split(':').map(Number);return p.length===3?p[0]*3600+p[1]*60+p[2]:NaN};
  if(/^Dialogue:/m.test(text)){
   const order=(/\[Events\][^[]*?^Format:(.*)$/mi.exec(text)?.[1]||'Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text').split(',').map(s=>s.trim().toLowerCase());
   const from=order.indexOf('start'),to=order.indexOf('end');
   return srt([...text.matchAll(/^Dialogue:(.*)$/gm)].map(m=>{
    const v=m[1].split(',');
    return [clock(v[from]||''),clock(v[to]||''),v.slice(order.length-1).join(',').replace(/\{[^}]*\}/g,'').replace(/\\N/gi,'\n').replace(/\\h/g,' ')];
   }).sort((a,b)=>a[0]-b[0]));
  }
  let rows=[...text.matchAll(/^\{(\d+)\}\{(\d*)\}(.*)$/gm)];
  if(rows.length){
   let rate=23.976;const first=parseFloat(rows[0][3]);
   if(+rows[0][1]<=1&&+rows[0][2]<=1&&first>=10&&first<=120){rate=first;rows.shift()}
   return srt(rows.map((m,i)=>[m[1]/rate,(m[2]?+m[2]:rows[i+1]?+rows[i+1][1]:+m[1]+rate*4)/rate,m[3].replace(/\{[^}]*\}/g,'').replaceAll('|','\n')]));
  }
  rows=[...text.matchAll(/^(\d+:\d+:\d+[.,]\d+),(\d+:\d+:\d+[.,]\d+)\n(.+)$/gm)];
  return rows.length?srt(rows.map(m=>[clock(m[1].replace(',','.')),clock(m[2].replace(',','.')),m[3].replace(/\[br\]/gi,'\n')])):text;
 };
 const unreadable=name=>'“'+name+'” could not be loaded. Use a text subtitle file: .srt, .vtt, .ass, .ssa or .sub.';
 // Safari may drop a picker that is not part of the page, and it greys out extensions it does not know.
 const picker=el('input','craft-file');let picking=null;
 picker.type='file';picker.tabIndex=-1;picker.setAttribute('aria-hidden','true');
 if(!/iPhone|iPad|iPod|Macintosh/.test(navigator.userAgent))picker.accept='.srt,.vtt,.ass,.ssa,.sub,.txt';
 dialog.append(picker);
 // Leaving the picker must not close the panel.
 picker.addEventListener('cancel',e=>e.stopPropagation());
 picker.onchange=async()=>{
  const p=picking,file=picker.files?.[0];picking=null;
  if(!p||!file)return;
  notice.textContent='Loading '+file.name+'…';
  let ok=false;
  try{
   const own=new File([await file.arrayBuffer()],file.name);
   if(own.size<1e7)ok=await p.adapter?.commands.addExternalSubtitleFile(own);
   if(ok)p.file={own,key:sourceKey(p),on:true,misses:0,tries:0};
  }catch{ok=false}
  notice.textContent=ok?'':unreadable(file.name);
  fillTracks(p,true);
 };
 function sourceKey(p){
  try{return p.owner.channel?.url||p.owner.options?.()?.sources?.[0]?.src||''}catch{return''}
 }
 // A reconnect clears the tracks of the player. The loaded file belongs to the title and returns with it.
 async function keepFile(p){
  const f=p.file;if(!f||p.session||f.busy)return;
  if(!f.key||sourceKey(p)!==f.key){p.file=null;return}
  const track=p.adapter?.state?.()?.subtitleTracks?.find(t=>t.label===f.own.name);
  if(track){f.on=track.selected;f.misses=0;return}
  if(++f.misses<2||f.tries++>20)return;
  f.busy=true;
  try{if(await p.adapter?.commands.addExternalSubtitleFile(f.own)&&!f.on)p.adapter.commands.setSubtitleTrack(-1)}catch{}finally{f.busy=false}
 }
 async function loadFile(p){
  notice.textContent='';
  if(!p.session){picking=p;picker.value='';picker.click();return}
  const session=p.session,api=window.electron;
  try{
   const file=await api.selectEmbeddedMpvSubtitleFile();
   if(!file||p.session!==session)return;
   const name=file.split(/[\\/]/).pop(),count=()=>p.adapter?.state()?.subtitleTracks?.length||0,before=count();
   notice.textContent='Loading '+name+'…';
   await api.addEmbeddedMpvSubtitle(session,file);
   let ok=false;for(let i=0;i<40&&!ok;i++){await new Promise(r=>setTimeout(r,125));ok=count()>before}
   notice.textContent=ok?'':unreadable(name);
  }catch{notice.textContent='The subtitle file could not be loaded.'}
  fillTracks(p,true);
 }
 // The panel stands where the player opens its settings: at the right edge, or as a sheet on a phone held upright.
 function place(){
  const r=active?.root.getBoundingClientRect(),sheet=innerWidth<=650&&innerHeight>innerWidth,side=!sheet&&!!r;
  dialog.classList.toggle('craft-sheet',sheet);dialog.classList.toggle('craft-side',side);
  if(!side){dialog.removeAttribute('style');return}
  const room=innerHeight-32,height=Math.min(room,Math.max(r.height-32,Math.min(620,room)));
  Object.assign(dialog.style,{right:Math.max(16,innerWidth-r.right+16)+'px',top:Math.max(16,Math.min(r.top+16,innerHeight-16-height))+'px',height:height+'px'});
 }
 async function fillTracks(p,force=false){
  if(p.session&&!p.requesting){
   p.requesting=true;
   try{p.videoTracks=await native(p.session,{tracks:true})||[]}finally{p.requesting=false}
  }
  if(p!==active||!dialog.open)return;
  const groups=trackData(p),caps=p.adapter?.capabilities()||{};
  const signature=JSON.stringify([groups.map(g=>g[1]),caps.externalSubtitles,caps.subtitleDelay]);
  const focus=document.activeElement;
  if(!force&&(p.signature===signature||focus?.type==='range'&&tracks.contains(focus)))return;
  const again=tracks.contains(focus)?focus.dataset.key:null;
  p.signature=signature;tracks.replaceChildren();
  const icon=d=>{const s=document.createElementNS('http://www.w3.org/2000/svg','svg'),h=document.createElementNS('http://www.w3.org/2000/svg','path');s.setAttribute('viewBox','0 0 24 24');s.setAttribute('aria-hidden','true');h.setAttribute('d',d);s.append(h);return s};
  const check='M9 16.2 4.8 12l-1.4 1.4L9 19 21 7l-1.4-1.4z';
  for(const [name,rows,choose,automatic] of groups){
   const subtitles=name==='Subtitles';
   if(!subtitles&&rows.length<2)continue;
   const box=el('div','craft-options');box.dataset.group=name;box.setAttribute('role','radiogroup');box.setAttribute('aria-label',name);
   const all=[...(automatic&&rows.length?[{id:-1,label:automatic,selected:!rows.some(r=>r.selected)}]:[]),...rows];
   for(const item of all){
    const b=el('button','craft-option');b.type='button';b.dataset.key=name+item.id;b.setAttribute('role','radio');b.setAttribute('aria-checked',String(!!item.selected));
    b.append(el('span','',item.label||name+' '+item.id));if(item.selected)b.append(icon(check));
    b.onclick=()=>{
     choose(Number(item.id));p.signature='';
     for(const o of box.querySelectorAll('[role=radio]')){o.setAttribute('aria-checked',String(o===b));o.querySelector('svg')?.remove()}
     b.append(icon(check));
    };
    box.append(b);
   }
   if(subtitles){
    if(!rows.length)box.append(el('div','craft-none','No subtitles in this stream'));
    if(caps.externalSubtitles||p.session){
     const add=el('button','craft-option craft-load','');add.type='button';add.dataset.key='load';
     add.append(el('span','','Load subtitle file'),icon('M9 16h6v-6h4l-7-7-7 7h4zm-4 2h14v2H5z'));add.onclick=()=>loadFile(p);box.append(add);
    }
   }
   tracks.append(el('div','craft-title',name),box);
   if(subtitles&&(p.session||caps.subtitleDelay||p.overlay)){
    const row=el('label','craft-row','Timing'),input=el('input','craft-delay'),out=el('output');
    const current=p.delay??p.adapter?.state().subtitleDelaySeconds??0;
    Object.assign(input,{type:'range',min:-10,max:10,step:0.1,value:current});
    out.value=current.toFixed(1)+' s';input.oninput=()=>delay(p,input.valueAsNumber);
    row.append(input,out);
    // The slider covers 10 seconds, the buttons 60.
    const fine=el('div','craft-seg');
    for(const [label,step] of [['−0.5 s',-.5],['+0.5 s',.5],['Reset',0]]){
     const b=el('button','',label);b.type='button';b.dataset.key=label;
     b.onclick=()=>delay(p,step?Math.max(-60,Math.min(60,Math.round(((p.delay??current)+step)*10)/10)):0);fine.append(b);
    }
    tracks.append(row,fine);
   }
  }
  if(again)[...tracks.querySelectorAll('button')].find(b=>b.dataset.key===again)?.focus({preventScroll:true});
 }
