let engine='loading';
const sleep=n=>new Promise(resolve=>setTimeout(resolve,n));
async function play(name,file,setup){
 engine=name;
 const video=document.createElement('video');
 video.muted=true;video.playsInline=true;document.body.append(video);
 const url=new URL(file,location.href).href;
 const close=await setup(video,url);
 try{
  await video.play();
  for(let i=0;i<60&&(video.currentTime<.2||!video.videoWidth);i++)await sleep(100);
  if(!video.videoWidth||video.currentTime<.2||!video.getVideoPlaybackQuality().totalVideoFrames)throw Error('no decoded frames');
  if(name!=='TS'){
   if(Math.abs(video.duration-8)>.5||!Number.isFinite(video.duration))throw Error('duration '+video.duration);
   video.currentTime=5;
   for(let i=0;i<50&&(video.seeking||video.currentTime<5.1);i++)await sleep(100);
   if(video.seeking||video.currentTime<5.1)throw Error('seek failed');
  }
  if(name==='portrait'&&video.videoHeight<=video.videoWidth)throw Error('orientation');
  await fetch('/passed/'+name);
 }finally{
  video.pause();if(close)await close();video.removeAttribute('src');video.load();video.remove();
 }
}
async function run(){
 let denied=false;
 try{await window.__TAURI_INTERNALS__.invoke('desktop',{op:'version'});}catch{denied=true;}
 if(!denied)throw Error('desktop exposed');
 const direct=(v,url)=>{v.src=url;};
 await play('HTML5','movie.mp4',direct);
 await play('portrait','portrait.mp4',direct);
 await play('HLS','list.m3u8',async(v,url)=>{
  const {r:Hls}=await import('/chunk-maRuN63G.js');
  const h=new Hls({enableWorker:false});h.attachMedia(v);h.loadSource(url);return ()=>h.destroy();
 });
 await play('DASH','dash.mpd',async(v,url)=>{
  const {default:shaka}=await import('/chunk-Brzb-Ra4.js');shaka.polyfill.installAll();
  const p=new shaka.Player();await p.attach(v);await p.load(url);return ()=>p.destroy();
 });
 await play('TS','movie.ts',async(v,url)=>{
  const {t:load}=await import('/chunk-Co7EjWxK.js');const m=load();
  const p=(m.default||m).createPlayer({type:'mpegts',isLive:false,url});
  p.attachMediaElement(v);p.load();return ()=>p.destroy();
 });
 await play('VideoJS','movie.mp4',async(v,url)=>{
  const {fixturePlayer}=await import('/chunk-Lm1gLc3O.js');
  const p=fixturePlayer(v,{muted:true,sources:[{type:'video/mp4',src:url}]});return ()=>p.dispose();
 });
 document.title='Profile OK Media';
}
Promise.race([run(),sleep(37000).then(()=>{throw Error('timeout')})]).catch(e=>{document.title='Bridge error '+engine+' '+String(e).slice(0,90);});
