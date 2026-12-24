'use strict';
// Made-up TV guides, good and damaged, for compare.cjs.
const http=require('node:http'),zlib=require('node:zlib'),fs=require('node:fs'),path=require('node:path');
const day=864e5,H=36e5,base=Math.floor(Date.now()/H)*H;
const stamp=(t,z='+0000')=>{const m=z==='+0000'||z===''?0:(z[0]==='-'?-1:1)*(+z.slice(1,3)*60+ +z.slice(3,5));return new Date(t+m*6e4).toISOString().replace(/[-:T]/g,'').slice(0,14)+(z?' '+z:'');};
const prog=(c,a,b,title,more='',z)=>`<programme start="${typeof a==='string'?a:stamp(a,z)}"${b===null?'':` stop="${typeof b==='string'?b:stamp(b,z)}"`} channel="${c}"><title lang="en">${title}</title>${more}</programme>\n`;
const chan=(id,...n)=>`<channel id="${id}">${n.map(x=>`<display-name>${x}</display-name>`).join('')}<icon src="http://i.invalid/${encodeURIComponent(id)}.png" width="10"/><url>http://u.invalid</url></channel>\n`;
const tv=(...x)=>`<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE tv SYSTEM "xmltv.dtd">\n<!-- made up -->\n<tv generator-info-name="t &amp; t">\n${x.join('')}</tv>\n`;
const rich='<sub-title>x</sub-title><desc>Über &lt;b&gt; &#x1F600; &amp; more\r\n second</desc><desc>other</desc><category>News</category><category>B</category><icon src="http://i.invalid/p"/><episode-num system="onscreen">S1E2</episode-num><episode-num system="x">9</episode-num><rating system="MPAA"><value>PG</value></rating><rating><value>12</value></rating><date>2024</date>';
const names=[chan('one.tv','One HD','One','ONE'),chan('Two.TV','Zwei Ä','Two'),chan('three','Three'),chan('four'),chan('ÜBER','Über Kanal'),chan('dup','One HD')];
const line=(c,n,from=-6,z)=>Array.from({length:n},(_,i)=>prog(c,base+(from+i)*H,base+(from+i+1)*H,`${c} show ${i}`,i%5?'':rich,z)).join('');
const good=tv(...names,line('one.tv',40),line('Two.TV',30,-3,'+0530'),line('three',10,-200),prog('four',base-H,null,'Open end'),prog('four',base+H,base+2*H,'Later'),prog('four',base+9*H,base+8*H,'Backwards'),prog('ghost',base,base+H,'No channel'),prog('ÜBER',base-H,base+H,''),prog('dup','2024010112','x','bad'),prog('dup',stamp(base,'')+' EST',stamp(base+H,'')+' EST','Named zone'),prog('dup',new Date(base-2*H).toISOString(),new Date(base+2*H).toISOString(),'Iso'),prog('dup',base-2*H,base+3*H,'Iso'),`<programme start="${stamp(base)}" channel="dup"/>`);
// The next edition: shifted, renamed, without a channel, and one old programme that knows its end now.
const next=tv(names[0],names[1].replace('Zwei','Zwo'),names[3],chan('five','Five'),Array.from({length:40},(_,i)=>prog('one.tv',base+(-6+i)*H+(i>20?6e5:0),base+(-5+i)*H+(i>20?6e5:0),`one.tv show ${i}${i>30?' new':''}`,i===3?rich:'')).join(''),prog('four',base-H,base+H/2,'Open end'),prog('four',base+H,null,'Later'),prog('five',base,base+H,'Hello'));
const other=tv(chan('one.tv','Uno'),chan('six','Six'),prog('one.tv',base-H/2,base+H,'Uno now'),line('six',5));
const broken={open:good.slice(0,-300),amp:tv(names[0],prog('one.tv',base,base+H,'A & B')),tag:tv('<channel id="a"><display-name>x</channel>'),entity:tv(chan('a','&nbsp;')),none:tv(),text:'not a guide',empty:'',html:'<html><body>Sorry<br></body></html>',two:good+'<tv/>',control:tv(chan('a','\u0001'))};
const large=n=>tv(...Array.from({length:n/50},(_,i)=>chan('c'+i,'Channel '+i)),Array.from({length:n},(_,i)=>prog('c'+Math.floor(i/50),base+(i%50-10)*H,base+(i%50-9)*H,'Show '+i%97,'<desc>Some words about this programme, number '+i+'</desc><category>Kind '+i%9+'</category>')).join(''));
exports.large=large;
exports.run=async(ask,n,r,dirs)=>{
 let file=good,big=large(60000);const seen={};
 const s=http.createServer((q,a)=>{
  const u=q.url.slice(1);seen[u]=(seen[u]||0)+1;const gz=zlib.gzipSync;
  const send=(b,h={},c=200)=>{a.writeHead(c,h);a.end(b);};
  if(u==='plain.xml')return send(file);if(u==='other.xml')return send('\uFEFF'+other);if(u==='pack.xml.gz')return send(gz(file));if(u==='type')return send(gz(good),{'Content-Type':'application/x-gzip'});if(u==='name')return send(gz(good),{'Content-Disposition':'attachment; filename=x.gz'});
  if(u==='coded')return send(gz(good),{'Content-Encoding':'gzip'});if(u==='deflate')return send(zlib.deflateSync(good),{'Content-Encoding':'deflate'});if(u==='both.gz')return send(gz(gz(good)),{'Content-Encoding':'gzip'});
  if(u==='parts.gz')return send(Buffer.concat([gz(good.slice(0,900)),gz(good.slice(900))]));if(u==='notpacked.gz')return send(good);if(u==='halfpacked.gz')return send(gz(good).subarray(0,900));
  if(u==='moved')return send('',{Location:'/plain.xml'},302);if(u==='gone')return send('no',{},404);if(u==='large')return send(gz(big),{'Content-Encoding':'gzip'});
  if(u==='drip'){a.writeHead(200);a.write(good.slice(0,1500));return;}if(u==='cut'){a.writeHead(200,{'Content-Length':'9999999'});a.write(good);setTimeout(()=>a.destroy(),50);return;}
  if(broken[u]!==undefined)return send(broken[u]);send('',{},500);
 });
 await new Promise(r=>s.listen(0,'127.0.0.1',r));const at=`http://127.0.0.1:${s.address().port}/`;
 const trust=(...u)=>({trustedPrivateNetworkEpgUrls:u.map(x=>at+x)}),now=base+10*6e4,ids=['one.tv','ONE.TV',' two.tv ','One HD','zwei ä','ZWEI Ä','three','four','über','ÜBER','dup','six','nothing','','alias','five','Uno'];
 const fetch=(u,force)=>force?ask('EPG_FORCE_FETCH',{url:at+u,options:trust(u)}):ask('FETCH_EPG',{url:[at+u],options:trust(u)});
 const look=async()=>{
  for(const sourceUrls of [undefined,[at+'plain.xml'],[at+'other.xml',' '+at+'plain.xml '],['http://none.invalid']])for(const o of [{nowMs:now,sourceUrls}]){
   await ask('GET_CURRENT_PROGRAMS_BATCH',{channelIds:ids,options:o});await ask('EPG_GET_CHANNEL_METADATA',{channelIds:ids,options:{sourceUrls}});
   for(const channelId of ids)await ask('GET_CHANNEL_PROGRAMS',{channelId,options:o});
   for(const archiveDays of [2,30])await ask('GET_CHANNEL_PROGRAMS',{channelId:'three',options:{...o,archiveDays}});
   for(const [a,b] of [[-3,5],[5,-3],[-400,400]]){const w={channelIds:ids,fromMs:now+a*H,toMs:now+b*H,sourceUrls};await ask('EPG_GET_PROGRAMS_FOR_CHANNELS',w);await ask('EPG_GET_PROGRAM_COVERAGE',w);}
  }
  await ask('EPG_GET_CHANNELS');for(const [t,l] of [['show',7],['SHOW 1'],['über'],['%'],['nothing at all'],['later',1],['  '],['show',0],['open',3],['e',200]])await ask('DB_SEARCH_EPG_PROGRAMS',t,l);
  for(const searchTerm of ['one','%','_','Ü','',' two '])await ask('EPG_CHANNEL_SEARCH',{searchTerm,limit:3});
 };
 try{
  await look();
  await ask('EPG_CHECK_FRESHNESS',{urls:[at+'plain.xml']});
  await ask('FETCH_EPG',{url:[]});await ask('FETCH_EPG',{url:[' ',at+'plain.xml']});// not trusted: a private address
  await fetch('plain.xml');await fetch('plain.xml');await ask('EPG_CHECK_FRESHNESS',{urls:[at+'plain.xml',at+'x'],maxAgeHours:1});
  await ask('EPG_MAPPING_SET',{channelKey:'alias',epgChannelId:'one.tv',playlistId:'p'});await ask('EPG_MAPPING_SET',{channelKey:'nothing',epgChannelId:'none'});await ask('EPG_MAPPING_SET',{channelKey:'x',epgChannelId:'y'});await ask('EPG_MAPPING_SET',{channelKey:'x',epgChannelId:'z',playlistId:null});
  await ask('EPG_MAPPING_GET',{channelKey:'alias'});await ask('EPG_MAPPING_GET',{channelKey:'q'});await ask('EPG_MAPPING_GET_BATCH',{channelKeys:['alias','x','q']});await ask('EPG_MAPPING_GET_BATCH',{channelKeys:Array.from({length:1200},(_,i)=>i?'k'+i:'x')});await ask('EPG_MAPPING_DELETE',{channelKey:'x'});await ask('EPG_MAPPING_DELETE',{channelKey:'x'});
  await look();
  await fetch('other.xml');await look();
  file=next;await fetch('plain.xml');await fetch('plain.xml',true);await look();await fetch('plain.xml',true);
  file=good;await fetch('pack.xml.gz');
  for(const u of ['type','name','coded','deflate','both.gz','parts.gz','notpacked.gz','moved'])await fetch(u);
  // Whatever arrives damaged changes nothing.
  ask.vague(true);for(const u of ['gone','cut','halfpacked.gz',...Object.keys(broken)])await fetch(u);ask.vague(false);
  await ask('FETCH_EPG',{url:[at+'gone',at+'plain.xml',at+'six'],options:trust('gone','plain.xml','six')});await ask('EPG_FORCE_FETCH',{url:'http://nowhere.invalid/x'});await ask('EPG_FORCE_FETCH','ftp://x');
  // Files. Both sides find these two allowed in their settings.
  for(const f of ['guide.xml','guide.xml.gz','guide.xml.xz','missing.xml'])if(f!=='guide.xml.xz'||exports.xz)await ask('EPG_FORCE_FETCH',{url:path.join(dirs,f)});await ask('EPG_FORCE_FETCH',{url:'file:///'+path.join(dirs,'guide.xml').replaceAll('\\','/').replaceAll(' ','%20')});
  // Cancelled while it arrives
  const p=fetch('drip');while((seen.drip||0)<2)await new Promise(r=>setTimeout(r,20));await new Promise(r=>setTimeout(r,200));await Promise.all([n,r].map(x=>x.ask('EPG_CANCEL_FETCH',[{url:at+'drip'}])));await p;await ask('EPG_CANCEL_FETCH',{url:at+'drip',importId:4});
  await fetch('large',true);const c=['c1','c7','Channel 3','CHANNEL 9',...Array.from({length:1100},(_,i)=>'c'+i)];
  await ask('GET_CURRENT_PROGRAMS_BATCH',{channelIds:c,options:{nowMs:now,sourceUrls:[at+'large']}});await ask('EPG_GET_PROGRAM_COVERAGE',{channelIds:c,fromMs:now-H,toMs:now+3*H,sourceUrls:[at+'large']});await ask('EPG_GET_PROGRAMS_FOR_CHANNELS',{channelIds:c,fromMs:now-H,toMs:now+3*H});await ask('DB_SEARCH_EPG_PROGRAMS','number 599',50);await ask('EPG_GET_CHANNELS');
  big=big.replaceAll('Show 11<','Show 11 new<');await fetch('large',true);await ask('DB_SEARCH_EPG_PROGRAMS','show 11 new',500);
  // Sources that nobody asks for any more
  await ask('EPG_RECONCILE_SOURCES',{urls:[at+'plain.xml']});await ask('DB_SET_APP_STATE','m3u-playlists-indexeddb-to-sqlite-v1','1');
  await ask('DB_UPSERT_APP_PLAYLIST',{_id:'99999999-9999-4999-8999-999999999999',title:'M',url:'http://m.invalid/a.m3u',count:0,playlist:{items:[]},epgUrls:[at+'pack.xml.gz'],favorites:[],recentlyViewed:[]});
  await ask('EPG_CLEAR_SOURCE',{sourceUrl:at+'plain.xml'});await look();await ask('EPG_CLEAR_SOURCE',{sourceUrl:' '});
  await ask('EPG_RECONCILE_SOURCES',{urls:[at+'other.xml'],epgEnabled:true});await look();
  await ask('EPG_SET_ENABLED',false);await ask('EPG_SET_ENABLED',true);
  await ask('EPG_CLEAR_ALL');await look();await fetch('plain.xml');
 }finally{s.closeAllConnections();s.close();}
};
// Allowed files and their settings, before both sides start.
exports.before=(dir,make)=>{
 const d=path.join(dir,'guides');fs.mkdirSync(d,{recursive:true});fs.writeFileSync(path.join(d,'guide.xml'),good);fs.writeFileSync(path.join(d,'guide.xml.gz'),zlib.gzipSync(good));
 const xz=['C:/Program Files/Git/mingw64/bin/xz.exe'].find(x=>fs.existsSync(x));exports.xz=!!xz;if(xz)fs.writeFileSync(path.join(d,'guide.xml.xz'),require('node:child_process').execFileSync(xz,['-c'],{input:good}));
 for(const x of make)fs.writeFileSync(path.join(x,'Profile/config.json'),JSON.stringify({TRUSTED_LOCAL_EPG_SOURCES:['guide.xml','guide.xml.gz','guide.xml.xz','missing.xml'].map(f=>path.join(d,f))}));
 return d;
};
