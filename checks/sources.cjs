'use strict';
process.env.IPTVCRAFT_PANELS='1'; // The small panels of the shell, debug builds only.
const {createServer}=require('node:http'),{gzipSync}=require('node:zlib'),{execFile}=require('node:child_process');
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict'),{promisify}=require('node:util');
const target=path.resolve(__dirname,'../target'),root=fs.mkdtempSync(path.join(target,'Source test '));
console.log(root);
const exe=path.join(root,'IPTVCraft.exe');
fs.copyFileSync(path.join(target,'debug/iptvcraft-shell.exe'),exe);
const counts={},links=[],pagesSeen=new Set();
let base;
const server=createServer((req,res)=>{
 const {pathname:p,searchParams:q}=new URL(req.url,base);
 if(p==='/oversize.gz'){res.end(gzipSync(Buffer.alloc(32*1024*1024+1,65)));return;}
 const headers=req.headers;
 counts[p]=(counts[p]||0)+1;
 const deny=()=>{res.writeHead(400);res.end();};
 const send=obj=>res.end(JSON.stringify(obj));
 if(p==='/list'){
  if(headers['user-agent']!=='Fixture'||headers.referer!==base+'/home'||headers.origin!==base)return deny();
  return res.end(`#EXTM3U url-tvg="${base}/guide.gz"
#EXTINF:-1 tvg-id="tv" group-title="Local" catchup-days="2" catchup-source="${base}/archive/{utc}/{duration}",Québec, HD
#EXTVLCOPT:http-user-agent=Player
/live
#EXTINF:-1,Duplicate
/live`);
 }
 if(p==='/moved'){res.writeHead(302,{Location:base.replace('127.0.0.1','localhost')+'/landed'});return res.end();}
 if(p==='/near'){res.writeHead(307,{Location:'landed-near'});return res.end();}
 if(p==='/landed')return headers.cookie||headers.authorization?deny():res.end('foreign ok');
 if(p==='/landed-near')return headers.cookie==='a=b'?res.end('same ok'):deny();
 if(p==='/loop'){res.writeHead(302,{Location:'/loop'});return res.end();}
 if(p.startsWith('/live/'))return res.end();
 if(p==='/slow'){
  const timer=setInterval(()=>res.write('x'.repeat(8192)),20);
  res.on('close',()=>clearInterval(timer));return;
 }
 if(p==='/bad')return res.end('#EXTM3U\n#EXTINF:-1,Dangling');
 if(p==='/invalid.xml')return res.end('<tv><programme start="invalid"/></tv>');
 if(p==='/player_api.php'){
  if(q.get('username')!=='a b'||q.get('password')!=='a&b')return deny();
  switch(q.get('action')){
   case null:return send({user_info:{auth:1,status:'Active'},server_info:{timezone:'America/Halifax'}});
   case 'get_live_streams':return send([{stream_id:1,name:'News',epg_channel_id:'tv'}]);
   case 'get_vod_streams':return send([{stream_id:1,name:'Film'}]);
   case 'get_series':return send([{series_id:1,name:'Show',category_id:4}]);
   case 'get_series_categories':return send([{category_id:4,category_name:'Drama'}]);
   case 'get_vod_info':return send({info:{plot:'Provider plot',cast:'Fixture Actor',tmdb_id:7},movie_data:{container_extension:'mkv'}});
   default:return deny();
  }
 }
 if(p==='/portal.php'){
  if(!headers.cookie?.includes('mac=00%3A11%3A22%3A33%3A44%3A55'))return deny();
  if(q.get('action')==='handshake')return send({js:{token:'fixture'}});
  if(headers.authorization!=='Bearer fixture')return deny();
  if(q.get('action')==='get_profile')return send({js:{id:1}});
  if(q.get('action')==='get_all_channels')return send({js:{data:[{id:1,name:'Local',cmd:'ffmpeg http://localhost/ch/1_',tv_genre_id:5},{id:2,name:'Static',cmd:'ffmpeg '+base.replace('127.0.0.1','192.0.2.1')+'/fixed',use_http_tmp_link:'0',use_load_balancing:0}]}});
  if(q.get('action')==='get_genres')return send({js:[{id:5,title:'City'}]});
  if(q.get('action')==='get_categories')return send({js:[{id:6,title:q.get('type')==='vod'?'Cinema':'Box sets'}]});
  if(q.get('action')==='create_link'){
   links.push([q.get('type'),q.get('cmd'),q.get('series')]);
   if(q.get('cmd')==='foreign')return send({js:{cmd:'ffmpeg http://media.invalid/x.mkv'}});
   return send({js:{cmd:'ffmpeg /play/'+links.length+'.mkv?token=once'}});
  }
  if(q.get('action')==='get_ordered_list'){
   const p=Number(q.get('p')),movie=q.get('movie_id');
   if(q.get('type')==='series'){
    if(movie)return send({js:{total_items:1,data:p===1?[{id:'9:2',name:'Season 2',series:[1,2],cmd:'season-two'}]:[]}});
    return send({js:{total_items:1,data:p===1&&!q.get('search')?[{id:9,name:'Boxed',category_id:6}]:[]}});
   }
   if(movie==='32'){
    if(q.get('episode_id'))return send({js:{data:p===1?[{id:77,is_file:1,file_type:'video',protocol:'custom',cmd:'raw'}]:[],total_items:1}});
    if(q.get('season_id'))return send({js:{data:p===1?[{id:501,is_episode:true,series_number:4,name:'Fourth'}]:[],total_items:1}});
    return send({js:{data:p===1?[{id:50,is_season:true,season_number:3,video_id:32}]:[],total_items:1}});
   }
   if(q.get('search'))return send({js:{total_items:1,data:p===1?[{id:900,name:'Deep '+q.get('search'),category_id:6,cmd:'deep'}]:[]}});
   pagesSeen.add(p);
   // Page 41 must never be requested.
   return send({js:{total_items:5000,max_page_items:1,data:[p===1?{id:31,name:'Movie',category_id:6,cmd:'movie-cmd'}:p===2?{id:32,name:'Nested',category_id:6,is_series:'1'}:{id:1000+p,name:'Filler '+p,category_id:6,cmd:'foreign'}]}});
  }
  return deny();
 }
 if(p==='/guide.gz'){
  const item='<programme channel="tv" start="20261220113000 -0330" stop="20261220160000 +0000"><title>Café &amp; TV</title></programme>';
  return res.end(gzipSync(`<tv><channel id="tv"><display-name>Québec</display-name></channel>
  ${item}${item}
  <programme channel="two" start="20261220150000 Z" stop="20261220160000 Z"><title>News</title></programme>
  <programme channel="tv" start="20261220163000 +0100" stop="20261220173000 +0100"><title>Overlap</title></programme></tv>`));
 }
 deny();
});
async function main(){
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 const port=server.address().port;
 base='http://127.0.0.1:'+port;
 async function ui(label){
  const result=await promisify(execFile)('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'profile-ui.ps1'),exe,'Guide',label,'sources'],{windowsHide:true,timeout:35000,env:{...process.env,IPTVCRAFT_TEST_PORT:String(port)}});
  console.log(result.stdout.trim());
 }
 try{await ui('Sources');}finally{server.closeAllConnections();server.close();}
 assert.equal(counts['/guide.gz'],3);assert.equal(counts['/direct'],undefined);
 assert.equal(counts['/player_api.php'],1+4+3+1+1);
 assert.equal(Math.max(...pagesSeen),40);assert.equal(counts['/loop'],6);
 assert.deepEqual(links,[['itv','ffmpeg http://localhost/ch/1_',null],['vod','movie-cmd',null],['vod','season-two','2'],['vod','/media/file_77.mpg',null],['vod','foreign',null]]);
 assert.equal(counts['/slow'],2);
 await ui('Offline');
 console.log('Provider, XMLTV and offline checks passed',counts);
}
main().catch(e=>{console.error(e.stderr||e.message);process.exitCode=1;});
