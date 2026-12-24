window.checkPlayers=async({embedded:p},catalog)=>{
 const wait=n=>new Promise(r=>setTimeout(r,n));
 const check=(ok,msg)=>{if(!ok)throw Error(msg)};
 const status=()=>p.call('status');
 async function until(fn,label){
  let s;
  for(let i=0;i<60;i++){await wait(150);s=await status();if(fn(s))return s;}
  throw Error(label+' '+[s.position,s.video,s.audio,s.paused,s.ended,s.chapters]);
 }
 check(catalog.preferences().player==='embedded-mpv','default');
 const source={type:'network',url:'http://127.0.0.1:'+window.fixturePort+'/clip'};
 await p.open(source);
 await until(s=>s.position>0.25&&s.video&&s.audio&&s.audio!=='null','decode');
 await p.control('pause');await wait(250);
 const t=(await status()).position;await wait(350);
 check((await status()).paused&&Math.abs((await status()).position-t)<.05,'pause');
 await p.control('pause');
 await until(s=>s.ended,'disconnect');
 await p.control('reconnect');
 await until(s=>s.position>.4&&!s.ended&&s.chapters===2,'reconnect');
 await p.control('seek',4);
 await until(s=>s.position>=3.9&&s.position<6,'seek');
 await p.control('chapter',1);
 await until(s=>s.chapter===1,'chapter');
 await p.control('volume',12);await p.control('speed',1.25);await p.control('aspect',1.5);
 await until(s=>s.volume===12&&s.speed===1.25&&s.aspect===1.5,'controls');
 await p.control('fit',1);await until(s=>s.fit===1,'fill');await p.control('fit',2);await until(s=>s.fit===2,'stretch');await p.control('fit',0);await until(s=>s.fit===0,'fit');
 await p.control('seek',5);await until(s=>s.position>=4.9,'before steps');
 await Promise.all([10,10].map(n=>p.control('step',n)));
 await until(s=>s.position>=24.5&&s.position<32,'accumulated steps');
 const ratios=[];let dpi;
 for(const scale of [1,1.25]){
  await p.call('zoom',{scale});await wait(400);
  const b=await p.bounds(),rect=p.screen.getBoundingClientRect();
  dpi=b.dpi;ratios.push(devicePixelRatio);
  check(b.visible&&b.dpi>0&&b.width===Math.round(rect.width*devicePixelRatio)&&b.height===Math.round(rect.height*devicePixelRatio),'bounds '+JSON.stringify(b)+' '+[rect.width,rect.height,devicePixelRatio]);
  const r=p.bar.lastChild.getBoundingClientRect();
  check(r.top>=rect.bottom&&p.bar.getRootNode().elementFromPoint(r.x+3,r.y+3)===p.bar.lastChild,'overlay');
 }
 check(ratios[0]!==ratios[1],'scale');
 await p.call('zoom',{scale:1});
 const before=await p.bounds();
 check(await p.call('fullscreen'),'enter');await wait(600);
 check((await p.bounds()).width>before.width,'fullscreen size');
 check(!await p.call('fullscreen'),'exit');await wait(500);
 await p.call('focus');await wait(300);p.bar.lastChild.focus();check(document.hasFocus()&&p.bar.getRootNode().activeElement===p.bar.lastChild,'focus');
 await p.control('seek',1);await wait(300);
 await p.control('record');await wait(1200);await p.control('record');
 await p.control('record');await wait(6500);await p.control('record');
 await p.stop();check(!(await p.bounds()).visible,'hidden');
 await p.open(source);await until(s=>s.position>.2,'reopen');
 await p.control('frame');
 document.title='Profile OK Embedded '+dpi;
};
