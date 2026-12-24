'use strict';
const fs=require('node:fs'), path=require('node:path');
const src=path.resolve(__dirname,'../../../IPTVnator-App');
const compact=process.argv.includes('--compact');
const dst=path.resolve(__dirname,compact?'../target/compact/import-runtime':'../target/debug/import-runtime');
const app=path.join(dst,'resources/app');
fs.mkdirSync(app,{recursive:true});
for(const name of fs.readdirSync(src)){
 if(!/\.(dll|pak|bin|dat|txt)$|^LICENSE|^locales$|^IPTVnator\.exe$/i.test(name))continue;
 if(compact&&name==='locales'){
  fs.mkdirSync(path.join(dst,name),{recursive:true});
  fs.copyFileSync(path.join(src,name,'en-US.pak'),path.join(dst,name,'en-US.pak'));
  continue;
 }
 fs.cpSync(path.join(src,name),path.join(dst,name==='IPTVnator.exe'?'IPTVCraft-Import.exe':name),{recursive:true});
}
fs.copyFileSync(path.join(__dirname,'export.cjs'),path.join(app,'export.cjs'));
fs.writeFileSync(path.join(app,'package.json'),JSON.stringify({name:'iptvcraft-migration',version:'1.0.0',main:'export.cjs'}));
fs.writeFileSync(path.join(app,'index.html'),`<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none'">`);
