 // Many films carry black bars inside the video itself. Measure them on small samples of the picture, so subtitles stay
 // on the picture. The most frequent value of several samples counts, because a dark scene looks like a bar.
 // The server sends its own measurement (craftBar) for films, as a picture from the provider cannot be read here.
 let bench;
 function measureBars(p,v){
  const id=v.currentSrc+'/'+v.videoWidth+'x'+v.videoHeight;
  if(p.barId!==id){p.barId=id;p.bar=0;p.bars=[];p.barAt=0}
  if(typeof v.craftBar==='number'){p.bar=v.craftBar;return}
  const now=Date.now();
  if(p.bars.length>=30||now-p.barAt<(p.bars.length<4?500:4000)||v.readyState<2||!v.videoWidth)return;
  p.barAt=now;
  const w=64,h=180;
  try{
   if(!bench){const c=document.createElement('canvas');c.width=w;c.height=h;bench=c.getContext('2d',{willReadFrequently:true})}
   bench.drawImage(v,0,0,w,h);
   const d=bench.getImageData(0,0,w,h).data;
   const black=y=>{for(let i=y*w*4,end=i+w*4;i<end;i+=4)if(d[i]+d[i+1]*2+d[i+2]>88)return false;return true};
   let top=0,bottom=0;
   while(top<h/2&&black(top))top++;
   while(bottom<h/2&&black(h-1-bottom))bottom++;
   const bar=Math.min(top,bottom);
   if(bar>h/4)return; // Too dark to tell.
   p.bars.push(bar);
   const votes=n=>p.bars.filter(x=>Math.abs(x-n)<2).length;
   const best=[...p.bars].sort((a,b)=>votes(b)-votes(a)||a-b)[0];
   if(p.bars.length>1)p.bar=best<3?0:best/h;
  }catch{p.bars.length=30} // A picture from another server cannot be read.
 }
 // Lay the subtitle layer over the visible picture, not over the black area around it.
 function placeOverlay(p,v){
  const root=p.root.getBoundingClientRect(),box=v.getBoundingClientRect();
  let top=0,bottom=0,left=0,right=0;
  if(root.width&&root.height&&box.width&&box.height&&v.videoWidth&&v.videoHeight){
   const fit=getComputedStyle(v).objectFit;
   let w=box.width,h=box.height;
   if(fit==='contain'||fit==='cover'||fit==='scale-down'){
    const k=Math[fit==='cover'?'max':'min'](w/v.videoWidth,h/v.videoHeight);
    w=v.videoWidth*k;h=v.videoHeight*k;
   }
   const x=box.left+(box.width-w)/2-root.left,y=box.top+(box.height-h)/2-root.top,cut=h*(p.bar||0);
   top=Math.max(0,y+cut);bottom=Math.max(0,root.height-(y+h-cut));
   left=Math.max(0,x);right=Math.max(0,root.width-(x+w));
   if(top+bottom>root.height*.85||left+right>root.width*.85)top=bottom=left=right=0;
  }
  const inset=[top,right,bottom,left].map(n=>Math.round(n)+'px').join(' ');
  if(p.inset===inset)return;
  p.inset=inset;p.overlay.style.inset=inset;paint(p.overlay,p.root.clientWidth);
 }
 // Apple's own full-screen player draws the subtitles itself and only follows the position of each cue.
 function placeCues(p,v,on){
  p.placed??=new Map();
  if(!on){
   for(const [cue,was] of p.placed)try{cue.snapToLines=was[1];cue.line=was[0]}catch{}
   p.placed.clear();return;
  }
  const bar=(p.bar||0)*100,inside=100-2*bar,edge=inside*style.offset/100,row=4.5,now=v.currentTime,soon=[];
  for(const t of textTracks(p,v)){
   const cues=t.mode==='showing'&&t.cues;if(!cues)continue;
   let lo=0,hi=cues.length;
   while(lo<hi){const mid=(lo+hi)>>>1;if(cues[mid].startTime<=now+8)lo=mid+1;else hi=mid}
   for(let i=lo-1;i>=0&&i>=lo-32;i--)if(cues[i].endTime>now&&typeof cues[i].text==='string')soon.push(cues[i]);
  }
  const done=[];
  for(const cue of soon){
   const rows=cue.text.split('\n').reduce((n,s)=>n+Math.max(1,Math.ceil(s.replace(/<[^>]*>/g,'').length/70)),0);
   let under=0;for(const o of done)if(o.cue.startTime<cue.endTime&&o.cue.endTime>cue.startTime)under+=o.rows;
   done.push({cue,rows});
   const line=style.position==='top'?bar+edge+under*row:style.position==='center'?50-(rows/2+under)*row:100-bar-edge-(rows+under)*row;
   const want=Math.round(Math.min(95,Math.max(0,line))*10)/10;
   try{
    if(!p.placed.has(cue))p.placed.set(cue,[cue.line,cue.snapToLines]);
    if(cue.snapToLines)cue.snapToLines=false;
    if(cue.line!==want)cue.line=want;
   }catch{}
  }
 }
