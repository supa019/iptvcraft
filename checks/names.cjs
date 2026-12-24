'use strict';
// The former name of the app in the pinned compiled files. shell/names.js moves saved browser data to the new names.
// What stays: names that other programs read (the Android app of the original project, servers and devices of earlier versions).
const keep=/realm="iptvnator"|service!==`iptvnator`|iptvnator(?=Android|:android-)|__iptvnator_native_playback/g;
const swap=m=>m==='IPTVNATOR'?'IPTVCRAFT':m==='iptvnator'?'iptvcraft':'IPTVCraft';
function brand(text){
 const held=[];text=text.replace(keep,m=>'\u0001'+(held.push(m)-1)+'\u0002').replace(/iptvnator/gi,swap).replace(/\u0001(\d+)\u0002/g,(_,n)=>held[n]);
 // Backups of earlier versions stay readable.
 return text.replace('n.kind!==`iptvcraft-playlist-backup`','n.kind!==`iptvcraft-playlist-backup`&&n.kind!==`iptvnator-playlist-backup`');
}
const left=text=>text.replace(keep,'').replace('n.kind!==`iptvnator-playlist-backup`','').match(/.{0,40}iptvnator.{0,40}/i)?.[0];
module.exports={brand,left};
