import model from './caption-model.js';
const key='iptvcraft.subtitles.v1';
function load(k){try{return JSON.parse(localStorage.getItem(k))||{};}catch{return {};}}
export function captionPanel(root,call,cover){
 const saved=load(key),legacy=load('subtitleStyle'),presets=new Map();
 let style=model.normalize(saved.style||{size:legacy.sizePercent,color:legacy.color});
 for(const entry of Array.isArray(saved.presets)?saved.presets:[]){
  if(Array.isArray(entry)&&typeof entry[0]==='string'&&presets.size<30)presets.set(entry[0].slice(0,35),model.normalize(entry[1]));
 }
 const dialog=document.createElement('dialog');
 dialog.setAttribute('aria-label','Subtitles and tracks');
 dialog.style.cssText='background:#172233;color:#fff;border:1px solid #69809a;border-radius:12px;width:min(640px,85vw);max-height:80vh;font:15px system-ui';
 root.append(dialog);
 const el=(parent,tag,text='')=>{const node=document.createElement(tag);node.textContent=text;parent.append(node);return node;};
 el(dialog,'strong','Subtitles and tracks');
 const notice=el(dialog,'div');notice.setAttribute('role','status');
 const tracks=el(dialog,'div'),preview=el(dialog,'div'),sample=el(preview,'span','Sample subtitles');
 preview.style.cssText='display:flex;height:90px;background:#405879;margin:10px 0;box-sizing:border-box;overflow:hidden';
 const fields=el(dialog,'div'),actions=el(dialog,'div'),inputs={};
 for(const section of [fields,tracks,actions])section.style.cssText='display:grid;grid-template-columns:repeat(auto-fit,minmax(min(250px,100%),1fr));gap:8px;margin:12px 0';
 function field(parent,text,kind){
  const label=el(parent,'label',text+' ');
  label.style.cssText='display:flex;align-items:center;justify-content:space-between;gap:4px';
  const node=el(label,kind==='select'?'select':'input');
  if(kind!=='select')node.type=kind;
  node.style.maxWidth='60%';node.setAttribute('aria-label',text);return node;
 }
 const report=e=>{notice.textContent=String(e);};
 function button(parent,text,fn){
  const b=el(parent,'button',text);b.onclick=()=>Promise.resolve().then(fn).catch(report);
 }
 const preset=field(actions,'Select preset','select'),title=field(actions,'Preset name','text');
 title.maxLength=35;
 let playing=false,previous;
 function paint(){
  for(const [k,node] of Object.entries(inputs)){
   if(node.type==='checkbox')node.checked=style[k];else node.value=style[k];
  }
  const v=style;
  Object.assign(preview.style,{alignItems:{top:'flex-start',center:'center',bottom:'flex-end'}[v.position],justifyContent:{left:'flex-start',center:'center',right:'flex-end'}[v.align],padding:v.offset*.9+'px 8px'});
  Object.assign(sample.style,{fontFamily:v.font,fontSize:v.size*.16+'px',fontWeight:v.bold?'bold':'normal',fontStyle:v.italic?'italic':'normal',color:v.color,background:v.background+Math.round(v.opacity*2.55).toString(16).padStart(2,'0'),webkitTextStroke:v.outline/2+'px '+v.edge,paintOrder:'stroke fill',textShadow:'0 '+v.shadow+'px '+v.shade});
 }
 const apply=(send=call)=>send('style',{options:model.mpv(style)});
 async function persist(){
  paint();localStorage.setItem(key,JSON.stringify({style,presets:[...presets]}));
  localStorage.setItem('subtitleStyle',JSON.stringify({sizePercent:style.size,color:style.color}));
  if(playing)await apply();
 }
 for(const [k,label,type,min,max] of [
  ['font','Font',model.fonts],['size','Size (%)','range',50,200],['bold','Bold','checkbox'],['italic','Italic','checkbox'],
  ['color','Text color','color'],['background','Background','color'],['opacity','Opacity','range',0,100],
  ['position','Position',['bottom','center','top']],['align','Alignment',['left','center','right']],['offset','Edge inset','range',0,40],
  ['edge','Outline color','color'],['outline','Outline','range',0,5],['shade','Shadow color','color'],['shadow','Shadow','range',0,6]
 ]){
  const node=inputs[k]=field(fields,label,Array.isArray(type)?'select':type);
  if(Array.isArray(type))for(const item of type)node.add(new Option(item,item));
  if(type==='range')Object.assign(node,{min,max});
  node.oninput=()=>{style[k]=type==='checkbox'?node.checked:type==='range'?node.valueAsNumber:node.value;preset.value='';return persist().catch(report);};
 }
 function options(name=''){
  preset.replaceChildren(new Option('Custom',''));
  for(const n of presets.keys())preset.add(new Option(n,n));
  preset.value=name;
 }
 preset.onchange=()=>{if(presets.has(preset.value)){title.value=preset.value;style={...presets.get(preset.value)};return persist().catch(report);}};
 button(actions,'Save preset',async()=>{
  const name=title.value.trim();
  if(!name){title.focus();return report('Enter a name');}
  if(!presets.has(name)&&presets.size>=30)return report('Delete a preset first');
  presets.set(name,{...style});options(name);await persist();report('Preset saved');
 });
 button(actions,'Delete preset',async()=>{presets.delete(preset.value);options();await persist();});
 button(actions,'Reset style',async()=>{style=model.normalize({});options();await persist();});
 const control=(name,value)=>call('control',{name,value});
 async function fill(){
  const rows=await call('tracks'),state=await call('status');
  tracks.replaceChildren();
  for(const [kind,key,label] of [['sub','sid','Subtitles'],['audio','aid','Audio track'],['video','vid','Video track']]){
   const input=field(tracks,label,'select');
   if(kind==='sub')input.add(new Option('Off','0'));
   for(const t of rows.filter(t=>t.kind===kind))input.add(new Option([t.id,t.lang,t.title].filter(Boolean).join(' · '),t.id,false,t.selected));
   input.disabled=!input.options.length;
   input.onchange=()=>control(key,+input.value).catch(report);
  }
  const delay=field(tracks,'Delay (seconds)','number');
  Object.assign(delay,{min:-60,max:60,step:0.1,value:state.delay});
  delay.onchange=()=>{if(delay.reportValidity())return control('delay',+delay.value).catch(report);};
  button(tracks,'Load subtitle file',async()=>{await call('subtitle');await fill();});
  button(tracks,'Refresh tracks',fill);
 }
 async function close(){
  dialog.close();
  if(playing)await cover(false);
  playing=false;previous?.focus();
 }
 button(actions,'Done',close);
 dialog.oncancel=e=>{e.preventDefault();close().catch(report);};
 dialog.onkeydown=e=>e.stopPropagation();
 async function open(active=true){
  previous=root.activeElement||document.activeElement;playing=active;
  if(active)await cover(true);
  tracks.replaceChildren();notice.textContent='';title.value='';options();paint();
  dialog.showModal();dialog.scrollTop=0;
  if(active)await fill().catch(report);
 }
 // Angular mounts Playback on demand. No idle timer or repeated document scan.
 const mount=heading=>{
  if(!heading||heading.parentElement.querySelector('.craft-launch'))return;
  const launch=document.createElement('button');launch.className='craft-launch';launch.type='button';
  launch.textContent='CC - Subtitle customization';launch.onclick=()=>open(false);heading.after(launch);
 };
 const selector='#playback.settings-group > header';
 mount(document.querySelector(selector));
 const app=document.querySelector('app-root');
 if(app)new MutationObserver(records=>{
  for(const record of records)for(const node of record.addedNodes)if(node.nodeType===1){
   mount(node.matches(selector)?node:node.querySelector(selector));
  }
 }).observe(app,{subtree:true,childList:true});
 return {open,close,apply,dialog,external:player=>player==='vlc'?model.vlc(style):Object.entries(model.mpv(style)).map(([k,v])=>'--'+k+'='+v)};
}
