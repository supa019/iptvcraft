// Touch gestures over the picture in the web app: double tap a half to skip 5 seconds, slide on the right for volume
// and on the left for brightness. Both sliders are vertical with 0 at the top and 100 at the bottom, so down is more. Mouse and pen keep their original behavior.
(function touchGestures(){
 if(window.electron||!('ontouchstart' in window))return;
 const STEP=5,SLOP=12,TAP=300,players='.html-video-player-shell,.vjs-player-shell';
 // iPhone and iPad let only the person set the volume. The property then ignores writes and only mute works.
 const probe=document.createElement('video');probe.volume=.5;const fixedVolume=probe.volume!==.5;
 let g=null,last=null,brightness=1,bubble,hideTimer;
 const limit=(min,v,max)=>Math.max(min,Math.min(max,v));
 const controls=root=>root.querySelector('app-player-controls')?.craftControls;
 const full=root=>!!root.closest('.craft-window')||!!(document.fullscreenElement||document.webkitFullscreenElement)?.contains(root);
 function show(root,side,text,level){
  if(!bubble){
   bubble=document.createElement('div');bubble.className='craft-touch';bubble.setAttribute('role','status');
   bubble.innerHTML='<span></span><div><small>0</small><i><b></b></i><small>100</small></div>';
  }
  if(bubble.parentElement!==root)root.append(bubble);
  bubble.dataset.side=side;bubble.firstChild.textContent=text;
  const slider=level!==undefined;bubble.classList.toggle('craft-slider',slider);
  if(slider){bubble.querySelector('i').style.height=limit(40,root.clientHeight*.4,180)+'px';bubble.querySelector('b').style.height=level*100+'%'}
  bubble.style.opacity='1';clearTimeout(hideTimer);hideTimer=setTimeout(()=>{bubble.style.opacity='0'},800);
 }
 // A page cannot change the display itself. Black over the picture dims it, 100 is the full picture and 0 stays faintly visible.
 function light(root){
  let film=root.querySelector(':scope > .craft-light');
  if(!film){
   if(brightness===1)return;
   film=document.createElement('div');film.className='craft-light';film.setAttribute('aria-hidden','true');
   root.insertBefore(film,root.querySelector(':scope > .craft-overlay,:scope > app-player-controls'));
  }
  film.style.backgroundColor='rgba(0,0,0,'+(1-brightness)*.94+')';
 }
 // Inside a page that scrolls, a slide over the small picture keeps scrolling the page.
 function scrolls(root){
  for(let e=root;e;e=e.parentElement){
   const page=e===document.scrollingElement;
   if(e.scrollHeight>e.clientHeight+4&&(page?getComputedStyle(e).overflowY!=='hidden':/auto|scroll/.test(getComputedStyle(e).overflowY)))return true;
  }
  return false;
 }
 function seekable(root){
  const c=controls(root)?.controller?.();
  if(c)return c.capabilities().seek&&c.state().canSeek?d=>c.commands.seekBy(d):null;
  const v=root.querySelector('video');
  return v&&Number.isFinite(v.duration)?d=>{v.currentTime=limit(0,v.currentTime+d,v.duration)}:null;
 }
 document.addEventListener('touchstart',e=>{
  const t=e.changedTouches[0],root=t.target.closest?.(players);
  if(e.touches.length>1||!root){g=last=null;return}
  const box=root.getBoundingClientRect(),side=t.clientX<box.left+box.width/2?'left':'right',now=Date.now();
  // A first tap can bring up the controls under the finger. The second tap still belongs to the picture.
  const again=last&&last.root===root&&last.side===side&&now-last.at<(last.count?600:TAP);
  if(!again&&(document.querySelector('dialog[open]')||t.target.closest('button,input,select,a,[role=slider],dialog,app-player-settings-panel,app-player-up-next-card,.player-controls__panel,.player-controls__bar,.vjs-control-bar'))){g=last=null;return}
  g={root,side,box,now,x:t.clientX,y:t.clientY,again,mode:null};
  if(t.clientY<24||t.clientY>innerHeight-24)g.mode='edge'; // System swipes start here.
 },{capture:true,passive:true});
 document.addEventListener('touchmove',e=>{
  if(!g||e.touches.length>1){g=null;return}
  const t=e.changedTouches[0],dx=t.clientX-g.x,dy=t.clientY-g.y;
  if(!g.mode){
   g.free??=full(g.root)||!scrolls(g.root);
   if(g.free&&e.cancelable)e.preventDefault();
   if(Math.hypot(dx,dy)<SLOP)return;
   last=null;
   if(!g.free||Math.abs(dy)<Math.abs(dx)*1.5){g.mode='other';return}
   g.mode='slide';g.y=t.clientY;
   const c=controls(g.root),v=g.root.querySelector('video');
   g.from=g.side==='left'?brightness:c?.volume?c.volume.value():v?.muted?0:v?.volume??1;
  }
  if(g.mode!=='slide')return;
  if(e.cancelable)e.preventDefault();
  const moved=(t.clientY-g.y)/(g.box.height*.6);
  if(g.side==='left'){
   brightness=Math.round(limit(0,g.from+moved,1)*100)/100;light(g.root);
   show(g.root,'left','Brightness '+Math.round(brightness*100)+'%',brightness);return;
  }
  const c=controls(g.root),v=g.root.querySelector('video');
  if(fixedVolume){
   if(v&&Math.abs(moved)>.15)v.muted=moved<0;
   show(g.root,'right',v?.muted?'Muted. Slide down for sound':'Sound on. Set the level with the volume buttons',v?.muted?0:1);return;
  }
  const level=Math.round(limit(0,g.from+moved,1)*100)/100;
  if(c?.volume)c.volume.set(level);else if(v){v.volume=level;v.muted=!level}
  show(g.root,'right','Volume '+Math.round(level*100)+'%',level);
 },{capture:true,passive:false});
 document.addEventListener('touchend',e=>{
  const s=g;g=null;if(!s)return;
  if(s.mode==='slide'){last=null;if(e.cancelable)e.preventDefault();return}
  if(s.mode||Date.now()-s.now>TAP){last=null;return}
  const skip=s.again&&seekable(s.root);
  if(!skip){last={root:s.root,side:s.side,at:Date.now(),count:0};return}
  // No click or double click follows, so playback, controls and full screen stay as they are.
  if(e.cancelable)e.preventDefault();
  const count=last.count+1,seconds=count*STEP;
  skip(s.side==='left'?-STEP:STEP);
  last={root:s.root,side:s.side,at:Date.now(),count};
  show(s.root,s.side,(s.side==='left'?'−':'+')+seconds+' s');
 },{capture:true,passive:false});
 document.addEventListener('touchcancel',()=>{g=last=null},{capture:true,passive:true});
 // A new player keeps the chosen brightness.
 new MutationObserver(()=>{if(brightness!==1)for(const root of document.querySelectorAll(players))if(!root.querySelector(':scope > .craft-light'))light(root)}).observe(document.documentElement,{childList:true,subtree:true});
 const css=document.createElement('style');
 css.textContent=players+'{touch-action:manipulation}.craft-light{position:absolute;inset:0;z-index:1;pointer-events:none}'+
  '.craft-touch{position:absolute;z-index:5;top:50%;transform:translate(-50%,-50%);pointer-events:none;max-width:44%;box-sizing:border-box;padding:10px 16px;border-radius:14px;background:#0b1018cc;color:#fff;font:600 15px/1.3 system-ui,sans-serif;text-align:center;transition:opacity .2s}'+
  '.craft-touch[data-side=left]{left:25%}.craft-touch[data-side=right]{left:75%}.craft-touch>div{display:none}'+
  '.craft-touch.craft-slider{top:40%;transform:translateY(-50%);max-width:132px;padding:8px 12px;font-size:13px}.craft-slider[data-side=left]{left:14px}.craft-slider[data-side=right]{left:auto;right:14px}'+
  '.craft-slider>div{display:flex;flex-direction:column;align-items:center;gap:3px;margin-top:6px}.craft-touch small{font-size:11px;line-height:1;opacity:.75}.craft-touch i{display:block;width:6px;border-radius:3px;background:#ffffff40;overflow:hidden}.craft-touch b{display:block;width:100%;background:#fff;border-radius:3px}';
 document.head.append(css);
})();
