'use strict';
// Installs, updates and removes the finished installer for this Windows account in a disposable folder. node checks/setup.cjs v0.0.1
// It uses the real Start menu, desktop and list of apps, so it stops if IPTVCraft is installed already.
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process'),crypto=require('node:crypto'),assert=require('node:assert/strict');
process.chdir(path.join(__dirname,'..'));
const label=process.argv[2],setup=path.resolve('..','IPTVCraft_'+label,`IPTVCraft_${label}_x64_setup.exe`);
const root=fs.mkdtempSync(path.resolve('target')+'/Setup test 東京 '),dir=path.join(root,'My apps & more','IPTVCraft'),shots=path.join(root,'Windows');fs.mkdirSync(path.dirname(dir));fs.mkdirSync(shots);
const wait=ms=>new Promise(r=>setTimeout(r,ms)),KEY='HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\IPTVCraft';
const ps=(script,extra={})=>{const r=cp.spawnSync('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-Command','[Console]::OutputEncoding=[Text.Encoding]::UTF8;'+script],{encoding:'utf8',windowsHide:true,timeout:60000,env:{...process.env,...extra}});return (r.stdout+(r.stderr?'\nERR '+r.stderr:'')).trim();};
const key=()=>cp.spawnSync('reg.exe',['query',KEY],{encoding:'utf8',windowsHide:true}).status===0;
const [menu,desk]=ps('[Environment]::GetFolderPath("Programs");[Environment]::GetFolderPath("Desktop")').split(/\r?\n/);
const links=()=>[menu,desk].flatMap(d=>['IPTVCraft.lnk','IPTVCraft (installed).lnk'].map(n=>path.join(d,n))).filter(f=>fs.existsSync(f));
assert(!key()&&!links().length,'IPTVCraft is installed on this PC');
const run=(file,args)=>cp.spawnSync(file,args,{windowsHide:true,timeout:120000}).status;
const install=(to=dir,...more)=>run(setup,['/S','/D='+to,...more]);
const gone=async f=>{for(let i=0;i<100&&fs.existsSync(f);i++)await wait(100);return !fs.existsSync(f);};
const walk=d=>fs.readdirSync(d,{recursive:true,withFileTypes:true}).filter(e=>e.isFile()).map(e=>path.relative(d,path.join(e.parentPath,e.name)).replaceAll('\\','/')).sort();
const right=()=>{for(const l of fs.readFileSync(path.join(dir,'Manifest.tsv'),'utf8').trim().split('\n')){const [h,,n]=l.split('\t');assert.equal(crypto.createHash('sha256').update(fs.readFileSync(path.join(dir,n))).digest('hex'),h,n);}};
// Presses a button of a setup window by its text and takes a picture first. Each look is a new process, because one that waits does not see later windows.
const press=(name,shot,tick='')=>{let out='';for(let n=0;n<40&&!/pressed/.test(out);n++)out=ps(`Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Drawing;Add-Type 'using System;using System.Runtime.InteropServices;public static class U{[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();[DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr h,IntPtr d,uint f);[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);}';[void][U]::SetProcessDPIAware()
$A=[Windows.Automation.AutomationElement];$P=[Windows.Automation.PropertyCondition]
foreach($w in $A::RootElement.FindAll('Children',(New-Object $P($A::ClassNameProperty,'#32770')))){if($w.Current.Name -notlike 'IPTVCraft *'){continue}
 $b=$w.FindFirst('Descendants',(New-Object $P($A::NameProperty,$env:BTN)));if(!$b){continue}
 if($env:TICK){[void][U]::PostMessageW([IntPtr]$w.Current.NativeWindowHandle,1137,[IntPtr]1,[IntPtr]0)}
 Start-Sleep -Milliseconds 400;$r=$w.Current.BoundingRectangle;$m=New-Object Drawing.Bitmap([int]$r.Width,[int]$r.Height);$g=[Drawing.Graphics]::FromImage($m);$h=$g.GetHdc();[void][U]::PrintWindow([IntPtr]$w.Current.NativeWindowHandle,$h,2);$g.ReleaseHdc($h);$m.Save($env:SHOT)
 [void][U]::PostMessageW([IntPtr]$w.Current.NativeWindowHandle,1126,[IntPtr]$(if($env:BTN -in "Close","Cancel"){2}else{100}),[IntPtr]0);'pressed';exit}
'not found'`,{BTN:name,SHOT:path.join(shots,shot+'.png'),TICK:tick});assert.match(out,/pressed/,name+': '+out);};
(async()=>{
 let app;
 try{
  assert.equal(install(),0);right();assert(key());assert.equal(links().length,2);
  const target=JSON.parse(ps('$s=New-Object -ComObject Shell.Application;ConvertTo-Json @($env:L.Split("|")|%{$l=$s.Namespace((Split-Path $_)).ParseName((Split-Path $_ -Leaf)).GetLink;$l.Path;$l.WorkingDirectory})',{L:links().join('|')}));
  assert.deepEqual(target.map(s=>s.toLowerCase()),[dir+'\\IPTVCraft.exe',dir,dir+'\\IPTVCraft.exe',dir].map(s=>s.toLowerCase()));
  assert.equal(run(path.join(dir,'IPTVCraft.exe'),['--verify-runtime']),0);assert(!walk(dir).some(f=>f.endsWith('.new')));console.log('OK install, shortcuts, list of apps, files');
  app=cp.spawn(path.join(dir,'IPTVCraft.exe'),[],{cwd:dir,stdio:'ignore'});
  for(let i=0;i<100&&!fs.existsSync(path.join(dir,'Data/databases/iptvcraft.db'));i++)await wait(100);await wait(3000);
  assert.equal(app.exitCode,null);assert.equal(install(),1);assert.equal(run(path.join(dir,'Uninstall.exe'),['/S']),1);right();assert(!walk(dir).some(f=>f.endsWith('.new')));
  for(let i=0;i<10&&app.exitCode===null;i++){ps(`[void](Get-Process -Id ${app.pid}).CloseMainWindow()`);await wait(1000);}
  assert.notEqual(app.exitCode,null,'app still open');console.log('OK the app runs, setup and removal wait for it');
  const own=path.join(dir,'Data/own.txt'),old='Runtime/Old/part.dll';fs.writeFileSync(own,'mine');fs.mkdirSync(path.join(dir,'Runtime/Old'));fs.writeFileSync(path.join(dir,old),'x');
  fs.appendFileSync(path.join(dir,'Manifest.tsv'),`0\t1\t${old}\n0\t1\t../outside.txt\n`);fs.writeFileSync(path.join(dir,'../outside.txt'),'x');fs.writeFileSync(path.join(dir,'Read me.txt'),'changed');fs.writeFileSync(path.join(dir,'Runtime/own-mpv.txt'),'x');
  assert.equal(install(dir,'/NODESKTOP'),0);right();assert(fs.existsSync(own)&&!fs.existsSync(path.join(dir,'Runtime/own-mpv.txt'))&&!fs.existsSync(path.join(dir,'Runtime/Old'))&&fs.existsSync(path.join(dir,'../outside.txt')));console.log('OK update keeps Data and drops old files');
  const other=path.join(root,'IPTVCraft');fs.mkdirSync(other+'/IPTVCraft',{recursive:true});fs.writeFileSync(other+'/letter.txt','x');fs.writeFileSync(other+'/IPTVCraft/letter.txt','x');assert.equal(install(other),1);assert.deepEqual(walk(other),['IPTVCraft/letter.txt','letter.txt']);
  const bad=path.join(root,'bad.exe'),bytes=fs.readFileSync(setup);bytes[bytes.length>>1]^=1;fs.writeFileSync(bad,bytes);assert.equal(run(bad,['/S','/D='+path.join(root,'New')]),1);assert(!fs.existsSync(path.join(root,'New/IPTVCraft')));console.log('OK foreign folder and damaged file refused');
  fs.writeFileSync(path.join(dir,'Runtime/own-mpv.txt'),'x');assert.equal(run(path.join(dir,'Uninstall.exe'),['/S']),0);assert(await gone(path.join(dir,'Uninstall.exe')));assert(walk(dir).every(f=>f.startsWith('Data/'))&&fs.existsSync(own));assert(!key()&&!links().length);console.log('OK removal keeps the library');
  // The same with the windows.
  let w=cp.spawn(setup,['/D='+dir],{stdio:'ignore'});press('Install','1 install');press('Close','3 done');for(let i=0;i<50&&w.exitCode===null;i++)await wait(100);
  assert.equal(w.exitCode,0);right();assert(fs.existsSync(own)&&key());
  w=cp.spawn(setup,[],{stdio:'ignore'});press('Update','4 update');press('Cancel','2 progress');for(let i=0;i<100&&w.exitCode===null;i++)await wait(100);assert.equal(w.exitCode,0);right();assert(!walk(dir).some(f=>f.endsWith('.new')));
  w=cp.spawn(path.join(dir,'Uninstall.exe'),[],{stdio:'ignore'});press('Remove','5 remove','Also delete my library, settings and downloads for good');press('Close','6 removed');
  assert(await gone(dir),'folder left');assert(!key()&&!links().length);console.log('OK windows, cancel, removal with the library');
  fs.rmSync(bad);console.log(path.basename(root));
 }finally{
  if(app&&app.exitCode===null)app.kill();
  if(key()&&fs.existsSync(path.join(dir,'Uninstall.exe')))run(path.join(dir,'Uninstall.exe'),['/S']);
 }
})().catch(e=>{console.error(e);process.exitCode=1;});
