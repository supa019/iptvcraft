window.checkPlayers=async (p,catalog)=>{
 const wait=ms=>new Promise(r=>setTimeout(r,ms));
 const check=(v,msg)=>{if(!v)throw Error(msg);};
 async function reject(fn,msg){
  try{await fn();}catch(e){if(String(e)===msg)return;throw e;}
  throw Error('accepted '+msg);
 }
 let step='paths';
 try{
  const local={type:'local'},saved={type:'saved',key:'b'.repeat(32)+'.ts'};
  const flags=await p.available();
  check(!flags.mpv&&!flags.vlc,'unavailable');
  await reject(()=>p.open('mpv',local),'missing');
  await reject(()=>p.open('vlc',local),'binary');
  for(const key of ['mpv','vlc'])await p.reset(key);
  const ready=await p.available();
  check(ready.mpv&&ready.vlc,'bundled');
  for(const key of ['vlc','mpv','cancel','escape']){
   const choice=p.choose();
   let dialog;
   for(let i=0;i<50&&!dialog;i++){await wait(20);dialog=document.querySelector('[aria-label="Choose external player"]');}
   if(key==='escape')dialog.close();else dialog.querySelector('[value="'+key+'"]').click();
   check(await choice===(['mpv','vlc'].includes(key)?key:null),'picker');
  }
  step='safe args';
  await reject(()=>p.open('mpv',{type:'network',url:'--script=bad'}),'invalid');
  await reject(()=>p.open('vlc',{type:'network',url:'http://127.0.0.1/\nquit'}),'invalid');
  await reject(()=>p.open('vlc',local,{headers:{Referer:'x\r\nextra'}}),'header');
  await reject(()=>p.open('mpv',{type:'saved',key:'../outside.ts'}),'file');
  await reject(()=>p.open('mpv',{type:'saved',key:'a'.repeat(32)+'.ts'}),'missing media');
  const events=[];
  const off=p.subscribe(rows=>events.push(rows.length));
  for(const player of ['mpv','vlc']){
   step=player+' open';
   const first=await p.open(player,local);
   const id=first.id;
   const command=(type,opts)=>p.control(id,type,opts);
   step=player+' decode';
   let state;
   for(let i=0;i<20;i++){
    await wait(160);
    state=await command('status');
    if(state.audio&&state.video&&state.position>0&&state.duration>=22)break;
   }
   check(state.audio&&state.video&&state.position>0&&state.duration>=22,JSON.stringify(state));
   step=player+' pause';
   await command('pause');await wait(1450);
   const paused=await command('status');
   check(paused.paused,JSON.stringify(paused));
   step=player+' resume';
   await command('resume');await wait(300);
   check(!(await command('status')).paused,'resume');
   await command('volume',{percent:40});
   await command('fullscreen');await command('fullscreen');
   await reject(()=>command('volume',{percent:101}),'invalid');
   step=player+' seek';
   await command('seek',{seconds:8});await wait(600);
   state=await command('status');
   check(state.position>=6&&state.position<13,JSON.stringify(state));
   step=player+' reuse';
   const second=await p.open(player,saved,{start:3});
   check(second.id===id,'different PID');
   await wait(800);
   state=await command('status');
   check(state.position>=1&&state.position<7&&state.video&&state.audio,JSON.stringify(state));
   step=player+' close';
   await p.close(id);
   await reject(()=>command('status'),'session');
   check(!(await p.list()).length,'stale session');
  }
  check(events.includes(1)&&events.includes(0),'events');off();
  step='library picker';
  const base='http://127.0.0.1:'+window.fixturePort;
  await window.iptvcraft.sources.run({kind:'xtream',id:'Local',url:base,username:'fixture',password:'test',headers:{'User-Agent':'Craft-Test','Referer':base+'/home'}});
  await catalog.reload();
  const movie=catalog.browse({rail:'Movies'})[0];
  const [episode]=await catalog.episodes(catalog.browse({rail:'Series'})[0].key);
  for(const [item,player] of [[movie,'vlc'],[episode,'mpv']]){
   step=player+' library launch';
   await catalog.progress([{id:item.key,seconds:5,duration:24}]);
   const launch=p.play(item.key,null,true);
   let dialog;
   for(let i=0;i<50&&!dialog;i++){await wait(20);dialog=document.querySelector('[aria-label="Choose external player"]');}
   dialog.querySelector('[value="'+player+'"]').click();
   const result=await launch;
   await wait(1400);
   const live=await p.control(result.id,'status');
   check(live.player===player&&live.position>=3&&live.audio&&live.video,JSON.stringify(live));
   await p.close(result.id);
   check(catalog.get(item.key).progress.seconds>=3&&catalog.preferences().player==='embedded-mpv','position or default');
  }
  step='exit';
  await p.open('mpv',local,{reuse:false});
  await p.open('vlc',saved,{reuse:false});
  check((await p.list()).length===2,'concurrent');
  document.title='Profile OK Players';
 }catch(e){throw Error(step+' '+String(e));}
};
