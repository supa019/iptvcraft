'use strict';
// Picture and sound options of the PC player as libmpv properties. Only these fixed values reach the player.
const speech='highpass=f=90,equalizer=f=220:t=q:w=1:g=-4,equalizer=f=2600:t=q:w=0.9:g=7';
const night='acompressor=threshold=0.02:ratio=8:attack=10:release=350:makeup=5';
module.exports=v=>{
 const delay=Number.isFinite(v?.delay)?Math.max(-5,Math.min(5,Math.round(v.delay*100)/100)):0;
 const sound=[v?.speech===true&&speech,v?.night===true&&night].filter(Boolean);
 return {
  'audio-delay':String(delay),
  // The limiter keeps the raised parts below full scale.
  af:sound.length?'lavfi=['+sound.join(',')+',alimiter=limit=0.95:level=false]':'',
  deinterlace:['auto','yes'].includes(v?.deinterlace)?v.deinterlace:'no',
  // The built-in value of the bundled player and a sharper one.
  scale:v?.sharp===true?'ewa_lanczossharp':'lanczos',
 };
};
