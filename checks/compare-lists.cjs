'use strict';
// Lists of downloads and recordings and the other requests that keep Node resting, for compare.cjs.
const fs=require('node:fs'),path=require('node:path'),{createHash}=require('node:crypto'),{DatabaseSync}=require('node:sqlite');
// Before Node starts: it reads its picture folder once and removes what no download uses.
exports.seed=dirs=>{
 const both=f=>dirs.forEach(d=>{const db=new DatabaseSync(path.join(d,'databases',d.endsWith(' node')?'iptvnator.db':'iptvcraft.db'));db.exec('PRAGMA busy_timeout=5000');try{f(db,d);}finally{db.close();}});
 const art='http://img.invalid/poster/a.jpg',still='https://img.invalid/images/ä b.png',key=u=>createHash('sha256').update(new URL(u).href).digest('hex');
 const snap={version:1,language:'en',mediaKind:'movie',title:'T',plot:'P',year:2020,rating:7.5,posterUrl:art,cast:[{name:'A',role:'B',profileUrl:'https://image.tmdb.org/x.jpg'}],episode:{title:'e',seasonNumber:1,episodeNumber:2,stillUrl:new URL(still).href}};
 const there=path.join(dirs[0],'..','there.ts');fs.writeFileSync(there,'12345');fs.mkdirSync(path.join(dirs[0],'..','folder.ts'));
 for(const d of dirs){const p=path.join(d,'Profile/download-artwork');fs.mkdirSync(p,{recursive:true});fs.writeFileSync(path.join(p,key(art)+'.jpg'),'x');fs.writeFileSync(path.join(p,key(still)+'.webp'),'x');}
 both((db,d)=>{
  const add=db.prepare('INSERT INTO downloads(playlist_id,xtream_id,content_type,programme_start,catchup,title,url,file_path,poster_url,request_headers,metadata_snapshot,status,bytes_downloaded,total_bytes,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)');
  const row=(i,type,status,file,snapshot,poster,catchup=null)=>add.run(i%2?'p1':'p2',i,type,0,catchup,'D'+i,'http://s.invalid/movie/u/p/'+i+'.ts',file,poster,'{"User-Agent":"x"}',snapshot,status,i*10,i%3?null:100,'2026-01-0'+(9-i)+' 10:00:00');
  row(1,'vod','completed',there,JSON.stringify(snap),art);row(2,'episode','completed',there+'x',JSON.stringify({...snap,mediaKind:'series'}),null);row(3,'vod','failed',null,null,art);row(4,'vod','paused',there,'{broken',still);
  row(5,'vod','completed',path.join(d,'..','folder.ts'),'[]','not an address');row(6,'vod','canceled',there,null,null);row(7,'catchup','completed',null,null,null,JSON.stringify({startTimestamp:5,stopTimestamp:9}));row(8,'vod','completed',there,'',' http://img.invalid/poster/a.jpg ');
  const rec=db.prepare('INSERT INTO recordings(session_id,owner_pid,status,file_path,file_size_bytes,channel_name,playlist_id,source_type,program_title,programs_json,error_message,started_at,ended_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)');
  const progs=JSON.stringify([{title:' A ',start:'2026-01-01T10:00:00Z',stop:'2026-01-01T11:00:00Z',description:' d '},{title:'',start:'x',stop:'y'},{title:'B',start:'x'.repeat(70),stop:'y'},{title:'C'.repeat(600),start:'1',stop:'2',description:5},null,'x']);
  rec.run('s',1,'completed',there,5,'One','p1','xtream','P',progs,null,'2026-01-01T10:00:00.000Z','2026-01-01T11:00:00.000Z');rec.run(null,null,'interrupted',there+'x',null,'Two','p2',null,null,'[]','lost','2026-01-03T10:00:00.000Z',null);
  rec.run('s',null,'failed',there,null,'Three',null,null,null,'nonsense',null,'2026-01-02T10:00:00.000Z',null);rec.run('s',null,'failed',there,3,'Four','p1','m3u',null,null,null,'2026-01-04T10:00:00.000Z',null);rec.run('s',null,'completed',path.join(d,'..','folder.ts'),3,'Five','p1','m3u',null,JSON.stringify(Array(65).fill({title:'a',start:'b',stop:'c'})),null,'2026-01-05T10:00:00.000Z',null);
 });
};
exports.run=async ask=>{
 const lists=async()=>{for(const c of ['DOWNLOADS_GET_LIST','RECORDINGS_GET_LIST'])for(const a of [[],[undefined],[null],[''],['p1'],['none']])await ask(c,...a);for(const c of ['DOWNLOADS_GET','RECORDINGS_GET'])for(const i of [1,2,3,4,5,6,7,8,99])await ask(c,i);};
 for(const c of ['EMBEDDED_MPV_SUPPORT','EMBEDDED_MPV_PREPARE'])await ask(c);
 await lists();
};
