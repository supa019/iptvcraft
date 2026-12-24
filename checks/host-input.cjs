'use strict';
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {files,read,bytes:asset,zip}=require('./optimized-input.cjs'),keys=Object.keys(files);
const work=path.resolve(__dirname,'../target/Hosted fixtures'),dest=path.join(work,'Runtime/Hosted');
// The complete web app. Runtime/Hosted/web holds the files that the desktop screens in the shell do not have (shell/src/serve/app.rs).
const full=path.resolve(__dirname,'../target/Hosted web'),screens=path.resolve(__dirname,'../target/angular');assert(fs.existsSync(path.join(screens,'bridge.js')),'Run angular.cjs first');
fs.rmSync(full,{recursive:true,force:true});fs.rmSync(path.join(dest,'web'),{recursive:true,force:true});
let bytes=0;
for(const k of keys.filter(k=>/^(hosted-backend|hosted-pwa|remote-control-web)\//.test(k))){
 const file=k.startsWith('hosted-pwa/')?path.join(full,k.slice(11)):path.resolve(dest,k);assert(file.startsWith(dest+path.sep)||file.startsWith(full+path.sep));
 const data=asset(k);fs.mkdirSync(path.dirname(file),{recursive:true});fs.writeFileSync(file,data);bytes+=data.length;
}
const mpv=path.join(work,'Runtime/MPV/libmpv-2.dll');
const digest=file=>require('crypto').createHash('sha256').update(fs.readFileSync(file)).digest('hex');
if(!fs.existsSync(mpv)){
 fs.mkdirSync(path.dirname(mpv),{recursive:true});
 require('child_process').execFileSync('tar.exe',['-xf',zip,'--strip-components','7','Portable/Runtime/App/resources/app.asar.unpacked/electron-backend/native/libmpv-2.dll'],{cwd:path.dirname(mpv),windowsHide:true});
}
assert.equal(digest(mpv),'4cb5254c4cbbd3c8e47f2f7ce226ff1a52b543baacb6d0a7e80ac8e8a6e5dbf0');
console.log(bytes);
{
 // Devices in a browser get the same automatic sync. The service worker checks each file against its list.
 const pwa=full,phone=require('./phone-patch.cjs'),player=require('./player-patch.cjs'),list=path.join(pwa,'ngsw.json'),sw=JSON.parse(fs.readFileSync(list,'utf8'));
 for(const [name,patch] of [['chunk-C-ADj0kO.js',require('./ui-patch.cjs').patch],...[...new Set([...Object.keys(phone.edits),...Object.keys(player.edits)])].map(n=>[n,(n,s)=>player.patch(n,phone.edits[n]?phone.patch(n,s):s)])]){
 const code=patch(name,fs.readFileSync(path.join(pwa,name),'utf8')),own=Object.keys(sw.hashTable).filter(k=>k.endsWith('/'+name));
 assert.equal(own.length,1);fs.writeFileSync(path.join(pwa,name),code);
 sw.hashTable[own[0]]=require('crypto').createHash('sha1').update(code).digest('hex');
 }
 // Files that nothing asks for. Each device would load them.
 for(const name of ['assets/icons/icon-1024.png',...require('./unused.cjs')]){
  const key='/'+name;if(!fs.existsSync(path.join(pwa,name)))continue;fs.rmSync(path.join(pwa,name));delete sw.hashTable[key];
  for(const g of sw.assetGroups)g.urls=g.urls.filter(u=>u!==key);
 }
 const version=/^version = "(.+)"/m.exec(fs.readFileSync(path.resolve(__dirname,'../shell/Cargo.toml'),'utf8'))[1];
 // The former name of the app, and the move of the data that a device saved under it.
 const names=require('./names.cjs'),own=JSON.parse(names.brand(JSON.stringify(sw))),write=(name,text)=>{fs.writeFileSync(path.join(pwa,name),text);own.hashTable['/'+name]=require('crypto').createHash('sha1').update(text).digest('hex');};
 for(const key of Object.keys(own.hashTable))if(/\.(js|html|css|json|webmanifest)$/.test(key))write(key.slice(1),names.brand(fs.readFileSync(path.join(pwa,key),'utf8')).replaceAll('SETTINGS.PLAYER_HTML5','SETTINGS.CRAFT_HTML5').replaceAll('getAppVersion(){return l$2.version}','getAppVersion(){return `'+version+'`}'));
 assert.equal(fs.readFileSync(path.join(pwa,'main-3FKE5A56.js'),'utf8').split('getAppVersion(){return `'+version+'`}').length,3);
 fs.rmSync(path.join(pwa,'assets/app-config.js'),{force:true});
 const main='<script src="main-3FKE5A56.js" type="module"></script>',index=fs.readFileSync(path.join(pwa,'index.html'),'utf8');assert.equal(index.split(main).length,2);
 // The same translations as in the desktop screens, which know a few more lines.
 for(const f of fs.readdirSync(path.join(pwa,'assets/i18n'))){const mine=JSON.parse(fs.readFileSync(path.join(pwa,'assets/i18n',f)));mine.SETTINGS.CRAFT_HTML5=mine.SETTINGS.PLAYER_HTML5;delete mine.SETTINGS.PLAYER_HTML5;const theirs=fs.readFileSync(path.join(screens,'assets/i18n',f),'utf8'),has=(a,b)=>Object.keys(a).every(k=>typeof a[k]==='object'?has(a[k],b[k]||{}):a[k]===b[k]);assert(has(mine,JSON.parse(theirs)),f);write('assets/i18n/'+f,theirs);}
 write('index.html',index.replace('icon-1024.png','android-chrome-512x512.png').replace(main,'<link rel="modulepreload" href="main-3FKE5A56.js"><script src="names.js" type="module"></script>'));
 write('names.js',fs.readFileSync(path.resolve(__dirname,'../shell/names.js'),'utf8')+"await rename();await import('./main-3FKE5A56.js');\n");own.assetGroups[0].urls.push('/names.js');
 fs.writeFileSync(list,JSON.stringify(own));
 require('./branding.cjs').verify(pwa);
}
module.exports=work;
function patch(name,edits){
 const file=path.join(dest,name);let s=fs.readFileSync(file,'utf8');
 for(const [a,b,n=1] of edits){assert.equal(s.split(a).length,n+1,a);s=s.replaceAll(a,()=>b);}
 fs.writeFileSync(file,s);
}
patch('remote-control-web/browser/index.html',[['<base href="/">','<base href="/remote/"><script src="remote.js"></script>']]);
fs.copyFileSync(path.resolve(__dirname,'../hosted/remote.js'),path.join(dest,'remote-control-web/browser/remote.js'));
// The server itself is part of the shell (shell/src/serve). Earlier stages left a copy of the old one here.
for(const name of fs.readdirSync(dest))if(!['hosted-backend','web','remote-control-web'].includes(name))fs.rmSync(path.join(dest,name),{recursive:true});
fs.rmSync(path.join(dest,'hosted-backend/main.cjs'),{force:true});
// The phone remote needs its own lines of the translations only.
{const dir=path.join(dest,'remote-control-web/browser/assets/i18n');for(const f of fs.readdirSync(dir))fs.writeFileSync(path.join(dir,f),JSON.stringify({REMOTE_CONTROL:JSON.parse(fs.readFileSync(path.join(dir,f),'utf8')).REMOTE_CONTROL}));}
let shared=0;const listed=JSON.parse(fs.readFileSync(path.join(full,'ngsw.json'),'utf8')).hashTable;
for(const e of fs.readdirSync(full,{recursive:true,withFileTypes:true}))if(e.isFile()){
 const file=path.join(e.parentPath,e.name),name=path.relative(full,file),twin=path.join(screens,name),data=fs.readFileSync(file);
 if(listed['/'+name.split(path.sep).join('/')]&&!/\.html$/.test(name)&&fs.existsSync(twin)&&fs.readFileSync(twin).equals(data)){shared++;continue;}
 fs.mkdirSync(path.dirname(path.join(dest,'web',name)),{recursive:true});fs.writeFileSync(path.join(dest,'web',name),data);
}
console.log(shared,'files of the web app lie in the shell only');
