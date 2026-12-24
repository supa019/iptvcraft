'use strict';
// Screenshots for the README with invented content. Usage: node checks/readme-shots.cjs <main ZIP> <output folder> <desktop|devices>. Both parts can run side by side.
// Needs port 4334, Microsoft Edge, ffmpeg.exe and an interactive desktop.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),art=require('./readme-art.cjs');
const zip=path.resolve(process.argv[2]),out=path.resolve(process.argv[3]),part=process.argv[4],target=path.resolve(__dirname,'../target'),base=fs.mkdtempSync(path.join(target,'Demo ')),work=path.join(base,'Portable'),S=ms=>new Promise(r=>setTimeout(r,ms));
fs.mkdirSync(out,{recursive:true});console.log(path.basename(base));cp.execFileSync('C:/Windows/System32/tar.exe',['-xf',zip,'-C',base]);
const edge=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].map(p=>path.join(p,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
const hour=Math.floor(Date.now()/36e5)*3600,stamp=t=>new Date(t*1e3).toISOString().slice(0,19).replace('T',' '),b64=s=>Buffer.from(s).toString('base64');
const plot='When the harbor light goes dark on the longest night of the year, a retired map maker and a stubborn young sailor follow a trail of lanterns across the bay.';
let origin;
const file=(q,r,f,type)=>{const size=fs.statSync(f).size,m=/bytes=(\d+)-(\d*)/.exec(q.headers.range||''),a=m?+m[1]:0,b=m&&m[2]?+m[2]:size-1;r.writeHead(m?206:200,{'Content-Type':type,'Accept-Ranges':'bytes','Content-Length':b-a+1,...(m&&{'Content-Range':`bytes ${a}-${b}/${size}`})});if(q.method==='HEAD')return r.end();fs.createReadStream(f,{start:a,end:b}).on('error',()=>r.destroy()).pipe(r);};
const provider=http.createServer((q,r)=>{
 const u=new URL(q.url,'http://x'),p=u.searchParams,a=p.get('action'),json=v=>{r.setHeader('Content-Type','application/json');r.end(JSON.stringify(v));},pic=s=>{r.setHeader('Content-Type','image/svg+xml');r.setHeader('Access-Control-Allow-Origin','*');r.end(s);};
 let m=/^\/art\/(movie|series|channel|wide)\/(\d+)/.exec(u.pathname);
 if(m){const n=+m[2],x=m[1]==='series'?art.series[n-1]:m[1]==='channel'?art.channels[n-1]:art.movies[n-1];return pic(m[1]==='channel'?art.logo(x.seed,x.short):m[1]==='wide'?art.backdrop(x.seed,x.motif):art.poster(x.seed,x.title,x.motif));}
 if(/\.mp4$/.test(u.pathname))return file(q,r,path.join(base,'film.mp4'),'video/mp4');
 if(/\/\d+(\.ts)?$/.test(u.pathname))return file(q,r,path.join(base,'film.ts'),'video/mp2t');
 if(u.pathname!=='/player_api.php'){r.writeHead(404);return r.end();}
 if(!a||a==='get_account_info')return json({user_info:{auth:1,status:'Active',username:'demo',max_connections:'3',active_cons:'0',exp_date:String(hour+2e7),created_at:'1600000000',allowed_output_formats:['ts']},server_info:{url:'127.0.0.1',port:'80',server_protocol:'http',timezone:'UTC',time_now:stamp(Date.now()/1e3),timestamp_now:Math.floor(Date.now()/1e3)}});
 const cats=l=>json(l.map((n,i)=>({category_id:String(i+1),category_name:n,parent_id:0})));
 if(a==='get_vod_categories')return cats(['Adventure','Science fiction','Mystery','Family']);if(a==='get_series_categories')return json([{category_id:'31',category_name:'New episodes',parent_id:0}]);if(a==='get_live_categories')return json([{category_id:'21',category_name:'Home channels',parent_id:0}]);
 const pictures=x=>({stream_icon:`${origin}/art/movie/${x.id}.svg`,rating:String(x.rating),rating_5based:x.rating/2});
 if(a==='get_vod_streams')return json(art.movies.filter(x=>!p.get('category_id')||x.category==p.get('category_id')).map(x=>({num:x.id,name:x.title,stream_type:'movie',stream_id:x.id,category_id:String(x.category),added:String(1.75e9-x.id*1e5),container_extension:'mp4',...pictures(x)})));
 if(a==='get_vod_info'){const x=art.movies[p.get('vod_id')-1];return json({info:{name:x.title,movie_image:`${origin}/art/movie/${x.id}.svg`,backdrop_path:[`${origin}/art/wide/${x.id}.svg`],genre:'Adventure, Drama',plot,cast:'Mara Ellwood, Tobias Finch, Ines Calloway',director:'Jonah Reed',releasedate:x.year+'-05-14',rating:String(x.rating),duration_secs:6720,duration:'01:52:00'},movie_data:{stream_id:x.id,name:x.title,category_id:String(x.category),container_extension:'mp4'}});}
 if(a==='get_series')return json(art.series.map(x=>({num:x.id,name:x.title,series_id:x.id,category_id:'31',cover:`${origin}/art/series/${x.id}.svg`,rating:'7.8',rating_5based:3.9,last_modified:String(1.75e9-x.id*1e5),plot})));
 if(a==='get_live_streams')return json(art.channels.map(x=>({num:x.id,name:x.name,stream_type:'live',stream_id:x.id,stream_icon:`${origin}/art/channel/${x.id}.svg`,epg_channel_id:'c'+x.id,added:'1700000000',category_id:'21',custom_sid:'',tv_archive:0,direct_source:'',tv_archive_duration:0})));
 if(a==='get_short_epg'||a==='get_simple_data_table'){const n=+p.get('stream_id'),list=art.shows[(n-1)%10],all=[];let t=hour-5*3600;for(let i=0;t<hour+10*3600;i++){const d=[60,30,60,90,30,60][(i*3+n)%6]*60;all.push({id:String(i+1),epg_id:String(n),title:b64(list[(i+n)%8]),lang:'en',start:stamp(t),end:stamp(t+d),description:b64('Tonight on '+art.channels[n-1].name+'.'),channel_id:'c'+n,start_timestamp:t,stop_timestamp:t+d});t+=d;}return json({epg_listings:a==='get_short_epg'?all.filter(e=>e.stop_timestamp>Date.now()/1e3):all});}
 return json([]);
});
const free=()=>new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
async function attach(port,match,child){
 let page;for(let i=0;i<400&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&match(p.url));}catch{}if(!page)await S(50);}if(!page)throw Error('No page');
 const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((a,b)=>{ws.onopen=a;ws.onerror=b;});let id=0;const wait=new Map();ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});await send('Runtime.enable');await send('Page.enable');
 const run=async code=>{const {result:r}=await Promise.race([S(20000).then(()=>{throw Error('No answer')}),send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron,$=s=>document.querySelector(s),$$=s=>[...document.querySelectorAll(s)];${code}})()`,awaitPromise:true,returnByValue:true,userGesture:true})]);if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||'page');return r.result.value;};
 const shot=async name=>{const r=await send('Page.captureScreenshot',{format:'png'});fs.writeFileSync(path.join(out,name+'.png'),Buffer.from(r.result.data,'base64'));console.log(name);};
 const until=async(what,ms=30000)=>{const end=Date.now()+ms;for(;;){const v=await run('return '+what).catch(()=>0);if(v)return v;if(Date.now()>end){await shot('failed').catch(()=>{});throw Error('Timed out: '+what+'\n'+(await run('return location.href+"\\n"+document.body.innerText').catch(()=>'')).slice(0,900));}await S(100);}};
 return {child,send,run,shot,until};
}
const pictures="[...document.images].filter(i=>i.checkVisibility()&&i.getBoundingClientRect().top<innerHeight).every(i=>i.complete)";
let app,device,eye;
async function main(){
 // A calm drawn film.
 if(part==='desktop'){
 fs.writeFileSync(path.join(base,'film.svg'),art.backdrop(1,'lighthouse'));
 cp.execFileSync(edge,['--headless=new','--hide-scrollbars','--window-size=1920,1080','--user-data-dir='+path.join(base,'Draw'),'--screenshot='+path.join(base,'film.png'),'file:///'+path.join(base,'film.svg').replaceAll('\\','/')],{stdio:'ignore'});
 for(const [name,extra] of [['film.mp4',['-movflags','+faststart']],['film.ts',[]]])cp.execFileSync('ffmpeg.exe',['-v','error','-loop','1','-framerate','10','-i',path.join(base,'film.png'),'-f','lavfi','-i','anullsrc=r=48000:cl=stereo','-t','600','-vf','scale=1280:720','-c:v','libx264','-preset','ultrafast','-tune','stillimage','-pix_fmt','yuv420p','-g','20','-c:a','aac','-b:a','32k',...extra,path.join(base,name)],{windowsHide:true});}
 origin=await new Promise(r=>provider.listen(0,'127.0.0.1',()=>r('http://127.0.0.1:'+provider.address().port)));
 const port=await free(),env={...process.env,IPTVCRAFT_LOCAL_ONLY:'1',IPTVCRAFT_PROXY_ALLOW_PRIVATE_NETWORKS:'true',WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port};
 app=await attach(port,u=>u.includes('tauri.localhost'),cp.spawn(path.join(work,'IPTVCraft.exe'),[],{cwd:work,stdio:'ignore',env}));
 await app.until("typeof e?.dbAddFavorite==='function'&&$('[data-test-id=header-add-source]')");
 eye=cp.spawn('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'window-shot.ps1'),String(app.child.pid)],{windowsHide:true});let answer;const lines=[];eye.stdout.on('data',d=>{for(const l of String(d).split(/\r?\n/).filter(Boolean))answer?answer(l):lines.push(l);});const word=()=>lines.length?Promise.resolve(lines.shift()):new Promise(r=>answer=l=>{answer=null;r(l);});await word();
 const screen=async name=>{eye.stdin.write(path.join(out,name+'.png')+'\n');await word();console.log(name);};
 const press=t=>app.run(`$$('mat-dialog-container button').filter(b=>b.offsetParent&&b.innerText.includes(${JSON.stringify(t)})).at(-1).click()`);
 await app.run("$('[data-test-id=header-add-source]').click()");await app.until("$('mat-dialog-container')");await S(300);if(!await app.run("return !!$('mat-dialog-container [formcontrolname=serverUrl]')"))await press('Xtream credentials');await app.until("$('mat-dialog-container [formcontrolname=serverUrl]')");
 for(const [k,v] of Object.entries({title:'Demo library',serverUrl:origin,username:'demo',password:'demo'}))await app.run(`const i=$('mat-dialog-container [formcontrolname=${k}]');i.value=${JSON.stringify(v)};i.dispatchEvent(new Event('input',{bubbles:true}))`);await S(100);await press('Add source');
 const id=await app.until("(await e.dbGetAppPlaylists()).find(p=>p.title==='Demo library')?._id");for(const [t,n] of [['movie',20],['series',8],['live',10]])await app.until(`(await e.dbGetContent('${id}','${t}')).length===${n}`,40000);
 await app.run(`const m=await e.dbGetContent('${id}','movie'),l=await e.dbGetContent('${id}','live'),of=(l,n)=>l.find(c=>c.xtream_id===n).id;for(const n of [3,5,13,1])await e.dbAddFavorite(of(m,n),'${id}');for(const n of [1,3,6])await e.dbAddFavorite(of(l,n),'${id}');for(const [n,s] of [[12,900],[5,4100],[3,2600],[1,95]]){await e.dbAddRecentItem(of(m,n),'${id}');await e.dbSavePlaybackPosition('${id}',{contentXtreamId:n,contentType:'vod',positionSeconds:s,durationSeconds:6720});}location.reload()`).catch(()=>{});await S(2500);
 await app.until("window.craftRouter&&$('[data-test-id=header-add-source]')");const go=async(url,ready)=>{await app.run(`await craftRouter.navigateByUrl(${JSON.stringify(url)})`);if(ready)await app.until(ready);await S(900);await app.until(pictures);await app.run('document.activeElement?.blur()');await S(500);},x='/workspace/xtreams/'+id;
 await S(1500);await app.until(pictures);await S(800);if(part==='desktop'){await go('/workspace/dashboard',"/Continue watching/.test(document.body.innerText)");await S(1000);await app.shot('dashboard');
 await go(x+'/vod');await app.shot('movies');
 await go(x+'/vod/1/1',"/Clockmaker|map maker/.test(document.body.innerText)");await app.shot('details');
 const button="$$('button').find(b=>b.offsetParent&&/^(play_arrow\\s*)?(Play|Resume|Continue|Start)/i.test(b.innerText))";
 await app.run("window.updates=[];e.onEmbeddedMpvSessionUpdate(s=>{updates.push(s);if(updates.length>50)updates.shift()})");
 await app.run('document.activeElement?.blur()');await app.until(button);await app.run(button+'.click()');await app.until("updates.at(-1)?.status==='playing'",40000);await S(2500);
 await app.run("$$('.embedded-mpv-player__actions button').find(b=>/Picture and sound/i.test(b.ariaLabel||b.title)).click()");await app.until("$('.craft-dialog[open]')");await S(900);await screen('player');await app.run("$('.craft-dialog[open] header button').click()");await S(300);
 await app.run("$$('.player-shell__actions button').at(-1).click()");await S(700);
 await go(x+'/live',"$$('.category-item').length");await app.run("$$('.category-item')[0].click()");await app.until("$$('.channel-list-item').length");await app.run('updates.length=0');await app.run("$$('.channel-list-item')[0].click()");await app.until("updates.at(-1)?.status==='playing'",40000).catch(e=>console.log(String(e).slice(0,300)));await S(3500);await screen('live');
 const grid="$$('button').find(b=>b.offsetParent&&/full guide|multi.?epg|programme guide|TV guide|all channels guide/i.test((b.ariaLabel||'')+b.title+b.innerText))";
 console.log(await app.run("return $$('button').filter(b=>b.offsetParent).map(b=>b.ariaLabel||b.innerText.trim()).join(' | ').slice(0,1500)"));
 if(await app.run('return !!'+grid)){await app.run(grid+'.click()');await S(6000);await screen('guide');await app.run("$$('button').find(b=>/Close guide/.test(b.innerText))?.click()");await S(500);}
 return;}
 // The same library on emulated devices.
 await app.run('await e.hostedServerControl({start:true})');await app.until("(await e.hostedServerControl('status')).state==='running'",40000);const code=await app.run('return await e.hostedServerAccessCode()');await S(4000);
 const dp=await free();device=await attach(dp,u=>u.startsWith('http://127.0.0.1:4334'),cp.spawn(edge,['--headless=new','--no-first-run','--window-size=1280,900','--user-data-dir='+path.join(base,'Device'),'--remote-debugging-port='+dp,'http://127.0.0.1:4334/'],{stdio:'ignore'}));
 const d=device;await d.until("$('a[href=\"/workspace/settings/server\"]')");await d.run("$('a[href=\"/workspace/settings/server\"]').click()");await d.until("$('[data-test-id=source-server-token]')");await S(300);await d.run(`const i=$('[data-test-id=source-server-token]');i.value=${JSON.stringify(code)};i.dispatchEvent(new Event('input',{bubbles:true}))`);await d.until("$('[data-test-id=source-server-connect]').disabled===false");await d.run("$('[data-test-id=source-server-connect]').click()").catch(()=>{});await S(2500);
 await d.until("$('a[href=\"/workspace/sources\"]')");await d.run("$('a[href=\"/workspace/sources\"]').click()");await d.until("/Demo library/.test(document.body.innerText)");await S(4000);
 for(const [name,agent,platform,w,h,scale] of [['tablet','Mozilla/5.0 (iPad; CPU OS 26_1 like Mac OS X) AppleWebKit/605.1.15','iPad',1180,820,2],['phone','Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15','iPhone',393,852,3]]){
  await d.send('Emulation.setUserAgentOverride',{userAgent:agent,platform});await d.send('Emulation.setDeviceMetricsOverride',{width:w,height:h,deviceScaleFactor:scale,mobile:true});await d.send('Emulation.setTouchEmulationEnabled',{enabled:true});
  await d.run("location.href='/workspace/dashboard'").catch(()=>{});await S(5000);await d.until(pictures);await d.shot(name+'-home');
  const vod="$$('a[href*=\"/workspace/xtreams/\"][href$=\"/vod\"]').at(0)";await d.until(vod).then(()=>d.run(vod+'.click()'));await S(3500);await d.until(pictures);await d.shot(name+'-movies');
 }
}
main().then(()=>0,e=>{console.error(e.stack);return 1;}).then(async c=>{eye?.kill();if(device){await Promise.race([device.send('Browser.close'),S(3000)]);await S(800);device.child.kill();}if(app){const done=new Promise(r=>app.child.on('exit',r));await app.run('e.closeWindow()').catch(()=>{});await Promise.race([done,S(12000)]);if(app.child.exitCode===null)app.child.kill();}provider.closeAllConnections();provider.close();process.exit(c);});
