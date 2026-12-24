'use strict';
// Runs the same requests through Node and Rust on two copies of a library and compares answers and tables.
// node checks/compare.cjs [trace.jsonl ...]   Needs target/backend, the debug shell and nothing else.
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process'),{DatabaseSync}=require('node:sqlite');
const root=path.join(__dirname,'..'),target=path.join(root,'target'),T='\u0001craft',U={[T]:'u'};
const dir=fs.mkdtempSync(path.join(target,'Compare test '));
// The old backend keeps the former name of the library file.
const file=d=>path.join(d,'databases',d.endsWith(' node')?'iptvnator.db':'iptvcraft.db');
const make=n=>{const d=path.join(dir,n);for(const x of ['databases','Profile','Temp','AppData','LocalAppData','Downloads'])fs.mkdirSync(path.join(d,x),{recursive:true});return d;};
function rust(d){
 const p=cp.spawn(process.env.IPTVCRAFT_SHELL||path.join(target,'debug/iptvcraft-shell.exe'),['--check-desk',d],{stdio:['pipe','pipe','inherit'],windowsHide:true});
 let rest='',id=0,first;const wait=new Map();const events=[],guide=[],ready=new Promise(r=>first=r);
 p.stdout.setEncoding('utf8').on('data',t=>{rest+=t;const l=rest.split('\n');rest=l.pop();for(const x of l){const v=JSON.parse(x);if('usable' in v)first(v.usable);else if(v.event==='EPG_PROGRESS_UPDATE')guide.push(v.value);else if(v.event==='PLAYLIST:REFRESH_EVENT')guide.push({url:v.value.operationId,...v.value});else if(v.event)events.push(v.value);else{wait.get(v.n)?.(v);wait.delete(v.n);}}});
 p.on('exit',c=>{for(const w of wait.values())w({error:{name:'exit',message:String(c)}});first(false);});
 return{ready,events,guide,ask:(channel,args)=>new Promise(r=>{wait.set(++id,r);p.stdin.write(JSON.stringify({n:id,channel,args})+'\n');}),end:()=>new Promise(r=>{p.once('exit',r);p.stdin.end();})};
}
function node(d){
 const own=path.join(target,'backend'),env={...process.env,TEMP:path.join(d,'Temp'),TMP:path.join(d,'Temp'),APPDATA:path.join(d,'AppData'),LOCALAPPDATA:path.join(d,'LocalAppData'),IPTVCRAFT_LOCAL_ONLY:'1'};
 const p=cp.spawn(process.execPath,['--no-warnings','--require',path.join(own,'hook.cjs'),path.join(own,'start.cjs')],{cwd:d,env,stdio:['pipe','pipe','ignore'],windowsHide:true});
 const frame=(k,id,v)=>{const b=Buffer.from(JSON.stringify(v)),h=Buffer.alloc(9);h.writeUInt32LE(b.length+5,0);h[4]=k;h.writeUInt32LE(id,5);p.stdin.write(Buffer.concat([h,b]));};
 let buf=Buffer.alloc(0),id=0,first;const wait=new Map(),events=[],guide=[],ready=new Promise(r=>first=r);
 p.stdout.on('data',c=>{buf=Buffer.concat([buf,c]);while(buf.length>=4){const n=buf.readUInt32LE(0)+4;if(buf.length<n)return;const k=buf[4],i=buf.readUInt32LE(5),t=buf.subarray(9,n).toString();buf=buf.subarray(n);
  if(k===5)first(true);else if(k===1||k===2){wait.get(i)?.(k===1?{ok:JSON.parse(t)}:{error:JSON.parse(t)});wait.delete(i);}else if(k===3){const v=JSON.parse(t);if(v.channel==='DB_OPERATION_EVENT')events.push(v.args[0]);if(v.channel==='EPG_PROGRESS_UPDATE')guide.push(v.args[0]);if(v.channel==='PLAYLIST:REFRESH_EVENT')guide.push({url:v.args[0].operationId,...v.args[0]});}}});
 p.on('exit',()=>first(false));
 frame(0,0,{data:d,locale:'en-US',window:1,key:Buffer.alloc(32,7).toString('base64'),legacy:null});
 return{ready,events,guide,ask:(channel,args)=>new Promise(r=>{wait.set(++id,r);frame(1,id,{channel,args});}),end:()=>new Promise(r=>{p.once('exit',r);p.stdin.end();})};
}
// Times of this run differ by a moment. Everything else must be equal.
const now=Date.now(),near=t=>Math.abs(t-now)<6e5;
let ids=false;
const plain=v=>JSON.stringify(v,(k,x)=>{
 if(ids&&typeof x==='string'&&/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(x))return '<id>';
 if(typeof x==='string'&&/^[[{]"?/.test(x)&&x.length>20)try{return JSON.parse(plain(JSON.parse(x)));}catch{}
 if(typeof x==='string'&&/^\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d/.test(x)){const t=Date.parse(x.includes('T')?x:x.replace(' ','T')+'Z');if(near(t))return x.includes('T')?'<iso>':'<sql>';}
 if(typeof x==='number'&&x>1e12&&near(x))return '<ms>';
 if(x&&typeof x==='object'&&!Array.isArray(x))return Object.fromEntries(Object.entries(x).sort(([a],[b])=>a<b?-1:1));
 return x;
});
const deep=v=>{if(typeof v==='string'&&/^[[{]/.test(v))try{return JSON.parse(v);}catch{}return v;};
function tables(d){
 const db=new DatabaseSync(file(d),{readOnly:true}),out={};
 for(const {name} of db.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE '%_fts%' AND name NOT LIKE 'sqlite_%' ORDER BY name").all())
  out[name]=db.prepare(`SELECT * FROM "${name}"`).all().map(r=>plain(Object.fromEntries(Object.entries(r).map(([k,v])=>[k,deep(v)])))).sort();
 out.search=db.prepare('SELECT rowid,title FROM content_title_fts ORDER BY rowid').all().map(plain);
 out.sound=db.prepare('PRAGMA integrity_check').all().map(plain);db.close();return out;
}
let loose=false,vague=false;const cost={};let count=0,full=0,failed=0;const bad=[];
const say=(what,a,b)=>{let i=0;while(a[i]===b[i]&&i<a.length)i++;bad.push(what);if(bad.length<=25)console.log(`DIFF ${what}\n  node ${a.slice(Math.max(0,i-90),i+170)}\n  rust ${b.slice(Math.max(0,i-90),i+170)}`);};
async function both(n,r,channel,...args){
 while(args.length&&args.at(-1)===undefined)args.pop();
 args=args.map(x=>x===undefined?U:x);count++;
 n.events.length=r.events.length=n.guide.length=r.guide.length=0;
 const t=performance.now(),spent=i=>v=>{const c=cost[channel]??=[0,0];c[i]+=performance.now()-t;return v;};
 const [a,b]=await Promise.all([n.ask(channel,args).then(spent(0)),r.ask(channel,args).then(spent(1))]);
 if(a.error)failed++;else if(a.ok&&JSON.stringify(a.ok).length>20)full++;
 const strip=v=>loose?JSON.parse(JSON.stringify(v,(k,x)=>/^(id|category_id|content_id|favorite_id)$/.test(k)?undefined:Array.isArray(x)&&x[0]?.title!==undefined?[...x].sort((p,q)=>p.xtream_id-q.xtream_id||(p.type<q.type?-1:1)):x)):v;
 delete b.n;
 const words=v=>{if(vague&&v.ok?.message)v.ok.message="<refused>";for(const e of vague?[n.guide,r.guide].flat():[])if(e.error)e.error="<refused>";};words(a);words(b);
 if(a.ok?.latencyMs>=0&&b.ok?.latencyMs>=0)a.ok.latencyMs=b.ok.latencyMs=0;
 const x=plain(strip(a)).replaceAll("iptvnator-artwork://","iptvcraft-artwork://"),y=plain(strip(b));const dates=v=>v.ok?.map?.(c=>c.type+c.added).join();
 // SQLite may return films of one date in any order.
 if(x!==y&&!(channel==="DB_GET_GLOBAL_RECENTLY_ADDED"&&dates(a)===dates(b)))say(`${channel} ${JSON.stringify(args).slice(0,150)}`,x,y);
 const ev=l=>plain([l[0],l.at(-1)].map(e=>e&&{...e}));if(n.events.length&&ev(n.events)!==ev(r.events))say(channel+' events',ev(n.events),ev(r.events));
 // How an import went: every state once, then its last message. Both apps report progress at their own pace.
 const way=l=>{const by={};for(const e of l){const k=e.url,x=(e.status+' '+(e.phase||''));const o=by[k]??={states:[]};if(o.states.at(-1)!==x)o.states.push(x);if(e.errorCode&&!/^(epg|invalid)-/.test(e.errorCode))delete e.errorCode;delete e.generation;o.last=JSON.parse(JSON.stringify(e,(k,v)=>v?.[T]==='u'?undefined:v));}return plain(by);};
 if((n.guide.length||r.guide.length)&&way(n.guide)!==way(r.guide))say(channel+' '+JSON.stringify(args).slice(0,80)+' messages',way(n.guide),way(r.guide));
 return a.ok;
}
function same(name,a,b){const x=tables(a),y=tables(b);for(const t of new Set([...Object.keys(x),...Object.keys(y)])){const p=x[t]||[],q=y[t]||[];if(p.join()!==q.join()){const i=p.findIndex((v,k)=>v!==q[k]);say(`${name}: table ${t} (${p.length}/${q.length})`,p[i]||'',q[i]||'');}}}
const cases=require('./compare-cases.cjs');
// A refresh writes only the difference in Rust, so its row numbers differ from Node. Names, numbers and people's data may not.
async function refresh(ask,n,r){
 const p='55555555-5555-4555-8555-555555555555',key=`xtream-import-status:${p}:movie`,ok=(v,t)=>{count++;if(!v){bad.push(t);console.log('FAIL '+t);}};
 const film=(i,m)=>({name:'Film '+i,stream_id:i,stream_icon:'http://p.invalid/'+i,rating:'5',added:'1700000000',category_id:String(1+i%4),...m}),cats=[1,2,3,4].map(i=>({category_id:String(i),category_name:'Group '+i}));
 const rust=async(...a)=>{const v=await r.ask(a[0],a.slice(1));if(v.error)throw Error(v.error.message);return v.ok;};
 await ask('DB_UPSERT_APP_PLAYLIST',{_id:p,title:'R',serverUrl:'http://r.invalid',username:'u',password:'p',count:0,favorites:[],recentlyViewed:[]});
 await ask('DB_SAVE_CATEGORIES',p,cats,'movies',[4]);
 const old=Array.from({length:60000},(_,i)=>film(i+1));
 let t=performance.now();await ask('DB_SAVE_CONTENT',p,old,'movie');await ask('DB_SET_APP_STATE',key,'completed');
 const t0=performance.now();await rust('DB_SAVE_CONTENT',p,old.slice(0,1),'movie');
 loose=true;
 const list=await ask('DB_GET_CONTENT',p,'movie'),id=x=>list.find(c=>c.xtream_id===x).id;
 for(const i of [5,6,600]){await ask('DB_ADD_FAVORITE',id(i),p);await ask('DB_ADD_RECENT_ITEM',id(i),p,undefined,'2024-06-01T10:00:00.000Z');}
 await ask('DB_SAVE_PLAYBACK_POSITION',p,{contentXtreamId:5,contentType:'vod',positionSeconds:3,durationSeconds:9});
 const people=async()=>{for(const c of ['DB_GET_FAVORITES','DB_GET_RECENT_ITEMS','DB_GET_ALL_PLAYBACK_POSITIONS'])await ask(c,p);};
 const before=await rust('DB_GET_CONTENT',p,'movie');
 // Broken in three ways: before the groups, before the films, and while saving.
 for(const stage of [0,1,2]){
  await rust('DB_DELETE_XTREAM_CONTENT',p,'x1',['movie']);ok((await rust('DB_GET_CONTENT',p,'movie')).length===0,'the page asks for a new list '+stage);
  if(stage)await rust('DB_SAVE_CATEGORIES',p,cats,'movies',[4]);
  if(stage>1){const e=await r.ask('DB_SAVE_CONTENT',[p,[...old.slice(0,50),film(1,{stream_id:'bad'})],'movie','x2']);ok(e.error,'a broken list fails');}
  await rust('DB_SET_APP_STATE',key,'failed');await rust('DB_CLEAR_XTREAM_IMPORT_CACHE',p,'movie');
  ok(plain(await rust('DB_GET_CONTENT',p,'movie'))===plain(before),'a failed refresh keeps the list '+stage);
  ok(await rust('DB_GET_APP_STATE',key)==='completed','a failed refresh keeps the state '+stage);
 }
 await rust('DB_DELETE_XTREAM_CONTENT',p,'x3',['movie']);await rust('DB_SAVE_CATEGORIES',p,cats,'movies',[4]);await rust('DB_SAVE_CONTENT',p,[],'movie');
 ok((await rust('DB_GET_CONTENT',p,'movie')).length===before.length,'an empty answer keeps the list');await rust('DB_SET_APP_STATE',key,'completed');
 await people();
 // One percent changed: new, renamed, moved, gone. A group is gone, another is new.
 const next=old.filter((_,i)=>i%400!==7).map((f,i)=>i%400===3?{...f,name:f.name+' New'}:i%400===5?{...f,category_id:'5'}:f.stream_id===600?{...f,stream_icon:''}:f);for(let i=0;i<150;i++)next.push(film(70000+i));
 const groups=[...cats.slice(0,3),{category_id:'5',category_name:'Fresh'}];for(const f of next)if(f.category_id==='4')f.category_id='5';
 const run=async list=>{await ask('DB_SET_APP_STATE',key,'completed');await ask('DB_DELETE_XTREAM_CONTENT',p,'x4',['movie']);await ask('DB_SAVE_CATEGORIES',p,groups,'movies',[4]);await ask('DB_SAVE_CONTENT',p,list,'movie');await ask('DB_SET_APP_STATE',key,'completed');};
 await run(next);await ask('DB_RESTORE_XTREAM_USER_DATA',p,[],[5,6,600].map(i=>({xtreamId:i,contentType:'movie',viewedAt:'2024-06-01T10:00:00.000Z'})));
 for(const c of ['DB_GET_CATEGORIES','DB_GET_ALL_CATEGORIES'])await ask(c,p,'movies');
 await ask('DB_GET_CONTENT',p,'movie');await people();await ask('DB_SEARCH_CONTENT',p,'Film 3 New',['movie']);
 const after=await rust('DB_GET_CONTENT',p,'movie'),was=new Map(before.map(c=>[c.xtream_id,c.id]));
 ok(after.filter(c=>was.has(c.xtream_id)&&was.get(c.xtream_id)!==c.id).length===0,'films keep their row');
 const time=async f=>{const s=performance.now();await f();return performance.now()-s;};
 const steps=async s=>{await s('DB_DELETE_XTREAM_CONTENT',p,'x5',['movie']);await s('DB_SAVE_CATEGORIES',p,groups,'movies',[4]);await s('DB_SAVE_CONTENT',p,next,'movie');await s('DB_SET_APP_STATE',key,'completed');};
 console.log('60,000 films: first import node+rust',Math.round(t0-t),'ms, refresh node',Math.round(await time(()=>steps((...a)=>n.ask(a[0],a.slice(1))))),'ms, rust',Math.round(await time(()=>steps(rust))),'ms');
 loose=false;
}
(async()=>{
 const began=Date.now(),only=process.argv[2]?.startsWith('--')?process.argv.splice(2,1)[0].slice(2):'',runs=[['cases',cases],['refresh',refresh],['web',require('./compare-web.cjs').run],['guide',require('./compare-guide.cjs').run],['lists',require('./compare-lists.cjs').run],['m3u',require('./compare-m3u.cjs').run],...process.argv.slice(2).map(f=>[path.basename(f),async ask=>{for(const l of fs.readFileSync(f,'utf8').trim().split('\n')){const {channel,args}=JSON.parse(JSON.parse(l).ask);if(/^(DB_|PARENTAL|EPG_|GET_C)/.test(channel)&&!/_LOCAL$/.test(channel))await ask(channel,...args);}}])];
 for(const [name,run] of runs){
  if(only&&only!==name)continue;
  const a=make(`${name} node`),b=make(`${name} rust`),extra=name==="guide"?require("./compare-guide.cjs").before(dir,[a,b]):[a,b],r=rust(b);
  if(!await r.ready)throw Error('Rust side is not usable');
  // One library, so both sides begin with the same file.
  const copy=new DatabaseSync(file(b));copy.exec(`VACUUM INTO '${file(a).replaceAll("'","''")}'`);copy.close();
  if(name==="lists")require("./compare-lists.cjs").seed([a,b]);
  const n=node(a);if(!await n.ready)throw Error('Node side did not start');
  const ask=(...x)=>both(n,r,...x);ask.bad=t=>{bad.push(t);console.log('DIFF '+t);};
  ask.ids=on=>{ids=on;};
  ask.vague=on=>{vague=on;};
  try{await run(ask,n,r,extra);}finally{await Promise.all([n.end(),r.end()]);}
  if(name!=='refresh')same(name,a,b);
 }
 const slow=Object.entries(cost).sort((a,b)=>Math.max(...b[1])-Math.max(...a[1])).slice(0,8).map(([c,t])=>`${c} ${t.map(Math.round).join("/")}`);console.log("ms node/rust: "+slow.join(", "));
 console.log(`${count} requests (${full} with data, ${failed} refused by both), ${bad.length} differences, ${((Date.now()-began)/1000).toFixed(1)} s`);
 if(!bad.length)fs.rmSync(dir,{recursive:true,force:true,maxRetries:10,retryDelay:100});else{console.log(dir);process.exitCode=1;}
})().catch(e=>{console.error(e);process.exit(1);});
