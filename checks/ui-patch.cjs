'use strict';
// Changes to the pinned compiled screens. Every edit asserts its expected match count.
const assert=require('node:assert/strict');
const text={
 en:'Connect this device to an IPTVCraft server to use this.',
 ar:'صِل هذا الجهاز بخادم IPTVCraft لاستخدام هذه الميزة.',
 ary:'ربط هاد الجهاز بسيرفر IPTVCraft باش تستعمل هاد الميزة.',
 by:'Падключыце гэту прыладу да сервера IPTVCraft, каб карыстацца гэтым.',
 de:'Verbinde dieses Gerät mit einem IPTVCraft-Server, um dies zu verwenden.',
 el:'Συνδέστε αυτήν τη συσκευή σε έναν διακομιστή IPTVCraft για να το χρησιμοποιήσετε.',
 es:'Conecta este dispositivo a un servidor IPTVCraft para usar esta función.',
 fr:'Connectez cet appareil à un serveur IPTVCraft pour utiliser cette fonction.',
 hu:'A használatához csatlakoztasd ezt az eszközt egy IPTVCraft-kiszolgálóhoz.',
 it:'Collega questo dispositivo a un server IPTVCraft per usare questa funzione.',
 ja:'この機能を使うには、このデバイスを IPTVCraft サーバーに接続してください。',
 ko:'이 기능을 사용하려면 이 기기를 IPTVCraft 서버에 연결하세요.',
 nl:'Verbind dit apparaat met een IPTVCraft-server om dit te gebruiken.',
 pl:'Połącz to urządzenie z serwerem IPTVCraft, aby z tego korzystać.',
 'pt-BR':'Conecte este dispositivo a um servidor IPTVCraft para usar este recurso.',
 'pt-PT':'Ligue este dispositivo a um servidor IPTVCraft para usar esta funcionalidade.',
 ru:'Подключите это устройство к серверу IPTVCraft, чтобы использовать эту функцию.',
 tr:'Bunu kullanmak için bu cihazı bir IPTVCraft sunucusuna bağlayın.',
 uk:'Підключіть цей пристрій до сервера IPTVCraft, щоб користуватися цим.',
 zh:'将此设备连接到 IPTVCraft 服务器即可使用此功能。',
 zhtw:'將此裝置連接到 IPTVCraft 伺服器即可使用此功能。'
};
const share={
 "en": "Share this computer's library with connected devices",
 "ar": "مشاركة مكتبة هذا الكمبيوتر مع الأجهزة المتصلة",
 "ary": "مشاركة المكتبة ديال هاد الحاسوب مع الأجهزة المتصلة",
 "by": "Абагульваць бібліятэку гэтага камп’ютара з падключанымі прыладамі",
 "de": "Bibliothek dieses Computers mit verbundenen Geräten teilen",
 "el": "Κοινή χρήση της βιβλιοθήκης αυτού του υπολογιστή με συνδεδεμένες συσκευές",
 "es": "Compartir la biblioteca de este equipo con los dispositivos conectados",
 "fr": "Partager la bibliothèque de cet ordinateur avec les appareils connectés",
 "hu": "A számítógép könyvtárának megosztása a csatlakoztatott eszközökkel",
 "it": "Condividi la libreria di questo computer con i dispositivi connessi",
 "ja": "このコンピューターのライブラリを接続済みのデバイスと共有",
 "ko": "이 컴퓨터의 라이브러리를 연결된 기기와 공유",
 "nl": "Bibliotheek van deze computer delen met verbonden apparaten",
 "pl": "Udostępniaj bibliotekę tego komputera połączonym urządzeniom",
 "pt-BR": "Compartilhar a biblioteca deste computador com os dispositivos conectados",
 "pt-PT": "Partilhar a biblioteca deste computador com os dispositivos ligados",
 "ru": "Делиться библиотекой этого компьютера с подключёнными устройствами",
 "tr": "Bu bilgisayarın kitaplığını bağlı cihazlarla paylaş",
 "uk": "Ділитися бібліотекою цього комп’ютера з підключеними пристроями",
 "zh": "与已连接的设备共享此电脑的媒体库",
 "zhtw": "與已連接的裝置共用此電腦的媒體庫"
};
const enable={
 "en": "Turning this on connects the app to the server on this computer and restarts it once.",
 "ar": "يؤدي تشغيل هذا الخيار إلى توصيل التطبيق بالخادم على هذا الكمبيوتر وإعادة تشغيله مرة واحدة.",
 "ary": "ملي تشعل هاد الخيار، التطبيق كيتربط بالسيرفر ديال هاد الحاسوب وكيتعاود يتشغل مرة وحدة.",
 "by": "Пры ўключэнні праграма падключыцца да сервера на гэтым камп’ютары і адзін раз перазапусціцца.",
 "de": "Beim Einschalten verbindet sich die App mit dem Server auf diesem Computer und startet einmal neu.",
 "el": "Με την ενεργοποίηση, η εφαρμογή συνδέεται στον διακομιστή αυτού του υπολογιστή και επανεκκινείται μία φορά.",
 "es": "Al activarlo, la aplicación se conecta al servidor de este equipo y se reinicia una vez.",
 "fr": "L'activation connecte l'application au serveur de cet ordinateur et la redémarre une fois.",
 "hu": "Bekapcsoláskor az alkalmazás csatlakozik a számítógépen futó kiszolgálóhoz, és egyszer újraindul.",
 "it": "Attivandola, l'app si connette al server di questo computer e si riavvia una volta.",
 "ja": "オンにすると、アプリはこのコンピューターのサーバーに接続し、一度再起動します。",
 "ko": "켜면 앱이 이 컴퓨터의 서버에 연결되고 한 번 다시 시작됩니다.",
 "nl": "Als je dit inschakelt, maakt de app verbinding met de server op deze computer en start één keer opnieuw.",
 "pl": "Po włączeniu aplikacja połączy się z serwerem na tym komputerze i raz uruchomi się ponownie.",
 "pt-BR": "Ao ativar, o aplicativo se conecta ao servidor deste computador e reinicia uma vez.",
 "pt-PT": "Ao ativar, a aplicação liga-se ao servidor deste computador e reinicia uma vez.",
 "ru": "При включении приложение подключится к серверу на этом компьютере и один раз перезапустится.",
 "tr": "Bunu açtığınızda uygulama bu bilgisayardaki sunucuya bağlanır ve bir kez yeniden başlar.",
 "uk": "Після ввімкнення застосунок під’єднається до сервера на цьому комп’ютері та один раз перезапуститься.",
 "zh": "开启后，应用将连接到此电脑上的服务器并重新启动一次。",
 "zhtw": "開啟後，應用程式會連線到此電腦上的伺服器並重新啟動一次。"
};
// The sync options work before a connection too. They connect this app to its own server first.
async function craftEnableSync(c,name,box){
 if(c.busy())return;c.busy.set(true);c.message.set('');
 const e=window.electron,host=c.hostedServer();let s;
 try{
  s=await e.hostedServerControl('status');
  if(s.state!=='running')await e.hostedServerControl({start:true});
  for(let n=0;n<160&&(s=await e.hostedServerControl('status')).state!=='running';n++)await new Promise(r=>setTimeout(r,250));
  if(s.state!=='running'||!s.localUrl)throw Error('server');
  s=await e.hostedServerControl({craftConnect:true});host?.status.set(s);
  localStorage.setItem('craft.sync.wanted',name);
 }catch{box.checked=false;c.message.set('SOURCE_SYNC.CONNECTION_FAILED');c.busy.set(false);return}
 c.busy.set(false);await c.connectHosted(s.localUrl);
 if(c.message())box.checked=false;
}
// A newly connected device syncs progress, favorites and history. A choice made on that device is kept.
function craftAutoSync(sync,load){
 const id=sync.connection?.instanceId;if(!id||id.startsWith('pending:'))return;
 let wanted=null;try{wanted=localStorage.getItem('craft.sync.wanted')}catch{}
 const todo=load.filter(([name])=>{if(name===wanted)return true;try{return localStorage.getItem(`iptvnator-server:${id}:${name}-consent-v1`)===null}catch{return false}});
 if(!todo.length)return;let busy=false;
 const timer=setInterval(async()=>{
  if(busy||sync.state()!=='connected')return;busy=true;clearInterval(timer);
  for(const [,open] of todo)try{await(await open()).setEnabled(true)}catch{}
  try{localStorage.removeItem('craft.sync.wanted')}catch{}
 },1000);
}
// Rows for programmes that share a time. Items without a clash stay untouched.
// The low rows of the full guide (flat) have no room for a separate bar.
function craftLanes(items,flat){
 const T=items.map(i=>i.kind==='group'?[i.startMs,i.stopMs]:[i.block.startMs,i.block.stopMs]);
 const hit=(x,y)=>T[x][0]<T[y][1]&&T[y][0]<T[x][1],out=items.slice();
 const order=items.map((_,i)=>i).sort((x,y)=>T[x][0]-T[y][0]||T[y][1]-T[x][1]);
 for(let s=0;s<order.length;){
  let e=s+1,end=T[order[s]][1];while(e<order.length&&T[order[e]][0]<end)end=Math.max(end,T[order[e++]][1]);
  const set=order.slice(s,e);s=e;if(set.length<2)continue;
  // One thin bar on top holds long programmes that run beside several others.
  const bars=[];
  for(const i of [...set].sort((x,y)=>T[y][1]-T[y][0]-T[x][1]+T[x][0]))
   if(!flat&&T[i][1]-T[i][0]>=54e5&&!bars.some(b=>hit(b,i))&&set.filter(j=>j!==i&&hit(i,j)).length>2)bars.push(i);
  const rows=set.filter(i=>!bars.includes(i)),at=new Map();
  for(const i of rows){let n=0;while([...at].some(([j,p])=>p[0]===n&&hit(i,j)))n++;at.set(i,[n,n]);}
  const count=Math.max(...[...at.values()].map(p=>p[0]))+1;
  const free=(i,n)=>n>=0&&n<count&&!rows.some(j=>j!==i&&hit(i,j)&&at.get(j)[0]<=n&&at.get(j)[1]>=n);
  for(const i of rows){const p=at.get(i);while(free(i,p[1]+1))p[1]++;while(free(i,p[0]-1))p[0]--;}
  const bar=bars.length?28:0,put=(i,css)=>{out[i]={...items[i],craft:';bottom:auto;'+css};};
  for(const i of bars)put(i,'--lane:bar;top:24px;height:24px');
  for(const i of rows){
   const [a,b]=at.get(i),up=bar&&a===0&&!bars.some(j=>hit(i,j))?bar:0,area=`(100% - ${28+bar}px)`;
   if(a===0&&b===count-1&&up===bar)continue;
   if(flat){
    const gap=(b-a+1)/count<.4?'var(--guide-gap-small)':'var(--guide-gap)',edge=n=>`calc(${gap} + (100% - 2*${gap} + 2px)*${n/count})`;
    out[i]={...items[i],inset:`${edge(a)} auto ${edge(count-1-b)} ${items[i].leftPx}px`};continue;
   }
   put(i,`--lane:row;top:calc(${24+bar-up}px + ${area}*${a/count});height:calc(${area}*${(b-a+1)/count} - ${4-up}px)`);
  }
 }
 return out;
}
function patch(key,code){
 const edit=(a,b,n=1)=>{assert.equal(code.split(a).length-1,n,key+': '+a.slice(0,90));code=code.replaceAll(a,()=>b);};
 // Edit inside one compiled component and append entries to its constant table.
 const component=(tag,extra,change)=>{
  const at=code.indexOf('selectors:[[`'+tag+'`]]');assert(at>0,tag);
  const c=code.indexOf('consts:[[',at),t=code.indexOf(',template:function',c);assert(c>at&&t>c&&t-at<20000,tag);
  const n=new Function('return '+code.slice(c+7,t))().length;
  let end=code.indexOf('dependencies:[',t);end=code.indexOf(']',end)+1;
  let body=code.slice(t,end);const head=code.slice(at,c);
  const r=change({head,body,n});
  code=code.slice(0,at)+r.head+code.slice(c,t-1)+extra.map(x=>','+JSON.stringify(x)).join('')+']'+r.body+code.slice(end);
 };
 const one=(s,a,b)=>{assert.equal(s.split(a).length,2,key+': '+a);return s.replace(a,()=>b);};
 if(key==='chunk-L7wE3vvd.js'){
  edit('this.renderItems=it$1(()=>Ao(this.blocks(),','this.renderItems=it$1(()=>craftLanes(Ao(this.blocks(),');
  edit('archiveWindowStartMs:this.archiveWindowStartMs()}));this.ticks=','archiveWindowStartMs:this.archiveWindowStartMs()})));this.ticks=');
  edit('`left:`+e.leftPx+`px;width:`+e.widthPx+`px`','`left:`+e.leftPx+`px;width:`+e.widthPx+`px`+(e.craft||``)',2);
  edit('return Ao(Go(n,e,o,a).filter(k=>','return craftLanes(Ao(Go(n,e,o,a).filter(k=>');
  edit('{canCatchUp:!1}):k)}var Jo=','{canCatchUp:!1}):k),!0)}var Jo=');
  // One property sets all sides, so the compiled binding count stays the same.
  edit('up$1(`left`,e.leftPx,`px`)(`width`,e.widthPx,`px`)','up$1(`inset`,e.inset||`var(--guide-gap) auto var(--guide-gap) ${e.leftPx}px`)(`width`,e.widthPx,`px`)');
  code+='\n'+craftLanes.toString()+'\n';
 }
 if(key==='chunk-CRINUbbc.js'){
  // Profiles stay in the menu. Without a server the page says what to do.
  edit('supportsProfiles:this.profilesState()!==`unsupported`','supportsProfiles:!0');
  edit('_I(e.profilesState()===`unsupported`?1:-1)','_I(-1)');
  edit('this.facade=C(Bi);this.runtime=Ae(null);','this.craftState=C(Ma);this.facade=C(Bi);this.runtime=Ae(null);');
  component('app-settings-profiles-section',[['mat-flat-button','','type','button','data-test-id','profiles-connect',3,'click']],({head,body,n})=>{
   head=one(head,'decls:13,','decls:14,');
   body=one(body,'_I(n.failed()?9:','_I(n.craftState()===`unsupported`?13:n.failed()?9:');
   body=one(body,'_I(n.sharedParts().length?8:-1)','_I(n.craftState()!==`unsupported`&&n.sharedParts().length?8:-1)');
   const m=/(\(12,\w+,\d+,\d+(?:,`\w+`(?:,\d+)?)?\))/.exec(body);assert(m,'profiles views');
   body=body.replace(m[1],()=>m[1]+'(13,craftProfiles,7,6,`section`,8)');
   code+=`\nfunction craftProfiles(i,t){if(i&1){kr(0,\`section\`,8)(1,\`p\`),DE(2),BE(3,\`translate\`),ic$1(),kr(4,\`button\`,${n}),tp$1(\`click\`,function(){window.craftMenu(\`/workspace/settings/server\`)}),DE(5),BE(6,\`translate\`),ic$1()()}i&2&&(nv(2),uc$1(\` \`,UE(3,2,\`SOURCE_SYNC.CONNECT_FIRST\`),\` \`),nv(3),uc$1(\` \`,UE(6,4,\`SOURCE_SYNC.OPEN_SETTINGS\`),\` \`))}\n`;
   return {head,body};
  });
  // The three sync options are listed before a server is connected.
  component('app-settings-server-section',[],({head,body})=>{
   head=one(head,'decls:40,','decls:41,');
   body=one(body,'MI(39,c_,3,0)','MI(39,c_,3,0)(40,craftSync,48,45)');
   body=one(body,'_I(n.sync.connection?39:-1)','_I(n.sync.connection?39:40)');
   body=one(body,'dependencies:[','dependencies:[Co,sn,');
   return {head,body};
  });
  code+='\n'+`function craftSync(i,t){
 const S=[['ACTIVITY_SYNC','LOCAL_HINT','activity'],['FAVORITES_SYNC','LOCAL_HINT','favorites'],['HISTORY_SYNC','ENABLE_HINT','history']];
 if(i&1){const e=jI();S.forEach((k,s)=>{const b=s*16;
  kr(b,\`section\`)(b+1,\`h3\`),DE(b+2),BE(b+3,\`translate\`),ic$1(),kr(b+4,\`div\`)(b+5,\`div\`)(b+6,\`div\`)(b+7,\`mat-checkbox\`),tp$1(\`change\`,function(o){yl$1(e);return Il$1(craftEnableSync(qI(),k[2],o.source))}),DE(b+8),BE(b+9,\`translate\`),ic$1(),
  kr(b+10,\`p\`),DE(b+11),BE(b+12,\`translate\`),ic$1(),kr(b+13,\`p\`),DE(b+14),BE(b+15,\`translate\`),ic$1()()()()();});}
 if(i&2){const c=qI();S.forEach(([k,hint],s)=>{const p=21+s*8;
  s&&nv(2);zf(\`class\`,\`settings-section craft-sync\`),nv(2),uc$1(\` \`,UE(s*16+3,p,k+\`.TITLE\`),\` \`),nv(2),zf(\`class\`,\`settings-card\`),nv(),zf(\`class\`,\`setting-item\`),nv(),zf(\`class\`,\`setting-item__meta\`),nv(),Qf(\`disabled\`,c.busy()),nv(),uc$1(\` \`,UE(s*16+9,p+2,k+\`.ENABLE\`),\` \`),nv(3),uc$1(\` \`,UE(s*16+12,p+4,k+\`.\`+hint),\` \`),nv(3),uc$1(\` \`,UE(s*16+15,p+6,\`SOURCE_SYNC.CRAFT_ENABLE\`),\` \`);});}
}
`+craftEnableSync.toString()+'\n';
  // The running server can keep its next start manual.
  edit('MI(13,_u,4,4,`div`,11)','MI(13,_u,10,14,`div`,11)');
  edit('uc$1(` `,UE(3,2,`HOSTED_SERVER.STOP`),` `)','uc$1(` `,UE(3,8,`HOSTED_SERVER.STOP`),` `),nv(2),Qf(`checked`,e.status().noAutoStart)(`disabled`,e.busy()),nv(),uc$1(` `,UE(6,10,`HOSTED_SERVER.DISABLE_AUTOSTART`),` `),nv(2),Qf(`checked`,e.status().share)(`disabled`,e.busy()),nv(),uc$1(` `,UE(9,12,`HOSTED_SERVER.CRAFT_SHARE`),` `)');
  const stop='return Il$1(o.stop())}),DE(2),BE(3,`translate`),ic$1()()}if(i&2){let e=qI(2);nv(),Qf(`disabled`,e.busy()),nv(),uc$1(` `,UE(3,8,`HOSTED_SERVER.STOP`)';
  edit(stop,stop.replace('ic$1()()}','ic$1(),kr(4,`mat-checkbox`),tp$1(`change`,function(o){yl$1(e);let c=qI(2);return Il$1(c.control({autoStart:!o.checked}))}),DE(5),BE(6,`translate`),ic$1(),kr(7,`mat-checkbox`),tp$1(`change`,function(o){yl$1(e);let c=qI(2);return Il$1(c.control({share:o.checked}))}),DE(8),BE(9,`translate`),ic$1()()}'));
  const auto=/function Su\(i,t\)\{.*?Il\$1\(o\.stop\(\)\)/.exec(code);assert(auto);
  edit(auto[0],auto[0].replace('o.stop()','o.control({autoStart:!1}).then(()=>o.stop())'));
 }
 if(key==='chunk-C-ADj0kO.js'){
  edit('i.initialize().then(()=>{c()&&H(k).catch(()=>{})})','i.initialize().then(()=>{c()&&H(k).catch(()=>{});craftAutoSync(i,[[`activity`,()=>S(k)],[`favorites`,()=>T(k)],[`history`,()=>H(k)]])})');
  code+='\n'+craftAutoSync.toString()+'\n';
 }
 return code;
}
module.exports={patch,craftLanes,craftAutoSync,craftEnableSync,text,share,enable};
