'use strict';
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {left}=require('./names.cjs');
const wordmark='assets/icons/wordmark.png';
function desktop(out,expected){
 const text=k=>fs.readFileSync(path.join(out,k),'utf8');
 const write=(k,v)=>fs.writeFileSync(path.join(out,k),v);
 write('index.html',text('index.html').replace('icon-1024.png','android-chrome-512x512.png'));
 // The comparison build is already branded. Shorten its translations only.
 for(const k of expected)if(k.startsWith('assets/i18n/'))write(k,JSON.stringify(JSON.parse(text(k).replaceAll('IPTVnator','IPTVCraft'))));
 // Files that nothing in the desktop screens asks for.
 for(const k of ['assets/icons/icon-1024.png',...require('./unused.cjs')]){
  assert(expected.has(k),k);
  if(!k.startsWith('media/'))for(const file of expected)if(/\.(?:js|html|css|json|webmanifest)$/.test(file))assert(!text(file).includes(path.basename(k)),file+' still needs '+k);
  expected.delete(k);
  fs.unlinkSync(path.join(out,k));
 }
 verify(out);
}
function verify(out){
 const text=k=>fs.readFileSync(path.join(out,k),'utf8');
 const locales=fs.readdirSync(path.join(out,'assets/i18n')).filter(k=>k.endsWith('.json'));
 assert.equal(locales.length,21);
 for(const file of locales){
  const raw=text('assets/i18n/'+file);
  assert.doesNotMatch(raw,/iptvnator/i,file);
  if(file==='en.json')assert.equal(JSON.parse(raw).HOME.PLAYLISTS.WELCOME_TITLE,'Welcome to IPTVCraft');
 }
 assert.equal(JSON.parse(text('manifest.webmanifest')).name,'IPTVCraft');
 assert.match(text('index.html'),/<title>IPTVCraft<\/title>/);
 assert(text('index.html').includes(wordmark)&&fs.existsSync(path.join(out,wordmark)));
 for(const file of fs.readdirSync(out).filter(f=>/^(main-|chunk-).*\.js$/.test(f))){
  assert(!left(text(file)),file+': '+left(text(file)));
 }
 console.log('IPTVCraft branding verified in',locales.length,'locales');
}
module.exports={desktop,verify};
