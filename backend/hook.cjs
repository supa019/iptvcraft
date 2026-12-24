'use strict';
// Loaded with --require, so worker threads get the same replacements.
const Module=require('node:module'),path=require('node:path');
const shims={electron:'electron.cjs','better-sqlite3':'sqlite.cjs','electron-updater':'updater.cjs'};
const resolve=Module._resolveFilename;
Module._resolveFilename=function(name,...rest){if(/[\\/]embedded_mpv\.node$/.test(name))return path.join(__dirname,'mpv.cjs');return Object.hasOwn(shims,name)?path.join(__dirname,shims[name]):resolve.call(this,name,...rest);};
// Most packages are joined in modules.cjs (pack.cjs).
const load=Module._load,joined=path.join(__dirname,'modules.cjs');let packed;
if(require('node:fs').existsSync(joined))Module._load=function(name,...rest){
 if(!/^[@a-z]/.test(name)||Module.isBuiltin(name)||Object.hasOwn(shims,name))return load.call(this,name,...rest);
 packed??=load.call(this,joined,null,false);
 return Object.hasOwn(packed.entries,name)?packed.load(name):load.call(this,name,...rest);
};
// The bundled MPV would write its cache and status beside its own verified files. Give it a copy of its settings in Data.
if(require('node:worker_threads').isMainThread){
 const cp=require('node:child_process'),fs=require('node:fs'),spawn=cp.spawn;
 const bundled=path.resolve(__dirname,'../MPV/mpv.exe').toLowerCase();
 cp.spawn=function(command,args,options){
  const data=process.env.IPTVNATOR_DATA_DIR;
  if(data&&Array.isArray(args)&&path.resolve(String(command)).toLowerCase()===bundled){
   const own=path.join(data,'MPV');
   try{fs.cpSync(path.join(path.dirname(bundled),'portable_config'),own,{recursive:true,force:false});const cache=path.join(own,'cache');args=['--config-dir='+own,'--gpu-shader-cache-dir='+cache,'--icc-cache-dir='+cache,'--watch-later-dir='+path.join(own,'watch_later'),...args];}catch(e){console.error('MPV settings',e.code);}
  }
  return spawn.call(this,command,args,options);
 };
}
