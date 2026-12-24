'use strict';
// A made-up provider with good and broken answers for compare.cjs.
const http=require('node:http'),zlib=require('node:zlib');
exports.start=async()=>{
 const asked=[];let slow=0;
 const films=Array.from({length:40},(_,i)=>({stream_id:i,name:'F'+i,category_id:String(i%3),stream_icon:i%2?'':'http://p/'+i,rating:i%3?'5':''}));
 const handler=(q,r)=>{
  const u=new URL(q.url,'http://x'),a=u.searchParams.get('action'),base=u.pathname.split('/')[1];asked.push([q.method,q.url,q.headers['user-agent'],q.headers.accept,q.headers.authorization].join(' '));
  const send=(s,b,h={})=>{r.writeHead(s,{'Content-Type':'application/json',...h});r.end(b);};
  if(base==='away')return send(302,'',{Location:`http://localhost:${port}${q.url.replace('/away','')}`});
  if(base==='near')return send(307,'',{Location:q.url.replace('/near','/sub')});
  if(base==='loop')return send(302,'',{Location:q.url});
  if(base==='lost')return send(302,'');
  if(base==='bad')return send(302,'',{Location:'ftp://x/'});
  switch(a){
   case 'get_account_info':return send(200,JSON.stringify({user_info:{auth:1,max_connections:'2',username:u.searchParams.get('username')}}));
   case 'gzip':return send(200,zlib.gzipSync(JSON.stringify({a:'é'.repeat(3000)})),{'Content-Encoding':'gzip'});
   case 'text':return send(200,'<html>not json</html>');case 'empty':return send(200,'');case 'bom':return send(200,'\uFEFF{"a":1}');case 'number':return send(200,'5');
   case 'half':return send(200,'[{"name":"cut \\ud83d"},{"name":"\\ud83d\\ude00"}]');case 'latin':return send(200,Buffer.from([0x5b,0x22,0xe9,0x22,0x5d]));case 'big':return send(200,JSON.stringify({n:12345678901234567890,f:1.10,e:1e3}).replace('1.1','1.10'));
   case 's401':return send(401,'{}');case 's403':return send(403,'no');case 's404':case 'get_simple_data_table':return send(404,'{}');case 's500':return send(500,'{"message":"Broken here"}');case 's502':case 'get_simple_date_table':return send(502,'x');
   case 'cut':r.writeHead(200,{'Content-Length':'500'});r.write('[1');setTimeout(()=>r.destroy(),30);return;
   case 'drop':return q.socket.destroy();
   case 'slow':slow++;return;
   case 'get_vod_streams':{const c=u.searchParams.get('category_id');return send(200,JSON.stringify(c?films.filter(f=>f.category_id===c).map(f=>({...f,stream_icon:'http://late/'+f.stream_id,rating:'7'})):films));}
  }
  send(200,JSON.stringify({asked:u.search,path:u.pathname}));
 };
 const s=http.createServer(handler);await new Promise(r=>s.listen(0,r));const port=s.address().port;
 return{port,asked,slow:()=>slow,close:()=>{s.closeAllConnections();s.close();}};
};
exports.run=async(ask,n,r)=>{
 const w=await exports.start(),at=`http://127.0.0.1:${w.port}`,params=(action,more)=>({username:' us er ',password:'p&ss+1',action,...more});
 const one=async(channel,...a)=>{w.asked.length=0;await ask(channel,...a);const half=new Map();for(const x of w.asked)half.set(x,(half.get(x)||0)+1);const odd=[...half].filter(([k,c])=>c%2&&!(c===3&&k.includes('action=drop')));if(odd.length)ask.bad('requests of '+JSON.stringify(a).slice(0,200)+' '+odd.map(o=>o[0]).join(' | '));};
 const go=(action,more={},p)=>one('XTREAM_REQUEST',{url:at,params:params(action,p),...more});
 const all=['get_account_info','gzip','text','empty','bom','number','half','latin','big','s401','s403','s404','get_simple_data_table','get_simple_date_table','s500','s502','drop','cut','other'];
 try{
  for(const a of all)await go(a,{requestId:'r-'+a});
  for(const a of all)await go(a,{probe:{requestId:'p-'+a,deadlineAt:Date.now()+9000}});
  for(const a of all)await go(a,{connectionTest:true});
  await go('get_vod_streams');await go('get_vod_streams',{},{category_id:'1'});await go('other',{userAgent:' My UA '},{n:5,b:true,z:null});
  for(const p of ['/sub/','/sub/get.php','/sub/player_api.php?x=1#y','//','/away','/near','/loop','/lost','/bad'])for(const t of [false,true])await one('XTREAM_REQUEST',{url:at+p,params:params('other'),connectionTest:t});
  for(const url of ['','  ','nonsense','ftp://h','http://a:b@h'])for(const t of [false,true])await one('XTREAM_REQUEST',{url,params:params('x'),connectionTest:t});
  for(const url of ['https://127.0.0.1:'+w.port,'http://127.0.0.1:9','http://nowhere.invalid'])await one('XTREAM_REQUEST',{url,params:params('x'),connectionTest:true});
  // A host that does not answer is left alone after two failures.
  for(let i=0;i<4;i++)await one('XTREAM_REQUEST',{url:'http://nowhere2.invalid',params:params('x')});
  await one('CONNECTIVITY_GUARD_RESET',{url:'http://nowhere2.invalid/x'});await one('CONNECTIVITY_GUARD_RESET',{url:'x'});await one('XTREAM_REQUEST',{url:'http://nowhere2.invalid',params:params('x')});
  // Cancelled and late requests
  const c=ask('XTREAM_REQUEST',{url:at,params:params('slow'),requestId:'c1',sessionId:'s1'});while(w.slow()<2)await new Promise(r=>setTimeout(r,20));
  await ask('XTREAM_CANCEL_SESSION','s1');await c;await ask('XTREAM_CANCEL_SESSION','s1');await ask('XTREAM_CANCEL_SESSION','');
  await ask('XTREAM_REQUEST',{url:at,params:params('slow'),probe:{requestId:'late',deadlineAt:Date.now()+300}});
 }finally{w.close();}
};
