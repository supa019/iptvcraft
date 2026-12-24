'use strict';
// End-to-end check of the finished ZIP with synthetic data, also with a changed MPV library.
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process'),crypto=require('node:crypto'),assert=require('node:assert/strict');
const label=process.argv[2],rel=path.resolve('../IPTVCraft_'+label);
const root=fs.mkdtempSync(path.resolve('target')+'/Candidate 東京 '),base=path.join(root,'Portable'),exe=path.join(base,'IPTVCraft.exe');
console.log(path.basename(root));
const wait=ms=>new Promise(r=>setTimeout(r,ms)),hash=b=>crypto.createHash('sha256').update(b).digest('hex');
const walk=d=>fs.readdirSync(d,{recursive:true,withFileTypes:true}).filter(e=>e.isFile()).map(e=>path.relative(d,path.join(e.parentPath,e.name)).replaceAll('\\','/')).sort();
// Only Windows folders on PATH, so nothing can come from the toolchain.
const W=process.env.SystemRoot,clean={...Object.fromEntries(Object.entries(process.env).filter(([k])=>!/^(PATH|IPTV|WEBVIEW2|ELECTRON|NODE|CARGO|RUST|MPV|VLC)/i.test(k))),PATH:[W+'\\System32',W,W+'\\System32\\WindowsPowerShell\\v1.0'].join(';')};
const ps=(args,extra={})=>cp.spawnSync('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass',...args],{encoding:'utf8',windowsHide:true,timeout:120000,env:{...clean,...extra}});
const maintain=(args,code=0)=>{const r=cp.spawnSync(exe,args,{encoding:'utf8',windowsHide:true,timeout:60000,env:clean});assert.equal(r.status,code,args.join(' ')+r.stderr);return r.stdout.trim();};
const passed=[],done=n=>{passed.push(n);console.log('OK',n);};
async function attach(port){
 for(let i=0;i<200;i++){
  try{
   const page=(await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page'&&!p.url.startsWith('devtools'));
   if(page){
    const ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((ok,no)=>{ws.onopen=ok;ws.onerror=no;});
    let id=0;const open=new Map();ws.onmessage=e=>{const m=JSON.parse(e.data);open.get(m.id)?.(m);open.delete(m.id);};
    return {close:()=>ws.close(),run:expression=>new Promise((ok,no)=>{open.set(++id,m=>m.result?.exceptionDetails||m.error?no(Error(JSON.stringify(m).slice(0,600))):ok(m.result.result.value));ws.send(JSON.stringify({id,method:'Runtime.evaluate',params:{expression,awaitPromise:true,returnByValue:true}}));})};
   }
  }catch{}
  await wait(100);
 }
 throw Error('No debug page');
}
let port=9420;
async function session(file,args,env,ready,fn){
 const p=port++,child=cp.spawn(file,[...args,...(env.electron?['--remote-debugging-port='+p]:[])],{cwd:path.dirname(file),stdio:'ignore',env:{...clean,...env.vars,...(env.electron?{}:{WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+p+(env.flags||'')})}});
 let page;
 try{
  page=await attach(p);
  for(let i=0;!await page.run(ready).catch(()=>false);i++){assert(i<200,'not ready');await wait(100);}
  await fn(page,child);
 }finally{
  page?.close();
  ps(['-Command',`[void](Get-Process -Id ${child.pid} -ErrorAction SilentlyContinue).CloseMainWindow()`]);
  for(let i=1;i<=200&&child.exitCode===null;i++){
   await wait(100);
   if(i%40===0&&child.exitCode===null){console.log('Close repeated',env.electron?'Electron':'Tauri');assert(env.electron,'Tauri ignored close');ps(['-Command',`[void](Get-Process -Id ${child.pid} -ErrorAction SilentlyContinue).CloseMainWindow()`]);}
  }
  if(child.exitCode===null){child.kill();throw Error('Did not close');}
 }
 assert.equal(child.exitCode,0);
}
const T='!!window.electron?.dbGetAppPlaylists&&!!document.querySelector("app-root[ng-version]")';
const tauri=(fn,env={},args=[])=>session(exe,args,env,T,fn);
async function main(){
 // Archives
 const sums=fs.readFileSync(rel+'/SHA256SUMS.txt','utf8').trim().split('\n').map(x=>x.split('  '));assert(sums.length);
 for(const [h,n] of sums)assert.equal(hash(fs.readFileSync(path.join(rel,n))),h);
 const mainZip=path.join(rel,`IPTVCraft_${label}_x64.zip`);assert(sums.some(x=>path.join(rel,x[1])===mainZip));
 const extract=z=>cp.execFileSync('tar.exe',['-xf',z],{cwd:root,windowsHide:true});
 extract(mainZip);
 const names=walk(base);assert(!names.some(n=>/import|rollback/i.test(n)));for(const n of ['Read me.txt','Notices/Components.txt'])assert(!/\bolder\b|add-on|Electron/i.test(fs.readFileSync(path.join(base,n),'utf8')),n);
 const listed=fs.readFileSync(base+'/Manifest.tsv','utf8').trim().split('\n').map(x=>x.split('\t')[2]);
 assert.deepEqual(names.filter(n=>n!=='Manifest.tsv'),listed.sort());
 for(const n of names)assert(!/(^|\/)(Data|Profiles|Diagnostics|WebView2|checks|toolchain)\/|\.(db|db-wal|pem|key|pfx|dpapi|log|jsonl|pdb|bak)$|debug\.log/i.test(n),n);
 for(const n of names.filter(n=>/\.(txt|cmd|ps1|json|cjs|js|tsv|html)$/.test(n))){const t=fs.readFileSync(path.join(base,n),'latin1');assert(!/D:[\\/]Codex/i.test(t)&&!t.toLowerCase().includes(require('node:os').userInfo().username.toLowerCase()),'local path in '+n);}
 const leaked=fs.readFileSync(exe).toString('latin1').match(/[A-Z]:\\(?:Codex|Users)\\[^\0\n"]{0,60}/gi)||[];
 done('membership and hashes');
 assert.equal(leaked.length,0,'local paths in the shell '+leaked[0]);
 const verify=()=>ps(['-File',base+'/Tools/verify.ps1']);
 let r=verify();assert.equal(r.status,0,r.stdout+r.stderr);console.log(r.stdout.trim());
 const pe=fs.readFileSync(exe);assert.equal(pe.readUInt16LE(pe.readUInt32LE(60)+92),2);
 done('verify tool and windowed executable');
 maintain(['--verify-runtime','--complete']);
 // Missing WebView2, started the way Explorer starts it: no console and no pipes.
 const empty=path.join(root,'empty');fs.mkdirSync(empty);
 r=ps(['-Command',`Add-Type -Namespace X -Name K -MemberDefinition '[DllImport("kernel32.dll")]public static extern bool FreeConsole();[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindowEx(IntPtr p,IntPtr a,string c,string t);[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern int GetWindowText(IntPtr h,System.Text.StringBuilder s,int n);';
$o=New-Object IO.StreamWriter('${root}\\dialog.txt');[void][X.K]::FreeConsole();
$p=Start-Process -FilePath '${exe}' -PassThru;$h=[IntPtr]::Zero
for($i=0;$i -lt 100 -and $h -eq 0;$i++){Start-Sleep -Milliseconds 100;$p.Refresh();$h=$p.MainWindowHandle}
$c=[X.K]::FindWindowEx($h,[IntPtr]::Zero,'Static',[NullString]::Value);$c=[X.K]::FindWindowEx($h,$c,'Static',[NullString]::Value)
$s=New-Object Text.StringBuilder 300;[void][X.K]::GetWindowText($c,$s,300);$o.Write($s.ToString())
[void]$p.CloseMainWindow();if($p.WaitForExit(5000)){$o.Write('|'+$p.ExitCode)}else{$p.Kill();$o.Write('|killed')};$o.Close()`],{WEBVIEW2_BROWSER_EXECUTABLE_FOLDER:empty});
 assert.match(fs.readFileSync(root+'/dialog.txt','utf8'),/^WebView2 Runtime unavailable.*\|1$/,r.stderr);
 done('missing WebView2 shows a message');
 // The complete feature run uses the fresh extraction, then its data is removed.
 fs.rmSync(base+'/Data',{recursive:true,force:true,maxRetries:20,retryDelay:250});
 const full=cp.spawnSync(process.execPath,[path.join(__dirname,'full.cjs'),base],{encoding:'utf8',windowsHide:true,timeout:150000});
 assert.equal(full.status,0,full.stdout+full.stderr);console.log(full.stdout.trim());
 fs.rmSync(base+'/Data',{recursive:true,maxRetries:20,retryDelay:250});fs.rmSync(base+'/clip.ts');
 done('Xtream, M3U, guide, players, recording, downloads, hosting, restart and recovery');
 // Offline: every browser request is sent to a closed proxy port.
 await tauri(async (p,child)=>{
  let text='';for(let i=0;i<100&&!text.includes('Welcome to IPTVCraft');i++){text=await p.run('document.body.innerText');await wait(100);}
  assert.match(text,/Welcome to IPTVCraft/);assert(!/IPTVnator/.test(text));
  const net=ps(['-Command',`$ids=@(${child.pid});$a=Get-CimInstance Win32_Process -Property ParentProcessId,ProcessId;do{$n=$ids.Count;foreach($r in $a){if($r.ParentProcessId -in $ids -and $r.ProcessId -notin $ids){$ids+=$r.ProcessId}}}while($n -ne $ids.Count);@(Get-NetTCPConnection -ErrorAction SilentlyContinue|Where-Object{$_.OwningProcess -in $ids -and $_.RemoteAddress -notmatch '^(127\\.|0\\.0\\.0\\.0|::)'}).Count`]);
  assert.equal(net.stdout.trim(),'0','external connections');
 },{flags:' --proxy-server=http://127.0.0.1:9'});
 done('offline first launch as a standard user');
 // Media, players and hosting
 const clip=cp.execFileSync('ffmpeg.exe',['-v','error','-f','lavfi','-i','testsrc2=d=30:s=320x180:r=15','-f','lavfi','-i','sine=d=30','-af','volume=0.02','-c:v','libx264','-preset','ultrafast','-pix_fmt','yuv420p','-c:a','aac','-f','mpegts','pipe:1'],{windowsHide:true,maxBuffer:4e7});
 const server=require('node:http').createServer((q,s)=>q.url==='/list.m3u'?s.end(`#EXTM3U\n#EXTINF:-1 group-title="Test",Québec 東京\nhttp://${q.headers.host}/a.ts\n`):q.url==='/a.ts'?(s.writeHead(200,{'Content-Type':'video/mp2t','Content-Length':clip.length}),s.end(clip)):(s.writeHead(404),s.end()));
 await new Promise(ok=>server.listen(0,'127.0.0.1',ok));
 const url='http://127.0.0.1:'+server.address().port;
 // Open the source and channel through the visible screens.
 const play=async p=>{
  const click=t=>p.run(`(()=>{const n=[...document.querySelectorAll('a,button,.channel-list-item,[role=button]')].filter(n=>n.offsetParent&&n.innerText.includes('${t}')).at(-1);if(!n)return false;n.click();return true})()`);
  const until=async(f,label)=>{for(let i=0;i<150;i++){if(await f().catch(()=>0))return;await wait(100);}throw Error(label+'\n'+(await p.run('document.body.innerText')).slice(0,500));};
  await p.run("(window.updates=[],window.electron.onEmbeddedMpvSessionUpdate(s=>window.updates.push(s)),1)");
  if(!await p.run("/Québec 東京/.test(document.body.innerText)"))await until(()=>click('Ancienne 東京'),'source');
  await until(()=>click('Québec 東京'),'channel');await until(()=>p.run('window.updates.at(-1)?.positionSeconds>1'),'embedded playback');
 };
 try{
  const list={_id:'old-1',title:'Ancienne 東京',filename:'old.m3u',count:1,importDate:'2026-01-01T00:00:00.000Z',lastUsage:'2026-01-01T00:00:00.000Z',autoRefresh:false,url:url+'/list.m3u',playlist:{header:{attrs:{},raw:'#EXTM3U'},items:[{id:'c1',name:'Québec 東京',url:url+'/a.ts',group:{title:'Test'},tvg:{id:'',name:'',url:'',logo:'',rec:''},http:{referrer:'','user-agent':''},radio:'false'}]},favorites:[]};
  const fill=p=>p.run(`window.electron.dbUpsertAppPlaylist(${JSON.stringify(list)}).then(()=>{localStorage.setItem('fixture','東京');return 1})`);
  await tauri(async p=>{await fill(p);await wait(1500);});
  const seen=()=>tauri(async p=>{
   assert.equal((await p.run('window.electron.dbGetAppPlaylists()')).length,1);
   assert.equal(await p.run("localStorage.getItem('fixture')"),'東京');
   await play(p);
  });
  await seen();done('library stays after a restart and plays');
  // Another MPV library: the same one with a changed byte that no code uses.
  const mpv=base+'/Runtime/MPV/libmpv-2.dll',first=fs.readFileSync(mpv),mine=Buffer.from(first);assert(mine.subarray(64,128).includes('DOS mode'));mine[mine.indexOf('DOS mode')]=88;
  const allow=(code,text)=>{const r=ps(['-File',base+'/Tools/own-mpv.ps1','-Yes']);assert.equal(r.status,code,r.stdout+r.stderr);assert.match(r.stdout,text);};
  allow(0,/original MPV library/);
  fs.writeFileSync(mpv,'text');allow(1,/not a library/);
  fs.writeFileSync(mpv,mine);maintain(['--verify-runtime'],1);r=verify();assert.equal(r.status,1);assert.match(r.stdout,/Changed Runtime\/MPV\/libmpv-2.dll/);
  allow(0,/now uses your MPV/);maintain(['--verify-runtime']);r=verify();assert.equal(r.status,0,r.stdout);assert.match(r.stdout,/Your own MPV library/);
  await seen();
  fs.writeFileSync(root+'/clip.ts',clip);assert.equal(cp.spawnSync(base+'/Runtime/MPV/mpv.exe',['--ao=null','--end=1',root+'/clip.ts'],{windowsHide:true,env:clean,timeout:30000}).status,0,'mpv.exe with the own library');maintain(['--verify-runtime']);
  mine[mine.length-1]^=1;fs.writeFileSync(mpv,mine);maintain(['--verify-runtime'],1);
  fs.writeFileSync(mpv,first);allow(0,/original MPV library/);assert(!fs.existsSync(base+'/Runtime/own-mpv.txt'));
  done('own MPV library refused, allowed, played, and refused again after another change');
  // Backup and undo
  const own=['--profile','Test'],count=async()=>{let n;await tauri(async p=>{n=await p.run(`window.electron.dbGetAppPlaylists().then(c=>c.length)`);},{},own);return n;};
  await tauri(async p=>{await fill(p);await wait(1500);},{},own);
  const backup=maintain([...own,'--backup']);assert.match(backup,/^backup-\d+$/);
  maintain([...own,'--reset-confirmed']);assert.equal(await count(),0);
  maintain([...own,'--rollback']);assert.equal(await count(),1);
  maintain([...own,'--reset-confirmed']);maintain([...own,'--restore',backup]);assert.equal(await count(),1);
  done('backup, reset, rollback and restore');
 }finally{server.closeAllConnections();server.close();}
 r=verify();assert.equal(r.status,0,r.stdout);
 fs.appendFileSync(base+'/Read me.txt','x');r=verify();assert.equal(r.status,1);assert.match(r.stdout,/Changed Read me/);
 done('runtime unchanged after use and tampering detected');
 fs.writeFileSync(`checks/p16-${label.split('_')[1]||label}-candidate.json`,JSON.stringify({label,utc:new Date().toISOString(),sums:Object.fromEntries(sums.map(x=>[x[1],x[0]])),passed},null,2)+'\n');
 console.log('Candidate checks passed',passed.length);
}
main().catch(e=>{console.error(e.stack);process.exitCode=1;});
