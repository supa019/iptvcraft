'use strict';
const fs=require('node:fs'), path=require('node:path'), assert=require('node:assert/strict');
require('./ui-input.cjs');
const optz=require('./optimized-input.cjs'),asset=k=>Buffer.from(optz.bytes('web/'+k)),html=asset('index.html').toString();
const web={};for(const k of Object.keys(optz.files))if(k.startsWith('web/')){let d=web;const p=k.slice(4).split('/');for(const n of p.slice(0,-1))d=(d[n]??={files:{}}).files;d[p.at(-1)]={};}
const out=path.resolve(__dirname,'../target/angular'),names=require('./names.cjs'),ui=require('./ui-patch.cjs'),player=require('./player-patch.cjs');
const routes={getPathForFile:'desktop.getPathForFile',
 onAppMenuAction:'desktop.onAppMenuAction',platform:'desktop.platform',showApplicationMenu:'desktop.showApplicationMenu',minimizeWindow:'desktop.minimizeWindow',toggleMaximizeWindow:'desktop.toggleMaximizeWindow',toggleFullScreenWindow:'desktop.toggleFullScreenWindow',closeWindow:'desktop.closeWindow',adjustZoomLevel:'desktop.adjustZoomLevel',onWindowBackRequested:'desktop.onWindowBackRequested',setWindowCloseGuard:'desktop.setWindowCloseGuard',confirmWindowClose:'desktop.confirmWindowClose',cancelWindowClose:'desktop.cancelWindowClose',onWindowCloseRequested:'desktop.onWindowCloseRequested',setPlaybackKeepAwake:'desktop.setPlaybackKeepAwake',onPlaylistOpenRequest:'desktop.onPlaylistOpenRequest',announcePlaylistOpenListener:'desktop.announcePlaylistOpenListener',acknowledgePlaylistOpenRequest:'desktop.acknowledgePlaylistOpenRequest',saveFileDialog:'desktop.saveFileDialog',writeFile:'desktop.writeFile',
 onExternalPlayerSessionUpdate:'players.subscribe',openInMpv:'players.open',openInVlc:'players.open',
 closeExternalPlayerSession:'players.close',listExternalPlayerSessions:'players.list',
 setMpvPlayerPath:'players.pick',setVlcPlayerPath:'players.pick',getExternalPlayerAvailability:'players.available',
 dbGetRecentlyViewed:'catalog.browse',dbGetRecentItems:'catalog.browse',dbClearRecentlyViewed:'catalog.clearHistory',
 dbGetFavorites:'catalog.browse',dbGetGlobalFavorites:'catalog.browse',dbGetAllGlobalFavorites:'catalog.browse',
 dbAddFavorite:'catalog.favorites',dbRemoveFavorite:'catalog.favorites',dbReorderGlobalFavorites:'catalog.favorites',
 dbAddRecentItem:'catalog.select',dbRemoveRecentItem:'catalog.clearHistory',dbRemoveRecentItemsBatch:'catalog.clearHistory',
 dbGetGlobalRecentlyAdded:'catalog.browse',dbGetTmdbMetadata:'catalog.metadata',dbGetTmdbCacheStats:'catalog.cacheSize',
 dbClearTmdbMetadata:'catalog.clearCache',dbFindTitleSources:'catalog.alternatives',dbMatchTitles:'catalog.alternatives',
 dbSetVodSourcePin:'catalog.pin',dbClearVodSourcePin:'catalog.pin',dbSavePlaybackPosition:'catalog.progress',
 dbGetPlaybackPosition:'catalog.get',dbSavePlaybackPositionsBatch:'catalog.progress',dbGetRecentPlaybackPositions:'catalog.browse',
 dbClearPlaybackPosition:'catalog.clearProgress',dbClearAllPlaybackPositions:'catalog.clearProgress',dbClearPlaybackPositionsBatch:'catalog.clearProgress',
 downloadsStart:'catalog.capture',downloadsPause:'catalog.files.stop',downloadsRetry:'catalog.files.retry',
 downloadsResume:'catalog.files.retry',downloadsRedownloadMissing:'catalog.files.retry',downloadsGetList:'catalog.files.list',
 downloadsGet:'catalog.files.get',downloadsRemove:'catalog.files.remove',downloadsCancel:'catalog.files.remove',
 downloadsPlayFile:'catalog.files.media',downloadsRevealFile:'catalog.files.reveal',onDownloadsUpdate:'catalog.files.subscribe',
 recordingsGetList:'catalog.files.list',recordingsGet:'catalog.files.get',recordingsStop:'catalog.files.stop',recordingsRemove:'catalog.files.remove',
 recordingsUpdatePrograms:'catalog.files.update',recordingsRevealFile:'catalog.files.reveal',recordingsPlayFile:'catalog.files.media',onRecordingsUpdate:'catalog.files.subscribe',

 fetchPlaylistByUrl:'sources.run',openPlaylistFromFile:'sources.run',refreshPlaylist:'sources.refresh',
 autoUpdatePlaylists:'sources.schedule',cancelPlaylistRefresh:'sources.cancel',probeM3uSource:'sources.probe',cancelSourceProbe:'sources.cancel',
 xtreamRequest:'sources.run',stalkerRequest:'sources.run',xtreamCancelSession:'sources.cancel',xtreamProbeUrl:'sources.probe',
 fetchEpg:'sources.run',forceFetchEpg:'sources.refresh',cancelEpgFetch:'sources.cancel',checkEpgFreshness:'sources.fresh',
 getChannelPrograms:'sources.programs',getCurrentProgramsBatch:'sources.current',getEpgProgramsForChannels:'sources.programs',
 searchEpgPrograms:'sources.programs',clearEpgDataForSource:'sources.remove',onEpgProgress:'sources.subscribe',onPlaylistRefreshEvent:'sources.subscribe',
dbGlobalSearch:'profile.search',dbSearchContent:'profile.search',dbGetAppState:'profile.getState',dbSetAppState:'profile.setState',getAppVersion:'version',getWindowState:'state',onWindowStateChange:'watch'};
const kinds={on:'subscribe',removeListener:'unsubscribe',invoke:'request',send:'notification',sendSync:'startup'};
const rows=require('./contracts.json').preload.map(({name,owner,type,calls})=>({
  name,owner,kind:calls.length?[...new Set(calls.map(c=>kinds[c.op]))].join('+'):type==='function'?'adapter':type,
  channels:calls.map(c=>c.channel),route:routes[name]??(name==='getAiSettings'?'excluded':'disabled')
}));
assert.equal(new Set(rows.map(x=>x.name)).size,227);
for(const name of Object.keys(routes)) assert(rows.some(x=>x.name===name));
fs.writeFileSync(path.join(__dirname,'bridge-map.json'),JSON.stringify(rows,null,2)+'\n');
fs.rmSync(out,{recursive:true,force:true});fs.mkdirSync(out,{recursive:true});
const small=process.argv.includes('--release'),panels=['panels.js','search.js','adapters.js','sources.js','source-ui.js','catalog.js','catalog-ui.js','catalog.css','transfers.js','players.js','embedded.js','captions.js','hosted.js'];
if(!small)fs.writeFileSync(path.join(out,'caption-model.js'),'export default ('+require('../../src/caption-model.cjs').toString()+')();');
const expected=new Set([...(small?[]:['caption-model.js']),'index.html','bridge.js','storage.js','electron.js','player-choice.js','preload.js']);
function copy(dir,prefix=''){
 for(const [name,f] of Object.entries(dir)){
  assert(!/[\\/:]/.test(name)&&!['.','..'].includes(name));
  const key=prefix+name;
  if(f.files){copy(f.files,key+'/');continue;}
  // Only the web app has a service worker.
  if(['index.html','ngsw.json','ngsw-worker.js','safety-worker.js','worker-basic.min.js'].includes(key)||key.endsWith('.map'))continue;
  let data=asset(key);
  if(key.endsWith('.js')){
   assert(!data.includes('getAiSettings')&&!data.includes('GET_AI_SETTINGS'),key);
   if(key==='main-3FKE5A56.js'){
    const old='getAppVersion(){return l$2.version}';
    assert.equal(data.toString().split(old).length,3);
    const windowService='let e=window.electron;e?.getWindowState';
    assert.equal(data.toString().split(windowService).length,2);
    data=data.toString().replaceAll(old,'getAppVersion(){return window.iptvcraft.version}')
     .replace(windowService,'let e=window.iptvcraft;e?.getWindowState');
   }
  }
  if(key==='main-3FKE5A56.js'||key==='chunk-CRINUbbc.js'){
   let code=data.toString();
   const patch=(a,b,count=1)=>{assert.equal(code.split(a).length,count+1,a);code=code.replaceAll(a,()=>b)};
   if(key.startsWith('main')){
    // The browser build names a third-party parser. Never address it from the desktop.
    patch('https://iptvnator-playlist-parser-api.vercel.app','http://tauri.localhost/no-gateway');
    for(const method of ['showApplicationMenu','minimizeWindow','toggleMaximizeWindow','closeWindow'])
     patch('window.electron?.'+method,'window.iptvcraft?.'+method,method==='showApplicationMenu'?2:1);
    patch('onAppMenuAction?.(async o=>{if(!e.destroyed)if(o===`settings`)','onAppMenuAction?.(async o=>{if(!e.destroyed)if(o[0]===`/`)await r.navigateByUrl(o);else if(o===`settings`||o===`preferences`)');
    patch('window.electron?.onAppMenuAction','window.iptvcraft?.onAppMenuAction');
    patch('getBridge(){return window.electron}','getBridge(){return window.iptvcraft}');
    patch('initSettings(){this.settingsService.getValueFromLocalStorage',
     'initSettings(){window.iptvcraft.bindSettings(async patch=>{const s=this.settingsStore;await s.loadSettings();if(patch){await s.updateSettings(patch);if(patch.theme)this.settingsService.changeTheme(patch.theme);if(patch.language)await this.dateLocales.use(patch.language)}return {language:s.language(),theme:s.theme()}});this.settingsService.getValueFromLocalStorage');
   }else{
    if(code.includes('api.github.com/repos/4gray')){const online=code.match(/getAppVersion\(\)\{return this\.http\.get\(.https:\/\/api\.github\.com\/repos\/4gray\/iptvnator\/releases.*?\}(?=isVersionOutdated)/);
    assert(online);
    patch(online[0],'getAppVersion(){return window.iptvcraft.version}');
    patch('checkAppVersion(){this.appVersion.getAppVersion().pipe(Be(1)).subscribe({next:t=>this.showVersionInformation(t),error:()=>{}})}','checkAppVersion(){this.version.set(this.appVersion.getAppVersion())}');}
    for(const method of ['setWindowCloseGuard','onWindowCloseRequested','confirmWindowClose','cancelWindowClose'])
     patch('window.electron?.'+method,'window.iptvcraft?.'+method);
   }
   data=code;
  }
  if(key==='chunk-CTCCYcQx.js'){
   const old='/^iptvnator-artwork:\\/\\/image\\/[0-9a-f]{64}$/';data=data.toString();assert.equal(data.split(old).length,2);
   data=data.replace(old,()=>'/^http:\\/\\/craftart\\.localhost\\/image\\/[0-9a-f]{64}$/');
  }
  if(['chunk-L7wE3vvd.js','chunk-CRINUbbc.js','chunk-C-ADj0kO.js'].includes(key))data=ui.patch(key,data.toString());
  if(player.edits[key])data=player.patch(key,data.toString());if(player.desktop[key])data=player.patch(key,data.toString(),player.desktop);
  const locale=/^assets\/i18n\/(.+)\.json$/.exec(key)?.[1];
  if(locale){assert(ui.text[locale],locale);const words=JSON.parse(data);assert(words.SOURCE_SYNC.OPEN_SETTINGS&&words.HOSTED_SERVER.DISABLE_AUTOSTART,locale);words.SOURCE_SYNC.CONNECT_FIRST=ui.text[locale];assert(ui.share[locale],locale);words.HOSTED_SERVER.CRAFT_SHARE=ui.share[locale];assert(ui.enable[locale]&&words.SOURCE_SYNC.CONNECTION_FAILED,locale);words.SOURCE_SYNC.CRAFT_ENABLE=ui.enable[locale];words.CRAFT_ABOUT=player.about;words.SETTINGS.CRAFT_HTML5='Auto · Native HLS / HLS.js';data=JSON.stringify(words);}
  if(/\.(js|css|json|html|webmanifest)$/.test(key))data=names.brand(data.toString());
  if(key.endsWith('.js'))assert(!data.includes('api.github.com/repos/4gray')&&!data.includes('playlist-parser-api'),key);
  expected.add(key);
  const dest=path.join(out,key);
  fs.mkdirSync(path.dirname(dest),{recursive:true});
  fs.writeFileSync(dest,data);
 }
}
copy(web);
const index=html.replace(/<meta http-equiv="Content-Security-Policy"[^>]*>/,'')
 .replace('<base href="./"/>','<base href="/"/>')
 .replace('<script src="main-3FKE5A56.js" type="module"></script>','<script src="bridge.js" type="module"></script>')
 .replace('</head>','<link rel="stylesheet" href="craft.css"></head>');
assert(index.includes('<base href="/"/>')&&index.includes('src="bridge.js"')&&!index.includes('Content-Security-Policy'));
// The screens arrive while bridge.js connects. They run only afterwards.
const early=new Set(['main-3FKE5A56.js']);for(const f of early)for(const m of fs.readFileSync(path.join(out,f),'utf8').matchAll(/(?:^|[;}])(?:import|export)\s*(?:[^;'"()`]*?from)?\s*['"`]\.\/([\w.-]+\.js)['"`]/g))early.add(m[1]);
assert(early.size>5&&[...early].every(f=>fs.existsSync(path.join(out,f))));
fs.writeFileSync(path.join(out,'index.html'),names.brand(index).replace('</head>',()=>[...early,'electron.js','preload.js'].map(f=>`<link rel="modulepreload" href="${f}">`).join('')+'</head>'));console.log(early.size,'files load early');
for(const f of ['_md','_u64','utils','legacy','sha2']){fs.mkdirSync(path.join(out,'noble'),{recursive:true});fs.writeFileSync(path.join(out,'noble',f+'.js'),optz.bytes('node_modules/@noble/hashes/'+f+'.js'));expected.add('noble/'+f+'.js');}
fs.writeFileSync(path.join(out,'preload.js'),names.brand('export default function(require,process,exports){const module={exports};'+optz.read('electron-backend/main.preload.js').replace(/\/\/# sourceMappingURL.*/,'')+'\n}'));
fs.copyFileSync(path.resolve(__dirname,'../shell/electron.js'),path.join(out,'electron.js'));fs.copyFileSync(path.resolve(__dirname,'../shell/player-choice.js'),path.join(out,'player-choice.js'));
fs.copyFileSync(path.resolve(__dirname,'../shell/bridge.js'),path.join(out,'bridge.js'));

fs.copyFileSync(path.resolve(__dirname,"../shell/storage.js"),path.join(out,"storage.js"));
for(const file of ['names.js','desktop.js','craft.css',...(small?[]:panels)]){
 expected.add(file);
 fs.copyFileSync(path.resolve(__dirname,'../shell',file),path.join(out,file));
}
require('./branding.cjs').desktop(out,expected);
const actual=fs.readdirSync(out,{recursive:true,withFileTypes:true})
 .filter(f=>!f.isDirectory()).map(f=>path.relative(out,path.join(f.parentPath,f.name)).split(path.sep).join('/'));
assert.deepEqual(new Set(actual),expected,'Unexpected or missing embedded files');
console.log(expected.size,'Angular files and',rows.length,'preload mappings checked');
