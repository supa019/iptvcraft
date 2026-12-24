window.checkPlayers=async({embedded:p})=>{
 const wait=ms=>new Promise(r=>setTimeout(r,ms));
 const check=(ok,msg)=>{if(!ok)throw Error(msg)};
 const phase=localStorage.getItem('testPhase')?2:1;
 const source={type:'network',url:'http://127.0.0.1:'+window.fixturePort+'/clip'};
 const status=()=>p.call('status'),tracks=()=>p.call('tracks');
 async function until(fn,msg){
  for(let i=0;i<50;i++){if(await fn())return;await wait(100);}
  throw Error(msg);
 }
 const panel=p.captions.dialog,root=p.bar.getRootNode();
 const field=label=>panel.querySelector('[aria-label="'+label+'"]');
 const button=(label,container=p.bar)=>[...container.querySelectorAll('button')].find(b=>b.textContent===label);
 const key=(el,key)=>el.dispatchEvent(new KeyboardEvent('keydown',{key,bubbles:true}));
 const frame=async i=>{await wait(450);await p.control('frame',i)};
 const origin=document.createElement('button');origin.textContent='Fixture';document.body.append(origin);origin.focus();
 await p.open(source);
 await until(async()=> (await status()).position>0.2,'start');
 await p.control('pause');await p.control('seek',2);
 await p.call('subtitle');
 await until(async()=> (await tracks()).some(t=>t.kind==='sub'&&t.selected),'external subtitle');
 await frame(phase===1?1:5);
 const cc=button('CC');cc.focus();key(cc,'c');
 await until(()=>panel.open&&field('Subtitles'),'CC keyboard');
 check(!(await p.bounds()).visible,'modal surface');
 if(phase===2){
  check(field('Size (%)').value==='180'&&field('Text color').value==='#ff0000'&&field('Select preset').options.length===2,'persistence');
  await p.captions.close();await p.stop();document.title='Profile OK Captions 2';return;
 }
 const audio=field('Audio track');
 check(audio.options.length===2&&audio.options[1].text.includes('fra'),'audio labels');
 audio.selectedIndex=1;await audio.onchange();
 await until(async()=> (await tracks()).some(t=>t.lang==='fra'&&t.selected),'audio change');
 const delay=field('Delay (seconds)');delay.value=5;await delay.onchange();
 await p.captions.close();check(root.activeElement===cc&&(await p.bounds()).visible,'focus restore');
 await frame(2);
 await p.captions.open();
 for(const [label,v] of [['Text color','#ff0000'],['Size (%)','180']]){
  const el=field(label);el.value=v;await el.oninput();
 }
 field('Delay (seconds)').value=0;await field('Delay (seconds)').onchange();
 field('Preset name').value='Cinema';button('Save preset',panel).click();
 await until(()=>field('Select preset').value==='Cinema','save');
 button('Reset style',panel).click();await wait(250);
 field('Select preset').value='Cinema';await field('Select preset').onchange();
 await p.captions.close();await frame(3);
 await p.captions.open();
 const sub=field('Subtitles');sub.value=0;await sub.onchange();await p.captions.close();await frame(4);
 await p.add({...source,url:source.url+'2'});
 const rect=()=>p.screen.getBoundingClientRect(),other=()=>p.second.getBoundingClientRect();
 check(rect().width>0&&other().left>=rect().right,'split');
 button('Swap').click();await wait(250);check(other().right<=rect().left,'swap');
 button('Stack / side by side').click();await wait(250);check(other().bottom<=rect().top,'stack');
 key(cc,'2');await until(async()=>root.activeElement===button('Pane 2')&&(await status()).position>.1,'second stream');
 const first=()=>window.__TAURI_INTERNALS__.invoke('desktop',{op:'embedded',pane:0,request:{action:'status'}});
 check((await first()).muted&&!(await status()).muted,'audio follows focus');
 key(cc,'m');await until(async()=> (await status()).muted,'mute');
 await p.captions.open();check(!(await p.bounds()).visible,'second hidden');await p.captions.close();
 check((await p.bounds()).visible,'second restored');
 const initial=rect().width;button('Fullscreen').click();await wait(600);check(rect().width>initial,'resize');
 await p.remove();check(p.second.hidden&&!(await first()).muted,'single');
 check([...p.bar.querySelectorAll('button,select,input')].every(b=>b.tabIndex===0&&(b.textContent||b.getAttribute('aria-label'))),'accessible controls');
 await p.stop();check(document.activeElement===origin,'return focus');
 localStorage.setItem('testPhase','2');document.title='Profile OK Captions 1';
};
