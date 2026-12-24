'use strict';
// The picture keeps showing around panels, menus and tooltips, and fills its box from edge to edge. Reads the picture of the app window as Windows composes it, film included.
// Usage: node checks/cover.cjs. Needs ffmpeg.exe and an interactive desktop.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),zlib=require('node:zlib'),assert=require('node:assert/strict');
const target=path.resolve(__dirname,'../target'),work=fs.mkdtempSync(path.join(target,'Cover test ')),S=ms=>new Promise(r=>setTimeout(r,ms));
fs.mkdirSync(path.join(work,'Runtime'));fs.cpSync(path.join(target,'Player fixtures/Runtime/MPV'),path.join(work,'Runtime/MPV'),{recursive:true});
fs.copyFileSync(path.join(target,'Hosted fixtures/Runtime/MPV/libmpv-2.dll'),path.join(work,'Runtime/MPV/libmpv-2.dll'));fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),path.join(work,'IPTVCraft.exe'));
const film=path.join(work,'film.mp4');
// Red and green take turns every half second, so one point shows whether the film runs.
cp.execFileSync('ffmpeg.exe',['-v','error','-f','lavfi','-i',"color=red:s=320x180:r=10:d=300,drawbox=c=lime:t=fill:enable='lt(mod(t,1),0.5)'",'-c:v','libx264','-preset','ultrafast','-pix_fmt','yuv420p','-g','10','-movflags','+faststart',film],{windowsHide:true});
let slow=[];const now=()=>Math.floor(Date.now()/1000),provider=http.createServer((q,r)=>{
 const u=new URL(q.url,'http://x'),p=u.searchParams,x=p.get('action'),json=v=>{r.setHeader('Content-Type','application/json');r.end(JSON.stringify(v));};
 if(u.pathname==='/player_api.php'){
  if(!x||x==='get_account_info')return json({user_info:{auth:1,status:'Active',username:'fixture',max_connections:'3',active_cons:'0',exp_date:String(now()+9e6),created_at:'1600000000',allowed_output_formats:['ts']},server_info:{url:'127.0.0.1',port:'80',server_protocol:'http',timezone:'Europe/London',time_now:new Date().toISOString().slice(0,19).replace('T',' '),timestamp_now:now()}});
  if(/_categories$/.test(x))return json([{category_id:'1',category_name:'First',parent_id:0}]);
  if(x==='get_vod_streams')return json([1,2,3].map(n=>({num:n,name:'Movie '+n,stream_type:'movie',stream_id:n,category_id:'1',added:'1700000000',container_extension:'mp4'})));
  if(x==='get_series')return json([{num:1,name:'Series 1',series_id:7,category_id:'1',last_modified:'1700000000'}]);
  if(x==='get_vod_info')return json({info:{name:'Movie '+p.get('vod_id'),duration_secs:300,plot:'Plot'},movie_data:{stream_id:+p.get('vod_id'),name:'Movie '+p.get('vod_id'),category_id:'1',container_extension:'mp4'}});
  if(x==='get_series_info')return json({seasons:[{season_number:1,name:'Season 1',episode_count:2,id:1}],info:{name:'Series 1',plot:'Plot',category_id:'1'},episodes:{1:[1,2].map(n=>({id:String(200+n),episode_num:n,title:'Part '+n,container_extension:'mp4',season:1,info:{duration_secs:300}}))}});
  if(x==='get_live_streams')return json([{num:1,name:'Channel 1',stream_type:'live',stream_id:9,category_id:'1',added:'1700000000',epg_channel_id:'c1'}]);
  return json([]);
 }
 if(!/\.mp4$|\/9(\.ts)?$/.test(u.pathname)){r.writeHead(404);return r.end();}
 // Movie 2 answers late, movie 3 is damaged.
 if(u.pathname.endsWith('/2.mp4')&&slow){slow.push(()=>r.destroy());return;}
 if(u.pathname.endsWith('/3.mp4'))return r.end('no film '.repeat(5000));
 const size=fs.statSync(film).size,m=/bytes=(\d+)-(\d*)/.exec(q.headers.range||''),from=m?+m[1]:0,to=m&&m[2]?+m[2]:size-1;
 r.writeHead(m?206:200,{'Content-Type':'video/mp4','Accept-Ranges':'bytes','Content-Length':to-from+1,...(m&&{'Content-Range':`bytes ${from}-${to}/${size}`})});if(q.method==='HEAD')return r.end();fs.createReadStream(film,{start:from,end:to}).on('error',()=>r.destroy()).pipe(r);
});
// Pictures of the screen as [width,height,pixel(x,y)].
function png(file){
 const b=fs.readFileSync(file);let at=8,data=[],w,h,n;while(at<b.length){const len=b.readUInt32BE(at),t=b.toString('latin1',at+4,at+8),d=b.subarray(at+8,at+8+len);if(t==='IHDR'){w=d.readUInt32BE(0);h=d.readUInt32BE(4);n=d[9]===6?4:3;}if(t==='IDAT')data.push(d);at+=len+12;}
 const z=zlib.inflateSync(Buffer.concat(data)),row=w*n,o=Buffer.alloc(row*h);
 for(let y=0;y<h;y++){const f=z[y*(row+1)];for(let i=0;i<row;i++){const v=z[y*(row+1)+1+i],a=i>=n?o[y*row+i-n]:0,u=y?o[(y-1)*row+i]:0,c=i>=n&&y?o[(y-1)*row+i-n]:0;let p=0;if(f===1)p=a;else if(f===2)p=u;else if(f===3)p=a+u>>1;else if(f===4){const q=a+u-c,x=Math.abs(q-a),k=Math.abs(q-u),l=Math.abs(q-c);p=x<=k&&x<=l?a:k<=l?u:c;}o[y*row+i]=v+p;}}
 return {w,h,at:(x,y)=>{const i=Math.round(y)*row+Math.round(x)*n;return [o[i],o[i+1],o[i+2]];}};
}
const film_=c=>c[0]>170&&c[1]<110&&c[2]<110||c[1]>170&&c[0]<110&&c[2]<110,which=c=>c[0]>c[1]?'red':'green',black=c=>c.every(v=>v<12);
async function main(){
 const origin=await new Promise(r=>provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+provider.address().port))),port=await new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
 const child=app=cp.spawn(path.join(work,'IPTVCraft.exe'),[],{cwd:work,stdio:'ignore',env:{...process.env,IPTVCRAFT_LOCAL_ONLY:'1',IPTVCRAFT_PROXY_ALLOW_PRIVATE_NETWORKS:'true',WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}});
 let page;for(let i=0;i<400&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&p.url.includes('tauri.localhost'));}catch{}if(!page)await S(50);}
 const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((a,b)=>{ws.onopen=a;ws.onerror=b;});let id=0;const wait=new Map(),errors=[];
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}else if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description||m.params.exceptionDetails.text);};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});await send('Runtime.enable');
 const run=async code=>{const {result:r}=await send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron,$=s=>document.querySelector(s),$$=s=>[...document.querySelectorAll(s)];${code}})()`,awaitPromise:true,returnByValue:true,userGesture:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description);return r.result.value;};
 const until=async(what,ms=25000)=>{const end=Date.now()+ms;for(;;){const v=await run('return '+what).catch(()=>0);if(v)return v;if(Date.now()>end)throw Error('Timed out: '+what+'\n'+(await run('return document.body.innerText')).slice(-1500)+errors.slice(0,3));await S(80);}};
 await until("typeof e?.dbAddFavorite==='function'&&$('[data-test-id=header-add-source]')");
 const eye=cp.spawn('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'window-shot.ps1'),String(child.pid)],{windowsHide:true});let answer;const lines=[];eye.stdout.on('data',d=>{for(const l of String(d).split(/\r?\n/).filter(Boolean))answer?answer(l):lines.push(l);});eye.stderr.on('data',d=>console.error(String(d)));
 const word=()=>lines.length?Promise.resolve(lines.shift()):new Promise(r=>answer=l=>{answer=null;r(l);});assert.equal(await word(),'ready');
 let shots=0;const shot=async name=>{const f=path.join(work,`${++shots}-${name}.png`);eye.stdin.write(f+'\n');assert.equal(await word(),'done');return png(f);};
 const ratio=()=>run('return devicePixelRatio'),box=s=>run(`const r=$(${JSON.stringify(s)}).getBoundingClientRect(),d=devicePixelRatio;return {x:r.x*d,y:r.y*d,w:r.width*d,h:r.height*d}`);
 // The film is on the screen at this point and, unless it is paused, changes its colour.
 const runs=async(name,x,y,moving=true)=>{const seen=new Set();let c;for(let i=0;i<8;i++){c=(await shot(name)).at(x,y);assert(film_(c),`${name}: no picture at ${x|0},${y|0}: ${c}`);seen.add(which(c));if(moving?seen.size>1:i>3)break;await S(190);}assert.equal(seen.size,moving?2:1,name+': '+(moving?'stands still':'moves'));};
 await run(`await e.dbUpsertAppPlaylist({_id:'fixture-source',title:'Fixture',count:0,importDate:new Date().toISOString(),lastUsage:new Date().toISOString(),autoRefresh:false,favorites:[],recentlyViewed:[],serverUrl:'${origin}',username:'fixture',password:'fixture'});location.reload()`).catch(()=>{});await S(1500);
 await until("window.craftRouter&&$('[data-test-id=header-add-source]')");
 const open=async url=>{await run(`await craftRouter.navigateByUrl('/workspace/xtreams/fixture-source/'+${JSON.stringify(url)})`);};
 await run("window.updates=[];e.onEmbeddedMpvSessionUpdate(s=>{updates.push(s);if(updates.length>50)updates.shift()})");
 await open('vod');await until("(await e.dbGetContent('fixture-source','movie')).length",40000);await open('vod/1/1');
 const playing="updates.at(-1)?.status==='playing'&&updates.at(-1).positionSeconds>1",start=async(plays=true)=>{await until("$$('button').find(b=>b.offsetParent&&/^(play_arrow\\s*)?(Play|Resume|Continue|Start)/i.test(b.innerText))");await run("$$('button').find(b=>b.offsetParent&&/^(play_arrow\\s*)?(Play|Resume|Continue|Start)/i.test(b.innerText)).click()");if(plays){await until(playing,30000);await S(600);}};
 await start();
 const viewport='.player-shell__viewport',v=await box(viewport),player=await box('app-embedded-mpv-player');
 assert(Math.abs(player.x-v.x)<2&&Math.abs(player.w-v.w)<2,'The player fills its box: '+JSON.stringify([v,player]));
 const wake=()=>run("const r=$('app-embedded-mpv-player').getBoundingClientRect(),d=devicePixelRatio;for(const k of [90,120])craftPointer('move',(r.x+k)*d,(r.y+k)*d,0)");await wake();await S(500);
 const left=[v.x+v.w*.3,v.y+v.h*.35],bar=await box('.embedded-mpv-player__controls');assert(Math.abs(bar.x-v.x)<3&&Math.abs(bar.x+bar.w-v.x-v.w)<3&&Math.abs(bar.y+bar.h-v.y-v.h)<3,'The bar reaches both corners: '+JSON.stringify([v,bar]));
 {const c=await shot('corners');for(const x of [v.x-1,v.x+v.w-19])for(let i=0;i<20;i++)for(let k=0;k<20;k++){const p=c.at(x+i,v.y+v.h-19+k);assert(p[2]>34,'Dark line at a bottom corner: '+p);}}
 await runs('film',...left);
 // Tooltip of the copy button: complete, light and above the picture.
 const copy=await box('.player-shell__actions button'),d=await ratio();await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:(copy.x+copy.w/2)/d,y:(copy.y+copy.h/2)/d});
 await until("$('.mat-mdc-tooltip-surface')");await S(500);const tip=await box('.mat-mdc-tooltip-surface'),t=await shot('tooltip');
 for(const [x,y] of [[tip.x+6,tip.y+tip.h/2],[tip.x+tip.w-6,tip.y+tip.h/2],[tip.x+tip.w/2,tip.y+tip.h-3]]){const c=t.at(x,y);assert(!film_(c)&&!black(c),'Tooltip covered: '+c);}
 const h=await box('.player-shell__title');await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:(h.x+h.w*.6)/d,y:(h.y+h.h/2)/d});await S(1200);assert.equal(await run("return $$('.mat-mdc-tooltip-surface').length"),0,'No box for a title that is complete');
 // Our panels. The film goes on beside them and the panel is whole.
 const panel=async(name,button)=>{
  await run(`const b=${button};if(!b)throw Error('No button ${name}');b.click()`);await until("$('.craft-dialog[open]')");await S(700);
  await runs(name,...left);const p=await box('.craft-dialog[open]'),s=await shot(name);for(const x of [.03,.5,.97])for(const y of [.1,.45,.8]){const c=s.at(p.x+p.w*x,p.y+p.h*y);assert(!film_(c),`${name}: the film covers the panel at ${x},${y}`);}
  await run("$('.craft-dialog[open] header button').click()");await S(500);const c=[Math.min(p.x+p.w*.5,v.x+v.w*.95),v.y+v.h*.5];await runs(name+'-closed',...c);
 };
 await panel('picture-and-sound',"$$('.embedded-mpv-player__actions button').find(b=>/Picture and sound/i.test(b.ariaLabel||b.title))");
 await panel('subtitles',"$('.craft-cc')");
 // A paused film stays visible, beside the panel and after it closes.
 await run('await e.setEmbeddedMpvPaused(updates.at(-1).id,true)');await S(400);await run("$('.craft-cc').click()");await until("$('.craft-dialog[open]')");await S(700);await runs('paused',...left,false);
 await run("$('.craft-dialog[open] header button').click()");await S(500);await runs('paused-closed',v.x+v.w*.8,v.y+v.h*.5,false);await run('await e.setEmbeddedMpvPaused(updates.at(-1).id,false)');
 // Messages of the player itself lie above the dark picture.
 const seen=async(name,s)=>{await until('$('+JSON.stringify(s)+')?.getBoundingClientRect().width>5',40000);await S(700);const b=await box(s),p=await shot(name);let n=0;for(let x=0;x<b.w;x++)for(let y=0;y<b.h;y++)if(p.at(b.x+x,b.y+y).some(c=>c>90))n++;assert(n>20,name+' is hidden: '+n);};
 const leave=()=>run("$$('.player-shell__actions button').at(-1).click()");
 await leave();await S(500);await open('vod/1/2');await start(false);await seen('loading','.embedded-mpv-player__loader svg');for(const end of slow)end();slow=null;await leave();await S(500);
 await open('vod/1/3');await start(false);await seen('failed','.embedded-mpv-player__stalled button,.embedded-mpv-player__stalled p');
 // Series: the list of episodes stands beside the player.
 await run("$$('.player-shell__actions button').at(-1).click()");await S(500);await run('updates.length=0');await open('series/1/7');await start();await S(300);await runs('series',v.x+v.w*.2,v.y+v.h*.35);
 await run("$$('.player-shell__actions button').at(-1).click()");await S(500);
 // The small player of the full guide: the picture fills the box, the bar lies over it only while the mouse is there.
 await run('updates.length=0');await open('live');await until("$$('.category-item').length");await run("$$('.category-item')[0].click()");await until("$$('.channel-list-item').length");await run("$$('.channel-list-item')[0].click()");await until(playing,30000);
 await run("$$('button').find(b=>b.offsetParent&&b.ariaLabel==='Programme guide').click()");await until("/Close guide/.test(document.body.innerText)");await until("!$('.embedded-mpv-player__controls--visible')",15000);await S(1200);
 const g=await box('app-embedded-mpv-player'),pic=await box('.embedded-mpv-player__viewport');console.log('Small player',JSON.stringify([g,pic]));assert(g.w/await ratio()<320&&Math.abs(pic.h-g.h)<3,'The picture fills the small player');
 const mid=g.x+g.w/2;for(const k of [.1,.5,.9])await runs('guide',mid,g.y+g.h*k);
 await run("const r=$('app-embedded-mpv-player').getBoundingClientRect(),d=devicePixelRatio;for(const k of [40,60])craftPointer('move',(r.x+k)*d,(r.y+k)*d,0)");await until("$('.embedded-mpv-player__controls--visible')");await S(700);const low=await box('.embedded-mpv-player__controls'),withBar=await shot('guide-bar');assert(low.h<g.h*.4,'A low bar: '+low.h);assert(!film_(withBar.at(mid,low.y+low.h/2)),'The bar is visible');await runs('guide-beside-bar',mid,g.y+g.h*.4);
 await until("!$('.embedded-mpv-player__controls--visible')",15000);await S(800);await runs('guide-again',mid,g.y+g.h*.9);
 assert.deepEqual(errors,[]);const done=new Promise(r=>child.on('exit',r));eye.kill();await run('e.closeWindow()').catch(()=>{});assert.equal(await Promise.race([done,S(15000)]),0);console.log('Cover check passed',path.basename(work));
}
process.on('exit',()=>app?.kill());let app;
main().then(()=>process.exit(0),e=>{console.error(e);process.exit(1);});
