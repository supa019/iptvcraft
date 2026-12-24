'use strict';
// The embedded MPV addon contract on top of the shell's libmpv. Commands go to the shell in order.
// The shell returns the player state while a session is open.
const link=require('./link.cjs');
const sessions=new Map();let next=0;
const send=(op,id,args={})=>link.send('host',{method:'mpv',args:{op,id,...args}});
const need=id=>{const s=sessions.get(id);if(!s)throw Error('Embedded MPV session not found.');return s;};
const run=(id,...command)=>{need(id);send('command',id,{command:command.map(String)});};
const set=(id,k,v)=>run(id,'set',k,v);
const quote=v=>{const s=String(v);return `%${Buffer.byteLength(s)}%${s}`;};
const num=v=>{const n=Number.parseFloat(v);return Number.isFinite(n)?n:null;};
const yes=v=>v==='yes';
link.video=({id,state,error})=>{
 const s=sessions.get(id);if(!s||s.held)return;
 if(error){s.status='error';s.error=error;return;}
 for(const e of state.events){
  if(e.id===6){s.status='loading';s.error='';}
  else if(e.id===8){s.status='playing';s.error='';}
  else if(e.id===7){
   if(e.reason===4){s.status='error';s.error=e.error||'Embedded MPV playback ended with an error.';}
   else if(e.reason===0)s.status='ended';
   else if(e.reason===5)s.status='loading';
   else if(s.loads<=1)s.status='idle';
   if(s.loads)s.loads--;
  }
 }
 const p=s.props=state.props;
 if(yes(p['eof-reached']))s.status='ended';
 else if(['playing','paused','ended'].includes(s.status))s.status=yes(p.pause)?'paused':'playing';
 s.tracks=state.tracks;s.chapters=state.chapters;s.rejected=state.rejected;
};
const tracks=(s,kind)=>s.tracks.filter(t=>t.type===kind).map(t=>({id:t.id,...(t.title&&{title:t.title}),...(t.lang&&{language:t.lang}),selected:t.selected,defaultTrack:t.default,forced:t.forced}));
// mpv reports the ratio as a number. The player menu uses names.
const aspect=v=>{const n=num(v);if(!(n>0))return 'no';return ['16:9','4:3','21:9','16:10','1:1','2.35:1','2.39:1','1.85:1'].find(a=>{const [x,y]=a.split(':');return Math.abs(x/y-n)<.004;})||v;};
module.exports={
 isSupported:()=>true,
 createSession(_handle,bounds,title,volume=1,extra=[]){
  const id='shell-'+ ++next;
  const options=extra.map(line=>{const at=line.indexOf('=');return at<0?[line,'yes']:[line.slice(0,at),line.slice(at+1)];});
  sessions.set(id,{status:'idle',error:'',props:{},tracks:[],chapters:[],rejected:[],loads:0,volume,url:'',recording:{active:false}});
  send('create',id,{bounds,options:[['volume',String(Math.max(0,Math.min(1,volume))*100)],...(title?[['force-media-title',title]]:[]),...options]});
  return id;
 },
 loadPlayback(id,p){
  const s=need(id);
  // Stopped for another device. Only a new request of the page starts it again, no automatic reconnect.
  if(s.held)throw Error(s.error);
  if(!p.streamUrl)throw Error('Embedded MPV playback requires a stream URL.');
  if(s.recording.active)this.stopRecording(id);
  const o=[];
  if(p.title)o.push(['force-media-title',p.title]);
  if(p.userAgent)o.push(['user-agent',p.userAgent]);
  if(p.referer)o.push(['referrer',p.referer]);
  if(Number.isFinite(p.startTime)&&p.startTime>=0)o.push(['start',p.startTime]);
  const headers=Object.entries(p.headers||{}).filter(([k,v])=>k&&(typeof v==='string'&&v||typeof v==='number')).map(([k,v])=>`${k}: ${v}`.replaceAll(',','\\,'));
  if(headers.length)o.push(['http-header-fields',headers.join(',')]);
  s.url=p.streamUrl;s.title=p.title;s.live=typeof p.isLive==='boolean'?p.isLive:!p.contentInfo;s.status='loading';s.error='';s.loads++;s.recording={active:false};s.tracks=[];s.chapters=[];s.props={};
  run(id,'loadfile',p.streamUrl,'replace','-1',o.map(([k,v])=>k+'='+quote(v)).join(','));
 },
 setBounds(id,bounds){
  const s=need(id);send('bounds',id,{bounds});
  // Keep subtitles above the fullscreen controls.
  const pos=bounds.clip?Math.floor(bounds.clip/bounds.height*100):100;
  if(pos!==(s.subPos??100)){s.subPos=pos;set(id,'sub-pos',pos);}
 },
 setPaused(id,paused){set(id,'pause',paused?'yes':'no');},
 seek(id,seconds){run(id,'seek',seconds,'absolute');},
 seekBy(id,delta){run(id,'seek',delta,'relative+exact');},
 setVolume(id,v){need(id).volume=v;set(id,'volume',Math.max(0,Math.min(1,v))*100);},
 setAudioTrack(id,t){set(id,'aid',t<0?'no':t);},
 setSubtitleTrack(id,t){set(id,'sid',t<0?'no':t);},
 setSpeed(id,v){set(id,'speed',v);},
 setAspect(id,v){set(id,'video-aspect-override',v);},
 setVideoFit(id,mode){
  if(!['original','crop','stretch'].includes(mode))throw TypeError('Invalid video fit mode.');
  set(id,'keepaspect',mode==='stretch'?'no':'yes');set(id,'panscan',mode==='crop'?1:0);
 },
 setPictureAdjustments(id,values){for(const k of ['brightness','contrast','saturation','gamma','hue'])if(Number.isFinite(values[k]))set(id,k,Math.round(Math.max(-100,Math.min(100,values[k]))));},
 addSubtitle(id,file){run(id,'sub-add',file,'select');},
 setSubtitleDelay(id,v){set(id,'sub-delay',v);},
 setSubtitleStyle(id,style){set(id,'sub-scale',style.sizePercent/100);set(id,'sub-color',style.color??'#FFFFFF');},
 setCraftProperty(id,k,v){set(id,k,k==='sub-pos'?need(id).subPos??v:v);},
 startRecording(id,file){const s=need(id);if(s.recording.active)throw Error('A recording is already active.');set(id,'stream-record',file);s.from=s.props['time-pos']||'0';s.recording={active:true,targetPath:file,startedAt:new Date().toISOString()};},
 stopRecording(id){const s=need(id);set(id,'stream-record','');send('finish',id,{file:s.recording.targetPath,start:s.from});s.recording={active:false,targetPath:s.recording.targetPath,startedAt:s.recording.startedAt};},
 getSessionSnapshot(id){
  const s=sessions.get(id);if(!s)return null;
  const p=s.props,stats={},n=(k,name)=>{const v=num(p[name]);if(v!==null)stats[k]=v;},t=(k,name)=>{if(p[name])stats[k]=p[name];};
  n('fps','estimated-vf-fps');n('videoBitrateBps','video-bitrate');n('audioBitrateBps','audio-bitrate');t('videoCodec','video-format');t('audioCodec','audio-codec-name');
  t('audioChannels','audio-params/channels');n('audioSampleRateHz','audio-params/samplerate');t('container','file-format');n('bufferedAheadSeconds','demuxer-cache-duration');
  const drops=[num(p['frame-drop-count']),num(p['decoder-frame-drop-count'])].filter(v=>v!==null);if(drops.length)stats.droppedFrames=drops.reduce((a,b)=>a+b);
  const volume=num(p.volume),audio=tracks(s,'audio'),subtitle=tracks(s,'sub');
  return {status:s.status,positionSeconds:num(p['time-pos'])??0,durationSeconds:num(p.duration),volume:volume===null?s.volume:volume/100,streamUrl:s.url,
   audioTracks:audio,selectedAudioTrackId:audio.find(x=>x.selected)?.id??null,subtitleTracks:subtitle,selectedSubtitleTrackId:subtitle.find(x=>x.selected)?.id??null,
   videoTracks:tracks(s,'video'),chapters:s.chapters.map(c=>({timeSeconds:c.time,...(c.title&&{title:c.title})})),
   playbackSpeed:num(p.speed)??1,aspectOverride:aspect(p['video-aspect-override']),recording:{...s.recording},...(Object.keys(stats).length&&{stats}),
   ...(s.error&&{error:s.error}),...(s.rejected?.length&&{rejectedOptionKeys:s.rejected})};
 },
 open:()=>sessions.size>0,
 // For backend/streams.cjs.
 streams:()=>[...sessions].filter(([,s])=>s.url&&!s.held&&!['idle','error','ended'].includes(s.status)).map(([id,s])=>({id,url:s.url,title:s.title||'',live:!!s.live,recording:s.recording.active,position:num(s.props['time-pos'])??0,duration:num(s.props.duration)??0})),
 allow(id){const s=sessions.get(id);if(s)s.held=false;},
 halt(id,message){const s=sessions.get(id);if(!s)return;if(s.recording.active)this.stopRecording(id);run(id,'stop');s.held=true;s.status='error';s.error=message;},
 disposeSession(id){if(sessions.delete(id))send('dispose',id);},
};
