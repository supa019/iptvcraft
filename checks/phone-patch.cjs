'use strict';
// iPhone playback in the hosted web app. Every edit asserts one match.
// A Home Screen app owns the whole display. In a Safari tab only Apple's player can go fullscreen, and it shrinks a
// picture shaped like the display on all sides. A 1.9 picture reaches the top and bottom there and can be zoomed.
const assert=require('node:assert/strict');
const gestures=require('node:fs').readFileSync(require('node:path').resolve(__dirname,'../hosted/gestures.js'),'utf8');
const edits={
 'chunk-C_pex_3G.js':[
  // The server measures the black bars inside a film, so subtitles stay on the picture (shell/subtitle-place.js).
  ["video.craftPhoneMovie=","video.craftBar=undefined;\n video.craftPhoneMovie="],
  // The server ends the conversion when this device stops or disappears (backend/streams.cjs).
  ["force,trimBars,","force,trimBars,client:globalThis.craftStreams?.id,bars:!this.isLive(),"],
  ["if(result.direct&&!force){","if(result.direct&&!force){if(typeof result.bar==='number')video.craftBar=result.bar;"],
  ["{method:'POST',headers:headers()}).catch(()=>{}),45000);","{method:'POST',headers:headers()}).catch(()=>{}),45000);\n    if(!this.isLive())for(const ms of [5000,30000])setTimeout(()=>{if(!cancel.signal.aborted)fetch('/api/craft/'+id+'?bars=1',{method:'POST',headers:headers()}).then(r=>r.status===200?r.json():{}).then(r=>{if(typeof r.bar==='number'&&!cancel.signal.aborted)video.craftBar=r.bar}).catch(()=>{})},ms);"],
  ["const ratio=video.craftFill?Math.max(screen.width,screen.height)/Math.min(screen.width,screen.height):0;",
   "const craftApp=navigator.standalone===true||globalThis.matchMedia?.('(display-mode: standalone)').matches===true;\n video.craftCamera=false;try{video.craftCamera=localStorage.getItem('craft.iphone.camera')==='on'}catch{}\n const ratio=video.craftFill?Math.min(Math.max(screen.width,screen.height)/Math.min(screen.width,screen.height),craftApp?9:1.9):0;"],
  ["if(ratio>=2){","if(ratio>=2&&video.craftCamera){"]],
 'chunk-w9s4wKzW.js':[
  ["const fill=video.craftFill===true;","const phone=/iPhone|iPod/.test(navigator.userAgent),app=typeof window!=='undefined'&&(window.navigator.standalone===true||window.matchMedia?.('(display-mode: standalone)').matches===true);\n let cover=phone&&app;try{cover=cover&&localStorage.getItem('craft.iphone.fill')!=='off'}catch{}\n const fill=video.craftFill===true||cover;"],
  ["if(fill&&!video.craftPadded)","if(fill&&video.craftCamera&&!video.craftPadded)"],
  ["if(fill||video.craftPhoneMovie){","if(fill||app||video.craftPhoneMovie){"],
  ["if((video.craftPhoneMovie||fill)&&","if((video.craftPhoneMovie||fill||app)&&"],
  // The viewport may report its new size without an event after the change to edge to edge.
  ["layout();watch(window,'resize',layout);","layout();for(const ms of [120,500,1200]){const t=setTimeout(layout,ms);signal.addEventListener('abort',()=>clearTimeout(t),{once:true})}watch(window,'resize',layout);watch(window,'orientationchange',()=>setTimeout(layout,300));"]],
 'craft-media.js':[
  ["  const standalone=navigator.standalone||","  const cameraRow=el('label','craft-row','Keep the picture clear of the camera');\n  const camera=el('input');camera.type='checkbox';\n  try{camera.checked=localStorage.getItem('craft.iphone.camera')==='on'}catch{}\n  camera.onchange=()=>{\n   try{localStorage.setItem('craft.iphone.camera',camera.checked?'on':'off')}\n   catch{camera.checked=!camera.checked;hint.textContent='Unable to save the setting on this device.'}\n  };\n  cameraRow.append(camera);\n  const standalone=navigator.standalone||"],
  ["'IPTVCraft web app - inline movie player':'For the IPTVCraft movie player, open this page in Safari,","'IPTVCraft web app - plays edge to edge':'In a Safari tab the iPhone player keeps margins at the sides. For a picture to every edge, open this page in Safari,"],
  ["tracks.after(row,fillRow,el('small','','Fill crops to the screen with space on the left for the camera. Uses","tracks.after(row,fillRow,cameraRow,el('small','','Fill crops the picture to the screen. Uses"]]
};
module.exports={edits,patch(name,code){for(const [a,b] of edits[name]){assert.equal(code.split(a).length,2,name+': '+a.slice(0,80));code=code.replace(a,()=>b);}return name==='craft-media.js'?code+'\n;'+gestures:code;}};
