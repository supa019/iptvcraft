// Runs the pinned desktop preload against the bundled backend. The codec is in src/desk.rs.
import preload from './preload.js';
import * as legacy from './noble/legacy.js';
import * as sha2 from './noble/sha2.js';
import playerChoice from './player-choice.js';
const ipc=window.__TAURI_INTERNALS__,T='\u0001craft';
const bytes=v=>{const b=v instanceof ArrayBuffer?new Uint8Array(v):new Uint8Array(v.buffer,v.byteOffset,v.byteLength);let s='';for(let i=0;i<b.length;i+=32768)s+=String.fromCharCode(...b.subarray(i,i+32768));return btoa(s);};
function pack(k,v){
 const raw=this[k];
 if(raw===undefined)return Array.isArray(this)?{[T]:'u'}:undefined;
 if(raw instanceof Date)return {[T]:'d',v:raw.getTime()};
 if(raw instanceof Map)return {[T]:'m',v:[...raw]};
 if(raw instanceof Set)return {[T]:'s',v:[...raw]};
 if(raw instanceof Error)return {[T]:'e',v:{name:raw.name,message:raw.message}};
 if(ArrayBuffer.isView(raw)||raw instanceof ArrayBuffer)return {[T]:'b',v:bytes(raw)};
 return typeof raw==='bigint'?Number(raw):v;
}
function open(v){
 if(!v||typeof v!=='object')return v;
 for(const k of Object.keys(v))v[k]=open(v[k]);
 switch(v[T]){
  case 'u':return undefined;case 'd':return new Date(v.v);case 'm':return new Map(v.v);case 's':return new Set(v.v);
  case 'e':return Object.assign(Error(v.v.message),{name:v.v.name});case 'b':return Uint8Array.from(atob(v.v),c=>c.charCodeAt(0));
 }
 return v;
}
const reader=new TextDecoder(),writer=new TextEncoder();
// Cached download artwork. The shell serves the files.
const art='iptvcraft-artwork://image/',served='http://craftart.localhost/image/';
async function call(kind,channel,args){
 const text=writer.encode(JSON.stringify({channel,args},pack).replaceAll(served,art)),body=new Uint8Array(text.length+1);
 body[0]=kind;body.set(text,1);
 const out=new Uint8Array(await ipc.invoke('backend',body)),json=reader.decode(out.subarray(0,-1)).replaceAll(art,served).replaceAll('iptvnator-artwork://image/',served);
 let v=JSON.parse(json);
 // Large catalogs carry no tags, so skip the walk.
 if(json.includes('\\u0001craft'))v=open(v);
 if(out.at(-1)===2)throw Object.assign(Error(`Error invoking remote method '${channel}': ${v.name}: ${v.message}`));
 return v;
}
const listeners=new Map();
function emit(channel,...args){for(const f of [...listeners.get(channel)||[]])try{f({},...args);}catch(e){console.error(e);}}
// Tauri numbers channel messages. Large ones can arrive late.
function connect(){
 let next=0;const early=new Map();
 const id=ipc.transformCallback(m=>{
  if(!('message' in m))return;
  early.set(m.index,m.message);
  while(early.has(next)){const {channel,args}=open(early.get(next));early.delete(next++);emit(channel,...args);}
 });
 return ipc.invoke('backend',{callback:'__CHANNEL__:'+id});
}
// The native video surface lies above the page. Where a panel, menu, tooltip or message covers it, the surface gets an opening, so the picture goes on around it.
const COVERS='.cdk-overlay-pane,dialog[open],.craft-toast,.drawer-open,'+['loader>*','stalled>*','status','feedback'].map(n=>'.embedded-mpv-player__'+n).join();
function covers(){
 const list=[];
 const add=(n,depth=0)=>{
  const s=getComputedStyle(n);if(s.display==='none'||s.visibility==='hidden'||Number(s.opacity)<.02)return;
  // Overlay panes are wider than what they show.
  if(depth<9&&n.localName!=='svg'&&s.backgroundImage==='none'&&/^(transparent|rgba\(.*, 0\))$/.test(s.backgroundColor)&&parseFloat(s.borderTopWidth)===0&&![...n.childNodes].some(c=>c.nodeType===3&&c.data.trim())){for(const c of n.children)add(c,depth+1);return;}
  const r=n.getBoundingClientRect();if(r.width>1&&r.height>1)list.push({x:r.x,y:r.y,width:r.width,height:r.height,radius:parseFloat(s.borderTopLeftRadius)||0});
 };
 for(const n of document.querySelectorAll(COVERS))add(n);
 // The bar of a very small player lies over the picture (craft.css).
 for(const n of document.querySelectorAll('.embedded-mpv-player__controls--visible'))if(getComputedStyle(n).getPropertyValue('--craft-over'))add(n);
 return list;
}
// The rounded box around the player.
function frame(b){
 const x=b.x+b.width/2,y=b.y+b.height/2;
 for(let n=[...document.querySelectorAll('app-embedded-mpv-player')].findLast(n=>{const r=n.getBoundingClientRect();return x>r.left&&x<r.right&&y>r.top&&y<r.bottom});n&&n!==document.body;n=n.parentElement){
  const s=getComputedStyle(n);if(s.overflowX==='visible')continue;
  const radius=parseFloat(s.borderTopLeftRadius)||0,r=n.getBoundingClientRect();if(radius)return {x:r.x,y:r.y,width:r.width,height:r.height,radius};
 }
}
const surfaces=new Map();let send=null,watching=null,frameAsked=0,settle=0,shown='[]';
function look(){
 frameAsked=0;
 const now=JSON.stringify(covers());
 if(now!==shown){shown=now;for(const [id,b] of surfaces)send(id,b,true).catch(()=>surfaces.delete(id));}
 // Panels move while they open. A quiet page is looked at again only while something is open.
 if(performance.now()<settle)ask();else if(shown!=='[]')setTimeout(()=>{if(surfaces.size)ask();},250);
}
function ask(){frameAsked||=requestAnimationFrame(look);}
function watch(){
 if(surfaces.size&&!watching){watching=new MutationObserver(()=>{settle=performance.now()+350;ask();});watching.observe(document.documentElement,{subtree:true,childList:true,attributes:true,attributeFilter:['open','class']});ask();}
 else if(!surfaces.size&&watching){watching.disconnect();watching=null;shown='[]';}
}
// Pointer input over the native video surface.
let lastX,lastY;
addEventListener('pointermove',e=>{if(e.isTrusted){lastX=e.clientX;lastY=e.clientY;}},{capture:true,passive:true});
function pointer(kind,px,py,delta){
 const x=px/devicePixelRatio,y=py/devicePixelRatio,target=document.elementFromPoint(x,y)||document.body;
 // The surface can grow under a pointer that rests on the page.
 if(kind==='move'){if(Math.abs(x-lastX)<1.5&&Math.abs(y-lastY)<1.5)return;lastX=x;lastY=y;}
 const o={bubbles:true,cancelable:true,composed:true,view:window,clientX:x,clientY:y,screenX:x,screenY:y,pointerId:1,pointerType:'mouse',isPrimary:true,button:kind==='menu'?2:0};
 const fire=(C,...names)=>{for(const n of names)target.dispatchEvent(new C(n,o));};
 if(kind==='move'){o.button=-1;fire(PointerEvent,'pointermove');o.button=0;fire(MouseEvent,'mousemove');}
 if(kind==='down'){o.buttons=1;fire(PointerEvent,'pointerdown');fire(MouseEvent,'mousedown');}
 if(kind==='up'){fire(PointerEvent,'pointerup');fire(MouseEvent,'mouseup','click');}
 if(kind==='double'){fire(MouseEvent,'dblclick');}
 if(kind==='menu')fire(MouseEvent,'contextmenu');
 if(kind==='wheel')target.dispatchEvent(new WheelEvent('wheel',{...o,deltaY:-delta}));
}
// The page cannot see real file paths, so the shell opens the file dialogs.
const paths=new WeakMap();
function filePickers(){
 const native=HTMLInputElement.prototype.click;
 const own=i=>i.type==='file'&&!i.disabled&&!i.webkitdirectory;
 async function pick(i){
  const files=await call(1,'craft:pick',[{accept:i.accept,multiple:i.multiple}]);
  if(!files.length)return;
  const t=new DataTransfer();
  for(const f of files)t.items.add(new File([f.bytes],f.name));
  i.files=t.files;[...i.files].forEach((f,n)=>paths.set(f,files[n].path));
  for(const n of ['input','change'])i.dispatchEvent(new Event(n,{bubbles:true}));
 }
 const start=i=>pick(i).catch(e=>alert(e.message.replace(/^.*?Error: /,'')));
 HTMLInputElement.prototype.click=function(){if(own(this))start(this);else native.call(this);};
 document.addEventListener('click',e=>{const i=e.target;if(i instanceof HTMLInputElement&&own(i)){e.preventDefault();start(i);}},true);
}
// The app draws its own title bar. Move and maximize the window from its drag areas.
function titleBar(api){
 const area=e=>{for(let n=e.target;n instanceof Element;n=n.parentElement){const v=getComputedStyle(n).getPropertyValue('-webkit-app-region')||getComputedStyle(n).getPropertyValue('app-region');if(v&&v!=='none')return v==='drag';}return false;};
 document.addEventListener('mousedown',e=>{
  if(e.button||!area(e))return;
  e.preventDefault();
  if(e.detail===2)api.toggleMaximizeWindow();else api.dragWindow();
 },true);
}
// True when this copy has the desktop backend.
export async function connectBackend(request,api,version){
 if(!await connect())return false;
 window.craftPointer=pointer;
 // Streams in use (shell/streams.js, src/work/streams.rs).
 window.craftCall=(channel,...args)=>call(1,channel,args);listeners.set('craft:streams',new Set([(_,m)=>window.craftStreams?.event(m)]));
 const permit=async(url,title,more)=>{if(/^https?:/i.test(url||''))await window.craftStreams?.permit({url,title,...more});};
 window.craftApp=playerChoice(async(channel,...args)=>{if(channel==='craft:app-open')await permit(args[1],args[2],{once:true});return call(1,channel,args);});titleBar(api);filePickers();
 window.craftBackendLost=()=>{
  const last=Number(sessionStorage.getItem('craft.lost')||0);
  if(Date.now()-last<60000)return;
  sessionStorage.setItem('craft.lost',Date.now());location.reload();
 };
 const sync={'WINDOW:GET_ZOOM_LEVEL':0};
 const refresh=async()=>{for(const c of ['SOURCE_SYNC:CONNECTION','SOURCE_SYNC:SAVED_CONNECTION'])sync[c]=await call(2,c,[]);};
 await refresh();
 // In fullscreen the player reserves a strip above and below. Keep the picture full size and only uncover the controls.
 const scaled=b=>{const p=pixels(b);if(document.fullscreenElement&&b.x<1&&Math.abs(b.width-innerWidth)<1&&b.height>innerHeight/2&&b.height<innerHeight-1){p.clip=p.y+p.height;p.y=0;p.height=Math.round(innerHeight*devicePixelRatio);}
  const at=q=>{const c=pixels(q);return [c.x-p.x,c.y-p.y,c.width,c.height,Math.round(q.radius*devicePixelRatio)];},box=!document.fullscreenElement&&b.x>-1e4&&frame(b);
  const holes=covers().filter(c=>c.x<b.x+b.width&&c.x+c.width>b.x&&c.y<innerHeight&&c.y+c.height>0).map(at);
  return {...p,...(holes.length&&{holes}),...(box&&{box:at(box)})};};
 send=(id,b,only)=>call(1,'EMBEDDED_MPV_SET_BOUNDS',[id,{...scaled(b),...(only&&{only})}]);
 const pixels=b=>{const r=devicePixelRatio,x=Math.round(b.x*r),y=Math.round(b.y*r);return {...b,x,y,width:Math.max(1,Math.round((b.x+b.width)*r)-x),height:Math.max(1,Math.round((b.y+b.height)*r)-y)};};
 const own={
  'WINDOW:MINIMIZE':()=>api.minimizeWindow(),'WINDOW:TOGGLE_MAXIMIZE':()=>api.toggleMaximizeWindow(),'WINDOW:TOGGLE_FULLSCREEN':async()=>{await api.toggleFullScreenWindow();return request('state');},
  'WINDOW:CLOSE':()=>api.closeWindow(),'WINDOW:GET_STATE':()=>request('state'),'APP:MENU_OPEN':()=>api.showApplicationMenu(),
  'WINDOW:SET_CLOSE_GUARD':on=>api.setWindowCloseGuard(on),'WINDOW:CONFIRM_CLOSE':()=>api.confirmWindowClose(),'WINDOW:CANCEL_CLOSE':()=>api.cancelWindowClose(),
  'EMBEDDED_MPV_CREATE_SESSION':async(b,...a)=>{const s=await call(1,'EMBEDDED_MPV_CREATE_SESSION',[scaled(b),...a]);if(s?.id){surfaces.set(s.id,b);watch();}return s;},
  'EMBEDDED_MPV_DISPOSE_SESSION':(id,...a)=>{surfaces.delete(id);watch();return call(1,'EMBEDDED_MPV_DISPOSE_SESSION',[id,...a]);},
  'EMBEDDED_MPV_LOAD_PLAYBACK':async(id,p)=>{
   await permit(p?.streamUrl,p?.title,{session:id});const at=window.craftStreams?.resume(p?.streamUrl);
   return call(1,'EMBEDDED_MPV_LOAD_PLAYBACK',[id,at?{...p,startTime:at}:p]);
  },
  ...Object.fromEntries(['OPEN_MPV_PLAYER','OPEN_VLC_PLAYER'].map(c=>[c,async(url,title,...a)=>{await permit(url,title,{once:true});return call(1,c,[url,title,...a]);}])),
  'DOWNLOADS_START':async d=>{await permit(d?.url,d?.title,{once:true});return call(1,'DOWNLOADS_START',[d]);},
  ...Object.fromEntries(['DOWNLOADS_RESUME','DOWNLOADS_RETRY'].map(c=>[c,async(id,...a)=>{const d=(await call(1,'DOWNLOADS_GET_LIST',[])).find(d=>d.id===id);await permit(d?.url,d?.title,{once:true});return call(1,c,[id,...a]);}])),
  'EMBEDDED_MPV_SET_BOUNDS':(id,b)=>{if(surfaces.has(id))surfaces.set(id,b);return send(id,b);},
  'announce-playlist-open-listener':async()=>{await call(1,'announce-playlist-open-listener',[]);await opened();},
 };
 // A playlist opened from Explorer, the tray or a second launch.
 async function opened(){const f=await request('shell',{action:{kind:'playlist'}});if(f&&await request('shell',{action:{kind:'ack',id:f.id}}))await call(7,'craft:open',[f.path]);}
 window.craftPlaylist=()=>opened().catch(console.warn);
 api.onWindowBackRequested(()=>emit('WINDOW:BACK_REQUESTED','app-command'));
 api.onWindowCloseRequested(id=>emit('WINDOW:CLOSE_REQUESTED',id));
 // The original preload passes on two fixed names only, so the page listens here directly.
 const onAppMenuAction=f=>api.onAppMenuAction(id=>{
  const to={preferences:'settings',library:'/workspace/dashboard',sources:'/workspace/sources'}[id]||(id.startsWith('/workspace/')&&id);
  if(to)f(to);
 });
 window.addEventListener('message',e=>{if(e.source===window&&e.data===T+'refresh')refresh();});
 const ipcRenderer={
  invoke:async(channel,...args)=>{
   const v=await (own[channel]?own[channel](...args):call(1,channel,args));
   if(channel.startsWith('SOURCE_SYNC:'))await refresh();
   return v;
  },
  send:(channel,...args)=>{if(!channel.startsWith('WINDOW:ZOOM'))void call(7,channel,args).catch(console.warn);},
  sendSync:channel=>structuredClone(sync[channel]),
  on(channel,f){if(!listeners.has(channel))listeners.set(channel,new Set());listeners.get(channel).add(f);return ipcRenderer;},
  off(channel,f){listeners.get(channel)?.delete(f);return ipcRenderer;},
 };
 ipcRenderer.removeListener=ipcRenderer.off;
 const modules={
  electron:{ipcRenderer,contextBridge:{exposeInMainWorld:(name,value)=>{window[name]=value;}},webFrame:{getZoomLevel:()=>0,setZoomLevel(){}},webUtils:{getPathForFile:f=>paths.get(f)||''}},
  '@noble/hashes/legacy.js':legacy,'@noble/hashes/sha2.js':sha2,
 };
 preload(n=>{if(!modules[n])throw Error('Missing '+n);return modules[n];},{platform:'win32',env:{},versions:{}},{});
 Object.assign(window.electron,{onAppMenuAction,adjustZoomLevel:api.adjustZoomLevel,getAppVersion:async()=>version});
 return true;
}
