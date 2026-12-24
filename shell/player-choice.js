// The window behind "Open in external player". src/apps.rs lists the players.
export default function playerChoice(call){
 const el=(tag,cls,text)=>{const e=document.createElement(tag);if(cls)e.className=cls;if(text)e.textContent=text;return e;};
 let next=null,css;
 const style=()=>{
  if(css)return;css=el('style');
  css.textContent=`dialog.craft-players{margin:auto;padding:0;width:min(440px,calc(100vw - 32px));max-height:min(640px,calc(100vh - 48px));border:1px solid #ffffff1f;border-radius:10px;background:#2c2c2c;color:#fff;box-shadow:0 16px 60px #000a;font:14px/1.4 inherit;font-family:"Segoe UI Variable Text","Segoe UI",system-ui,sans-serif;overflow:hidden;color-scheme:dark}
dialog.craft-players[open]{display:flex;flex-direction:column}
dialog.craft-players::backdrop{background:#0008}
.craft-players h2{font-size:20px;font-weight:600;line-height:1.3;margin:0;padding:22px 24px 6px}
.craft-players h3{font-size:14px;font-weight:400;margin:14px 12px 8px;color:#ddd}
.craft-players-list{overflow:auto;padding:0 12px 12px;flex:1}
.craft-players-list button{display:flex;align-items:center;gap:16px;width:100%;min-height:56px;padding:8px 14px;border:0;border-radius:5px;background:transparent;color:inherit;font:inherit;text-align:left;cursor:pointer;position:relative}
.craft-players-list button:hover{background:#ffffff12}
.craft-players-list button[aria-checked=true]{background:#ffffff1c}
.craft-players-list button[aria-checked=true]:before{content:"";position:absolute;left:0;top:18px;bottom:18px;width:3px;border-radius:2px;background:#4cc2ff}
.craft-players-list img,.craft-players-list i{width:36px;height:36px;flex:none;object-fit:contain}
.craft-players-list i{display:grid;place-items:center;font:normal 24px/1 inherit;border:1px dashed #ffffff50;border-radius:8px;box-sizing:border-box}
.craft-players footer{display:flex;gap:12px;padding:16px 24px;background:#202020;border-top:1px solid #0004}
.craft-players footer button{flex:1;min-height:34px;border:1px solid #ffffff14;border-radius:5px;background:#ffffff14;color:inherit;font:inherit;cursor:pointer}
.craft-players footer button:hover:enabled{background:#ffffff24}.craft-players footer button:disabled{opacity:.45;cursor:default}
.craft-players button:focus-visible,.craft-players-note button:focus-visible{outline:2px solid #fff;outline-offset:-2px}
.craft-players-note{position:fixed;left:50%;bottom:28px;transform:translateX(-50%);display:flex;align-items:center;gap:16px;padding:12px 18px;border:1px solid #ffffff1f;border-radius:10px;background:#2c2c2c;color:#fff;box-shadow:0 8px 30px #0008;font:14px "Segoe UI",system-ui,sans-serif;z-index:2147483000}
.craft-players-note button{border:0;background:transparent;color:#4cc2ff;font:inherit;font-weight:600;cursor:pointer;padding:4px}`;
  document.head.append(css);
 };
 // With "Always" the window stays away. This note is the way back.
 function note(name){
  document.querySelector('.craft-players-note')?.remove();
  const box=el('div','craft-players-note'),text=el('span','','Opening in '+name),ask=el('button','','Ask every time');box.setAttribute('role','status');ask.type='button';
  const gone=ms=>setTimeout(()=>box.remove(),ms);let timer=gone(8000);
  ask.onclick=async()=>{clearTimeout(timer);ask.remove();try{await call('craft:app-remember',null,false);text.textContent='IPTVCraft will ask for the player next time.';}catch{text.textContent='The choice could not be changed.';}timer=gone(4000);};
  box.append(text,ask);document.body.append(box);
 }
 function ask(data){
  return new Promise(resolve=>{
   const dialog=el('dialog','craft-players'),list=el('div','craft-players-list'),foot=el('footer');let chosen=null,busy=false;
   const title=el('h2','','Select an app to play this video');title.id='craft-players-title';dialog.setAttribute('aria-labelledby',title.id);
   const always=el('button','','Always'),once=el('button','','Just once');foot.append(always,once);
   const mark=id=>{chosen=id;for(const b of list.querySelectorAll('[role=radio]'))b.setAttribute('aria-checked',String(b.dataset.id===id));always.disabled=once.disabled=!id;};
   const done=async keep=>{
    if(!chosen||busy)return;busy=true;const picked=data.apps.find(a=>a.id===chosen);
    await call('craft:app-remember',picked.id,keep).catch(console.warn);
    dialog.returnValue='ok';result=picked;dialog.close();
   };
   let result=null;
   const row=a=>{
    const b=el('button');b.type='button';b.setAttribute('role','radio');b.dataset.id=a.id;
    if(a.icon){const i=el('img');i.src=a.icon;i.alt='';b.append(i);}else b.append(el('i','','▶'));
    b.append(el('span','',a.name));b.onclick=()=>mark(a.id);b.ondblclick=()=>done(false);return b;
   };
   const fill=()=>{
    list.replaceChildren();list.setAttribute('role','radiogroup');list.setAttribute('aria-labelledby',title.id);
    const standard=data.apps.filter(a=>a.standard),rest=data.apps.filter(a=>!a.standard);
    if(standard.length)list.append(el('h3','','Default app'),...standard.map(row));
    if(rest.length)list.append(el('h3','',standard.length?'Other players':'Players'),...rest.map(row));
    const more=el('button');more.type='button';more.dataset.more='';more.append(el('i','','+'),el('span','','Choose an app on your PC'));
    more.onclick=async()=>{if(busy)return;busy=true;try{const id=await call('craft:app-browse');if(id){data=await call('craft:apps');fill();mark(id);list.querySelector('[aria-checked=true]')?.scrollIntoView({block:'nearest'});}}catch(e){console.warn(e);}busy=false;};
    list.append(more);
   };
   fill();mark(data.apps.some(a=>a.id===data.last)?data.last:data.apps[0]?.id||null);
   always.type=once.type='button';always.onclick=()=>done(true);once.onclick=()=>done(false);
   dialog.onkeydown=e=>{
    e.stopPropagation();
    if(e.key!=='ArrowDown'&&e.key!=='ArrowUp')return;
    const all=[...list.querySelectorAll('button')],i=all.indexOf(document.activeElement);if(i<0)return;
    e.preventDefault();const b=all[Math.max(0,Math.min(all.length-1,i+(e.key==='ArrowDown'?1:-1)))];b.focus();if(b.dataset.id)mark(b.dataset.id);
   };
   // A click beside the window closes it, as in Windows.
   dialog.onpointerdown=e=>{if(e.target!==dialog)return;const r=dialog.getBoundingClientRect();if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom)dialog.close();};
   dialog.onclose=()=>{dialog.remove();resolve(result);};
   dialog.append(title,list,foot);document.body.append(dialog);dialog.showModal();
   const now=list.querySelector('[aria-checked=true]');now?.focus();now?.scrollIntoView({block:'nearest'});
  });
 }
 let asking=false;
 return {
  // The screens know VLC and MPV. Any other app travels beside the answer and take() hands it to the launch.
  async choose(){
   if(asking)return null;asking=true;next=null;style();
   try{
    const data=await call('craft:apps'),kept=data.apps.find(a=>a.id===data.always),app=kept||await ask(data);
    if(!app)return null;if(kept)note(kept.name);
    if(app.id==='vlc'||app.id==='mpv')return app.id;
    next={...app,at:Date.now()};return 'mpv';
   }finally{asking=false;}
  },
  take(){
   const app=next;next=null;
   if(!app||Date.now()-app.at>60000)return;
   return (...args)=>call('craft:app-open',app.id,...args).catch(e=>{throw Object.assign(e,{craftName:app.name});});
  }
 };
}
