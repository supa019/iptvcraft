window.checkHosted=async host=>{
 const port=window.fixturePort;
 const check=(ok,why)=>{if(!ok)throw Error(why)};
 const api=host.api;
 const {sources,catalog}=window.iptvcraft;
 const list='#EXTM3U\n#EXTINF:-1,Local\nhttp://127.0.0.1:'+window.mediaPort+'/test.ts\n';
 const config={port,address:'127.0.0.1'};
 const info=await host.start(config);
 check(info.ready,'start');
 const result=await api('/sources/demo',{id:'demo',kind:'m3u-text',title:'Local',rawM3u:list},'PUT',{'if-none-match':'*'});
 check(result.status===201,'create '+result.status);
 await host.pull('demo');
 check(sources.list().includes('demo')&&catalog.browse({rail:'Live TV'}).length===1,'source pull');
 check((await host.tunnel('status')).state==='unavailable','optional connector');
 const server='http://127.0.0.1:'+window.mediaPort;
 await sources.run({id:'xt',kind:'xtream',username:'fixture',password:'fixture',url:server});await catalog.reload();
 await host.push('xt');
 await host.push('xt',true);
 await host.pull('xt',true);
 const movie=catalog.browse({rail:'Movies'})[0];
 await catalog.favorites([movie.key],'add');await catalog.select(movie.key);
 await host.refresh();await host.sync('xt',true);
 const user=(await api('/user-state')).body;
 check(user.entries['xtream-favorites'].xt[0]==='movie:17'&&user.entries['xtream-recent-items'].xt[0].id==='movie:17','publish');
 await catalog.favorites([movie.key],'remove');await catalog.clearHistory([movie.key]);await host.sync('xt',false);
 check(catalog.get(movie.key).favorite&&catalog.browse({rail:'History'})[0]?.key===movie.key,'merge');
 // The remote client talks to the same listener over HTTP with its own token.
 const link=host.remote,origin='http://127.0.0.1:'+port;
 check(!(await link.connect(origin,'x'.repeat(20))).authorized,'bad token');
 check(!(await link.status()).saved,'rejected token stored');
 const approve=(async()=>{for(let i=0;i<60;i++){
  const mine=(await api('/devices')).body.pending.find(x=>x.name==='Second PC');
  if(mine)return api('/device-pairing/approve',{claimId:mine.claimId});
  await new Promise(r=>setTimeout(r,100));
 }throw Error('no remote claim');})();
 check((await link.pair(origin,'Second PC')).authorized,'pair remote');await approve;
 await sources.run({id:'radio',kind:'m3u',url:server+'/list.m3u'});
 await link.push('radio');await sources.remove('radio');await link.refresh();await link.pull('radio');
 check(sources.read('radio').items[0].title==='Remote','remote round trip');
 await link.leave('disconnect');
 let offline=false;try{await link.refresh();}catch{offline=true;}
 check(offline&&(await link.status()).saved===origin,'disconnect');
 check((await link.resume()).authorized,'resume saved');
 await link.leave('forget');check(!(await link.status()).saved,'forget');
 const second=(await api('/devices')).body.devices.find(x=>x.name==='Second PC');
 await api('/devices/'+second.id,undefined,'DELETE');
 await sources.remove('radio');await catalog.reload();
 const devices=async()=> (await api('/devices')).body;
 for(let i=0;i<100;i++){
  const {pending}=await devices();
  if(pending.length){
   check(pending[0].name==='Fixture','client');
   check((await api('/device-pairing/approve',{claimId:pending[0].claimId})).status===204,'approve');
   break;
  }
  await new Promise(r=>setTimeout(r,120));
 }
 for(let i=0;i<100;i++){
  if((await devices()).devices.length&&catalog.selected()?.title==='Local')break;
  await new Promise(r=>setTimeout(r,120));
 }
 check(catalog.selected()?.title==='Local','remote command');
 const player=window.iptvcraft.players.embedded;
 for(let i=0;i<50;i++){
  const state=await player.call('status');
  if(state.position>0&&state.muted)break;
  await new Promise(r=>setTimeout(r,100));
 }
 const current=await player.call('status');check(current.position>0&&current.muted,'remote mute');
 await player.stop();
 await host.stop();check(!await host.info(),'stop');
 const next=await host.start(config);check(next.instanceId===info.instanceId,'restart');
 check((await devices()).devices.length===1,'durable device');
 document.title='Profile OK Hosted';
};
