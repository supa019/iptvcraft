'use strict';
// Playlists from addresses and files, good and odd, for compare.cjs.
const http=require('node:http'),zlib=require('node:zlib'),fs=require('node:fs'),path=require('node:path');
exports.run=async(ask,n,r,dirs)=>{
 const dir=path.join(dirs[0],'..'),guide=(k,c)=>`http://g.invalid/guides/${c}/${k}.xml`;
 const odd=['#EXTM3U x-tvg-url="http://g.invalid/a.xml,http://g.invalid/b.xml.gz" url-tvg=\'https://g.invalid/c.xml\' my-TVG-URL="" refresh=1','',
  '#EXTINF:-1 tvg-id="a.uk" tvg-name="A, \'n" tvg-logo="http://l.invalid/a.png" group-title="News; x" tvg-rec="3" tvg-shift="-2" radio="true",Name, with "quotes" ="x" and more','http://s.invalid/1.ts|User-Agent=Foo Bar&Referer=http://r.invalid/',
  '#KODIPROP:inputstream.adaptive.license_type=clearkey','#kodiprop:inputstream.adaptive.license_key=00112233445566778899aabbccddeeff:ffeeddccbbaa99887766554433221100','#EXTINF:0 http-user-agent="UA" catchup="default" catchup-days="7" catchup-source="?utc={utc}" timeshift="5" lang="de" tvg-ID="",Two','#EXTVLCOPT:http-referrer="http://x.invalid"','#EXTVLCOPT:http-user-agent=VLC "z"','#EXTGRP:"Group; 2"','# remark','','  http://s.invalid/2.m3u8  ',
  '#EXTINF:-1,Lost','#EXTINF:-1 tvg-id=noquotes ="empty" x="y',' | http://no.invalid','http://s.invalid/3?user-agent=inline&b=1','stray line','#EXTGRP:stray',
  '#KODIPROP:inputstream.adaptive.drm_legacy=org.w3.clearkey|ABEiM0RVZneImaq7zN3u_w:_-7dzLuqmYh3ZlVEMyIRAA','#EXTINF:-1,Drm','http://s.invalid/4','#KODIPROP:inputstream.adaptive.license_type=com.widevine.alpha','#EXTINF:-1,Drm2','http://s.invalid/5',
  '#KODIPROP:inputstream.adaptive.license_key={"keys":[{"kid":"ABEiM0RVZneImaq7zN3u/w==","k":"00112233-44556677-8899aabbccddeeff"}]}','#EXTINF:-1,Drm3','http://s.invalid/6','#KODIPROP:inputstream.adaptive.license_key={"00112233445566778899aabbccddeeff":5}','#EXTINF:-1,Drm4','http://s.invalid/7','#KODIPROP:inputstream.adaptive.license_type=clearkey','#KODIPROP:inputstream.adaptive.license_key=a:b:c','#EXTINF:-1 группа="ы" tvg-name="Ünï",Ünïcode 😀 ﻿','http://s.invalid/ü|','#EXTINF:-1,Open end','# last\r'].join('\r\n');
 const many=(extra,items='')=>`#EXTM3U url-tvg="${['uk-en','de-de','fr-fr','pl','es-es','it-it','uk-cy'].map((c,i)=>guide(i,c)).join(',')}"${extra}\n#EXTINF:-1 tvg-id="x" ${items},A\nhttp://s.invalid/1\n`;
 const lists={odd,bom:'\uFEFF\n \n#extm3u\n#EXTINF:-1,A\nhttp://s.invalid/1',empty:'',none:'#EXTM3U',html:'<html>',number:'12',json:'{"error":"x"}',string:JSON.stringify('#EXTM3U\n#EXTINF:-1,J\nhttp://j.invalid'),many:many(''),country:many('','tvg-country="UK;DE"'),language:many('','tvg-language="Polish"'),suffix:many('').replace('tvg-id="x"','tvg-id="x.fr"'),tvg:'#EXTM3U tvg-url="http://g.invalid/t.xml" x-tvg-url=http://g.invalid/u.xml\n',cr:'#EXTM3U\r#EXTINF:-1,A\rhttp://x.invalid'};
 const big=n=>'#EXTM3U\n'+Array.from({length:n},(_,i)=>`#EXTINF:-1 tvg-id="c${i}.de" tvg-name="Channel ${i}" tvg-logo="http://l.invalid/${i}.png" group-title="Group ${i%300}",Channel ${i}\nhttp://s.invalid/live/u/p/${i}.ts\n`).join('');
 const seen=[];let large;
 const s=http.createServer((q,a)=>{const u=q.url.slice(1);seen.push(u+' '+(q.headers['user-agent']||'')+' '+q.method+' '+(q.headers.range||'')+' '+(q.headers.referer||'')+' '+(q.headers.accept||''));const k=u.split('/')[0];
  if(k==='slow')return;if(k==='gone')return a.writeHead(404).end('x');if(k==='auth')return a.writeHead(401).end();if(k==='moved')return a.writeHead(302,{Location:'/odd/moved.m3u'}).end();if(k==='cut'){a.writeHead(200,{'Content-Length':'999'});a.write('#EXTM3U');return setTimeout(()=>a.destroy(),20);}
  if(k==='gzip')return a.writeHead(200,{'Content-Encoding':'gzip'}).end(zlib.gzipSync(odd));if(k==='latin')return a.end(Buffer.from('#EXTM3U\n#EXTINF:-1,Caf\xe9\nhttp://x.invalid','latin1'));if(k==='large')return a.end(large);a.end(lists[k]??'?');});
 await new Promise(r=>s.listen(0,'127.0.0.1',r));const at=`http://127.0.0.1:${s.address().port}/`;ask.ids(true);
 try{
  for(const k of [...Object.keys(lists),'gone','auth','moved','cut','gzip','latin']){await ask('fetch-playlist-by-url',at+k,k==='odd'?undefined:'T '+k);fs.writeFileSync(path.join(dir,k+'.m3u'),lists[k]??'');}
  await ask('fetch-playlist-by-url',at+'odd/',undefined,{userAgent:' Own ',background:true});await ask('fetch-playlist-by-url',at+'odd/name.m3u',null,{});await ask('fetch-playlist-by-url','http://127.0.0.1:1/x','T');await ask('fetch-playlist-by-url','http://nowhere.invalid/x','T');await ask('fetch-playlist-by-url','ftp://x.invalid/x','T');await ask('fetch-playlist-by-url','nothing','T');
  for(const f of ['odd.m3u','html.m3u','missing.m3u'])await ask('update-playlist-from-file-path',path.join(dir,f),'F');
  let i=0;const refresh=(x,...a)=>ask('PLAYLIST:REFRESH',{operationId:'op'+ ++i,playlistId:'p',...x},...a);
  await refresh({url:at+'odd',title:'R',userAgent:'UA'});await refresh({url:at+'odd/file.m3u'});await refresh({url:at+'html',title:'R'});await refresh({url:at+'gone',title:'R'});await refresh({filePath:path.join(dir,'odd.m3u'),title:'F'});await refresh({filePath:path.join(dir,'missing.m3u'),title:'F'});
  const p=refresh({url:at+'slow',title:'S'});while(seen.filter(x=>x.startsWith('slow')).length<2)await new Promise(r=>setTimeout(r,20));const c=await Promise.all([n,r].map(x=>x.ask('PLAYLIST:CANCEL_REFRESH',['op'+i])));if(!c.every(x=>x.ok?.success))ask.bad('cancel '+JSON.stringify(c));await p;await ask('PLAYLIST:CANCEL_REFRESH','nobody');
  const pl=(id,x)=>({_id:id,title:'P'+id,importDate:'2026-01-01',autoRefresh:true,...x});
  await ask('AUTO_UPDATE',[pl('1',{url:at+'odd',userAgent:'Z',favorites:['a']}),pl('2',{filePath:path.join(dir,'many.m3u')}),pl('3',{url:at+'gone'}),pl('4',{}),pl('5',{url:at+'none',importDate:undefined}),pl('6',{url:at+'number',filePath:'x'})],{});await ask('AUTO_UPDATE',[]);
  for(const c of ['STREAM_PROBE_URL','XTREAM_PROBE_URL'])for(const [u,x] of [['odd',{}],['odd',{method:'GET',userAgent:' P ',referer:'http://r.invalid',origin:'http://o.invalid'}],['gone',{}],['moved',{method:'GET'}]])await ask(c,{url:at+u,...x});
  await ask('STREAM_PROBE_URL',{url:'http://127.0.0.1:1/'});await ask('STREAM_PROBE_URL',{url:'file:///x'});await ask('STREAM_PROBE_URL',{url:'http://nowhere.invalid/'});
  await ask('write-file',path.join(dir,'secret.txt'),'x');
  large=big(60000);await ask('fetch-playlist-by-url',at+'large','Large');
  const twice={};for(const x of seen)twice[x]=(twice[x]||0)+1;for(const [k,v] of Object.entries(twice))if(v%2)ask.bad('sent by one side only: '+k);
 }finally{ask.ids(false);s.closeAllConnections();s.close();}
};
