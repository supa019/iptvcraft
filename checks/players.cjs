'use strict';
process.env.IPTVCRAFT_PANELS='1'; // The small panels of the shell, debug builds only.
const work=require('./player-input.cjs');
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict'),{execFileSync}=require('node:child_process');
const profile='Players'+Date.now(),data=path.join(work,'Data/Profiles/user-'+profile+'/active'),downloads=path.join(data,'Downloads');
const exe=path.join(work,'IPTVCraft.exe');
fs.mkdirSync(downloads,{recursive:true});
fs.copyFileSync(path.resolve(work,'../debug/iptvcraft-shell.exe'),exe);
const ts=path.join(downloads,'Local & 100% 東京.ts');
const run=(cmd,args)=>execFileSync(cmd,args,{windowsHide:true,timeout:80000,encoding:'utf8'});
run('ffmpeg.exe',['-hide_banner','-loglevel','error','-nostdin','-f','lavfi','-i','testsrc2=duration=24:size=320x180:rate=25','-f','lavfi','-i','sine=frequency=440:duration=24','-c:v','mpeg2video','-c:a','mp2','-f','mpegts',ts]);
fs.copyFileSync(ts,path.join(downloads,'craft-'+'b'.repeat(32)+'.ts'));
fs.writeFileSync(path.join(data,'mpv.exe.path'),path.join(data,'missing','mpv.exe'));
fs.writeFileSync(path.join(data,'vlc.exe.path'),path.join(data,'vlc.exe'));
fs.writeFileSync(path.join(data,'vlc.exe'),'invalid');
console.log(profile);
const vod=path.join(downloads,'Fixture.mp4');
run('ffmpeg.exe',['-loglevel','error','-nostdin','-i',ts,'-c:v','mpeg4','-c:a','aac','-movflags','+faststart',vod]);
const bytes=fs.readFileSync(vod),seen=new Set();
const server=require('node:http').createServer((req,res)=>{
 const u=new URL(req.url,'http://localhost');
 if(u.pathname==='/player_api.php'){
  const payload={
   get_live_streams:[],
   get_vod_streams:[{name:'Fixture Movie',stream_id:1,container_extension:'mp4'}],
   get_series:[{name:'Fixture Show',series_id:2}],
   get_series_info:{episodes:{1:[{id:3,title:'Fixture episode',season:1,episode_num:1,container_extension:'mp4'}]}}
  };
  return res.end(JSON.stringify(payload[u.searchParams.get('action')]??{user_info:{auth:1}}));
 }
 const kind=u.pathname.split('/')[1];
 if(!['movie','series'].includes(kind)){res.writeHead(404);return res.end();}
 if(!seen.has(kind))console.log(kind,req.headers['user-agent'],req.headers.referer?.endsWith('/home'),req.headers.range);
 if(req.headers['user-agent']==='Craft-Test'&&req.headers.referer?.endsWith('/home'))seen.add(kind);
 const first=Number(req.headers.range?.match(/bytes=(\d+)-/)?.[1]??0);
 const last=Math.min(Number(req.headers.range?.split('-')[1]||bytes.length-1),bytes.length-1);
 if(first>=bytes.length){res.writeHead(416);return res.end();}
 res.setHeader('Content-Type','video/mp4');res.setHeader('Accept-Ranges','bytes');
 if(req.headers.range){res.statusCode=206;res.setHeader('Content-Range','bytes '+first+'-'+last+'/'+bytes.length);}
 res.setHeader('Content-Length',last-first+1);
 res.end(bytes.subarray(first,last+1));
});
async function verify(){
 await new Promise(r=>server.listen(0,'127.0.0.1',r));
 try{
 const result=await require('node:util').promisify(require('node:child_process').execFile)('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'profile-ui.ps1'),exe,profile,'Players','players'],{windowsHide:true,timeout:80000,env:{...process.env,IPTVCRAFT_TEST_PORT:String(server.address().port)}});
 console.log(result.stdout.trim());
 assert.deepEqual([...seen].sort(),['movie','series']);
 }finally{
 server.closeAllConnections();server.close();
 const running=run('powershell.exe',['-NoProfile','-Command',`Get-CimInstance Win32_Process -Filter "name='mpv.exe' OR name='vlc.exe'" | Where-Object {$_.ExecutablePath -and $_.ExecutablePath.StartsWith('${work.replaceAll("'","''")}\\Runtime\\')} | Select-Object -ExpandProperty ProcessId`]);
 assert.equal(running.trim(),'','fixture child still running');
 console.log('No fixture player processes left');
}

}
verify().catch(e=>{console.error(e.stderr||e.message);process.exitCode=1;});
