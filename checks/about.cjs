'use strict';
// The tip button on the About page of the PC and of a device. node checks/about.cjs <main ZIP> [--open]. --open really opens the page in the browser of this PC.
// Needs port 4334 and Microsoft Edge. Pictures go to target/About.
const fs=require('node:fs'),path=require('node:path'),http=require('node:http'),cp=require('node:child_process'),assert=require('node:assert/strict');
const target=path.resolve(__dirname,'../target'),out=path.join(target,'About'),base=fs.mkdtempSync(path.join(target,'About test ')),work=path.join(base,'Portable'),S=ms=>new Promise(r=>setTimeout(r,ms));
fs.mkdirSync(out,{recursive:true});cp.execFileSync('C:/Windows/System32/tar.exe',['-xf',path.resolve(process.argv[2]),'-C',base]);
const edge=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].map(p=>path.join(p,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
const free=()=>new Promise(r=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const p=s.address().port;s.close(()=>r(p));});});
async function attach(port,match,child){
 let page;for(let i=0;i<400&&!page;i++){try{page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&match(p.url));}catch{}if(!page)await S(50);}if(!page)throw Error('No page');
 const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((a,b)=>{ws.onopen=a;ws.onerror=b;});let id=0;const wait=new Map();ws.onmessage=e=>{const m=JSON.parse(e.data);if(m.id){wait.get(m.id)(m);wait.delete(m.id);}};
 const send=(method,params={})=>new Promise(r=>{wait.set(++id,r);ws.send(JSON.stringify({id,method,params}));});
 const run=async code=>{const {result:r}=await Promise.race([S(20000).then(()=>{throw Error('No answer')}),send('Runtime.evaluate',{expression:`(async()=>{const e=window.electron,$=s=>document.querySelector(s);${code}})()`,awaitPromise:true,returnByValue:true,userGesture:true})]);if(r.exceptionDetails)throw Error(JSON.stringify(r.exceptionDetails).slice(0,400));return r.result.value;};
 const until=async(what,ms=30000)=>{for(const end=Date.now()+ms;;){const v=await run('return '+what).catch(()=>0);if(v)return v;if(Date.now()>end)throw Error('Timed out: '+what+'\n'+await run('return location.href+document.body.innerText').catch(()=>''));await S(100);}};
 const shot=async name=>{const r=await send('Page.captureScreenshot',{format:'png'});fs.writeFileSync(path.join(out,name+'.png'),Buffer.from(r.result.data,'base64'));};
 return {child,send,run,until,shot};
}
const look=async(p,name)=>{
 await p.until("$('[data-test-id=craft-kofi]')");await p.run("$('[data-test-id=craft-kofi]').scrollIntoView({block:'center'})");await S(700);
 const a=await p.run("const a=$('[data-test-id=craft-kofi]'),b=a.getBoundingClientRect(),r=a.closest('.setting-item').getBoundingClientRect();return {href:a.href,target:a.target,rel:a.rel,text:a.innerText.trim(),mask:getComputedStyle(a,'::before').maskImage.startsWith('url'),inside:b.left>=r.left&&b.right<=r.right&&b.right<=innerWidth,h:b.height,old:/4gray/.test(document.body.innerHTML)}");
 await p.shot(name);assert.deepEqual({...a,h:0},{href:'https://ko-fi.com/supa019',target:'_blank',rel:'noreferrer noopener',text:'Support me on Ko-fi',mask:true,inside:true,h:0,old:false},name);assert(a.h>=36&&a.h<60,name+' height '+a.h);console.log('OK',name);
};
let app,device;
(async()=>{
 const port=await free();
 app=await attach(port,u=>u.includes('tauri.localhost'),cp.spawn(path.join(work,'IPTVCraft.exe'),[],{cwd:work,stdio:'ignore',env:{...process.env,IPTVCRAFT_LOCAL_ONLY:'1',WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port}}));
 await app.until("window.craftRouter&&typeof e?.dbAddFavorite==='function'&&$('[data-test-id=header-add-source]')");
 await app.run("await craftRouter.navigateByUrl('/workspace/settings/about')");await look(app,'pc');
 const at=await app.run('return location.href');
 // Any other address stays closed.
 await app.run("window.open('https://example.invalid/')");
 if(process.argv.includes('--open')){await app.run("$('[data-test-id=craft-kofi]').click()");await S(5000);}
 assert.equal(await app.run('return location.href'),at);
 const pages=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).filter(p=>p.type==='page');assert.equal(pages.length,1,'extra window');console.log('OK no window inside the app');
 await app.run('await e.hostedServerControl({start:true})');await app.until("(await e.hostedServerControl('status')).state==='running'",40000);
 const dp=await free();device=await attach(dp,u=>u.startsWith('http://127.0.0.1:4334'),cp.spawn(edge,['--headless=new','--no-first-run','--window-size=1280,900','--user-data-dir='+path.join(base,'Device'),'--remote-debugging-port='+dp,'http://127.0.0.1:4334/workspace/settings/about'],{stdio:'ignore'}));
 await look(device,'browser');
 await device.send('Emulation.setDeviceMetricsOverride',{width:393,height:852,deviceScaleFactor:3,mobile:true});await S(500);await look(device,'phone');
})().then(()=>0,e=>{console.error(e.stack);return 1;}).then(async c=>{
 if(device){await Promise.race([device.send('Browser.close'),S(3000)]);await S(800);device.child.kill();}
 if(app){const done=new Promise(r=>app.child.on('exit',r));await app.run('e.closeWindow()').catch(()=>{});await Promise.race([done,S(12000)]);if(app.child.exitCode===null)app.child.kill();}
 if(!c)fs.rmSync(base,{recursive:true,maxRetries:20,retryDelay:250});process.exit(c);
});
