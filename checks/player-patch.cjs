'use strict';
// Shared by the desktop app and the web app: one subtitle entry (CC), the import counter, poster retries and the source links of the side menu. Every edit asserts one match.
const assert=require('node:assert/strict');
const source=name=>require('node:fs').readFileSync(require('node:path').resolve(__dirname,'../shell',name),'utf8').replace(/\r\n/g,'\n');
// Providers move, but their lists keep naming the old image server. The current server has the same /images/<hash> file, so ask it first and the old one last.
const posters=()=>{
 const src=Object.getOwnPropertyDescriptor(HTMLImageElement.prototype,'src'),own=/^https?:\/\/[^/]+(\/images\/[0-9a-f]{32}\.\w{3,4})$/i,plans=new WeakMap(),dead=new Set();
 const origin=u=>{try{return new URL(u).origin}catch{return''}};
 const load=(img,p)=>{p.now=p.queue.shift();p.at=performance.now();src.set.call(img,p.now);};
 const plan=(url,tried)=>{
  const m=own.exec(url),hosts=globalThis.craftHosts||[],from=origin(url);
  if(!m||!hosts.length||hosts.includes(from))return null;
  const queue=hosts.slice(0,3).map(h=>h+m[1]);if(!tried&&!dead.has(from))queue.push(url);
  return {url,queue};
 };
 Object.defineProperty(HTMLImageElement.prototype,'src',{...src,set(v){const p=plan(v);if(p){plans.set(this,p);load(this,p);}else{plans.delete(this);src.set.call(this,v);}}});
 addEventListener('error',e=>{
  const img=e.target;if(!(img instanceof HTMLImageElement))return;
  let p=plans.get(img);
  if(!p){p=plan(img.getAttribute('src'),true);if(!p)return;plans.set(img,p);}
  // An old server that never answers holds a poster for 20 seconds. Ask it once.
  else if(p.now===p.url&&performance.now()-p.at>5000)dead.add(origin(p.url));
  if(p.queue.length){e.stopImmediatePropagation();load(img,p);}
 },true);
};
// The About page: what this project is, in place of the links and donation cards of the original project. The license notice that MIT asks for is in Notices.
const about={SUBTITLE:'Version and information about IPTVCraft.',
 PROJECT:'Personal project',PROJECT_TEXT:'IPTVCraft is a personal, non-commercial hobby project. It is free and comes as is, without any warranty.',
 CONTENT:'No content included',CONTENT_TEXT:'IPTVCraft is only a player. It does not provide, host or sell channels, films, series or playlists. Add only sources that you are allowed to use.',
 SOFTWARE:'Open-source software',SOFTWARE_TEXT:'IPTVCraft is built with open-source software. The licenses and notices are in the Notices folder of the download.'};
// A tip for the developer. The app opens this one address in the browser of the user (shell/src/main.rs). Icon: Simple Icons (CC0).
const kofi='https://ko-fi.com/supa019',cup='M11.351 2.715c-2.7 0-4.986.025-6.83.26C2.078 3.285 0 5.154 0 8.61c0 3.506.182 6.13 1.585 8.493 1.584 2.701 4.233 4.182 7.662 4.182h.83c4.209 0 6.494-2.234 7.637-4a9.5 9.5 0 0 0 1.091-2.338C21.792 14.688 24 12.22 24 9.208v-.415c0-3.247-2.13-5.507-5.792-5.87-1.558-.156-2.65-.208-6.857-.208m0 1.947c4.208 0 5.09.052 6.571.182 2.624.311 4.13 1.584 4.13 4v.39c0 2.156-1.792 3.844-3.87 3.844h-.935l-.156.649c-.208 1.013-.597 1.818-1.039 2.546-.909 1.428-2.545 3.064-5.922 3.064h-.805c-2.571 0-4.831-.883-6.078-3.195-1.09-2-1.298-4.155-1.298-7.506 0-2.181.857-3.402 3.012-3.714 1.533-.233 3.559-.26 6.39-.26m6.547 2.287c-.416 0-.65.234-.65.546v2.935c0 .311.234.545.65.545 1.324 0 2.051-.754 2.051-2s-.727-2.026-2.052-2.026m-10.39.182c-1.818 0-3.013 1.48-3.013 3.142 0 1.533.858 2.857 1.949 3.897.727.701 1.87 1.429 2.649 1.896a1.47 1.47 0 0 0 1.507 0c.78-.467 1.922-1.195 2.623-1.896 1.117-1.039 1.974-2.364 1.974-3.897 0-1.662-1.247-3.142-3.039-3.142-1.065 0-1.792.545-2.338 1.298-.493-.753-1.246-1.298-2.312-1.298';
const tipMake='kr(51,`div`,16)(52,`div`,41)(53,`h4`),DE(54,`Tip a coffee`),ic$1(),kr(55,`p`),DE(56,`Do you like IPTVCraft? You can support it with a coffee. This is voluntary and unlocks nothing.`),ic$1()(),kr(57,`a`,29),DE(58,`Support me on Ko-fi`),ic$1()(),';
const tipStyle=`.craft-kofi{display:inline-flex;align-items:center;justify-content:center;gap:8px;flex:none;padding:9px 16px;border-radius:999px;background:#ff5e5b;color:#1c1010;font-size:14px;font-weight:600;line-height:20px;text-decoration:none;white-space:nowrap}.craft-kofi:hover{background:#ff7c79}.craft-kofi:focus-visible{outline:2px solid currentColor;outline-offset:2px}.craft-kofi:before{content:"";width:20px;height:20px;background:currentColor;mask:url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'%3E%3Cpath d='${cup}'/%3E%3C/svg%3E") center/contain no-repeat}`;
const aboutRows=['PROJECT','CONTENT','SOFTWARE'];
const aboutMake='kr(25,`section`,2)(26,`div`,3),'+aboutRows.map((k,i)=>{const b=27+i*8;return `kr(${b},\`div\`,16)(${b+1},\`div\`,41)(${b+2},\`h4\`),DE(${b+3}),BE(${b+4},\`translate\`),ic$1(),kr(${b+5},\`p\`),DE(${b+6}),BE(${b+7},\`translate\`),ic$1()()(),`;}).join('')+tipMake+'ic$1()(),';
const aboutFill=aboutRows.map((k,i)=>{const b=27+i*8,v=21+i*4;return `nv(${i?5:6}),vp$1(UE(${b+4},${v},\`CRAFT_ABOUT.${k}\`)),nv(3),vp$1(UE(${b+7},${v+2},\`CRAFT_ABOUT.${k}_TEXT\`)),`;}).join('')+'nv(34),';
const edits={
 // The import counter took the exact number and then added the last batch again, so it passed the total.
 'main-3FKE5A56.js':[['import{$ as ie,A as Tl,',`(${posters})();import{$ as ie,A as Tl,`],
  ['let y=0,C=0,M=E=>{y+=E,','let y=0,C=0,craftN=0,M=E=>{y+=E,craftN=0,'],
  ['w=E=>{C+=E,B$3(e,x=>({importCount:C,activeImportCurrentCount:x.activeImportCurrentCount+E}))}','w=E=>{C+=E,craftN+=E,B$3(e,x=>({importCount:C,activeImportCurrentCount:Math.max(x.activeImportCurrentCount,craftN)}))}']],
 // Links that led to the original project: its site, chat, donations and server guides, which describe another program. The credit stays in Notices.
 'chunk-CRINUbbc.js':[[/var ko=`https:\/\/github\.com\/4gray\/iptvnator\/blob\/[^`]*`;var qi=\{desktop:[^}]*\}/,'var qi={desktop:``,https:``,connection:``}'],
  ...['github.com/4gray/iptvnator','4gray.github.io/iptvnator/','t.me/iptvnator','github.com/sponsors/4gray','ko-fi.com/4gray'].map(u=>['`https://'+u+'`','``']),
  ['this.buildCommit=Js;','this.buildCommit=String();'], // The commit of the original project.
  ['SETTINGS.ABOUT_SUBTITLE','CRAFT_ABOUT.SUBTITLE'],
  [/kr\(25,`section`,2\)\(26,`div`,14\)\(27,`h3`\).*?(?=kr\(80,`div`,30\))/,aboutMake],[/\[`href`,``,[^\]]*`link-github`[^\]]*\]/,'[1,`setting-item`]'],[/nv\(4\),vp\$1\(UE\(29,21,`SETTINGS\.COMMUNITY`\)\).*?(?=vp\$1\(UE\(84,35,)/,aboutFill],
  [/\[`mat-flat-button`,``,`href`,``,[^\]]*`support-kofi`[^\]]*\]/,'[`href`,`'+kofi+'`,`target`,`_blank`,`rel`,`noreferrer noopener`,`data-test-id`,`craft-kofi`,1,`craft-kofi`]'],['styles:[`app-settings-about-section{display:contents}','styles:[`'+tipStyle+'app-settings-about-section{display:contents}']],
 'chunk-O3bsik4r.js':[[/,\{id:`community`,section:`about`[^}]*\},\{id:`support`,section:`about`[^}]*\}\]/,']']],
 'chunk-BTEAVu2x.js':[['https://github.com/4gray/iptvnator/wiki/What-is-mpv-video-player-and-how-to-install-it-on-different-operating-systems%3F','https://mpv.io/installation/']],
 // A reload forgot the open source, and the menu lost Movies, Live TV and Series. It keeps the last one, or offers the first account.
 'chunk-DDp9oH7u.js':[['this.router=C(le$1);this.store=C(B);','globalThis.craftRouter=this.router=C(le$1);this.store=C(B);'],['this.railContext=it(()=>{let e=this.currentContext();if(e)return e;','this.railContext=it(()=>{const craftId=this.activePlaylist()?._id;globalThis.craftHosts=[...new Set([...this.playlists()].sort((a,b)=>(b._id===craftId)-(a._id===craftId)).map(p=>{try{return p.serverUrl&&new URL(p.serverUrl).origin}catch{}}).filter(Boolean))];let e=this.currentContext();if(e){try{localStorage.setItem("craft.source.last",e.playlistId)}catch{}return e}'],
  ['let o=this.activePlaylist();return o?._id?{provider:ea(o),playlistId:o._id}:null});','let o=this.activePlaylist();if(!o?._id){const all=this.playlists();let last;try{last=localStorage.getItem("craft.source.last")}catch{}o=all.find(p=>p._id===last)||all.find(p=>ea(p)!=="playlists")||all[0]}return o?._id?{provider:ea(o),playlistId:o._id}:null});'],
  ['if(!this.isDashboardRoute())return null;let e=this.railContext();','if(!this.isDashboardRoute()||!this.activePlaylist()?._id)return null;let e=this.railContext();']],
 // The player asks before it opens a stream and can be stopped from another device (shell/streams.js).
 // A poster that failed once stayed blank until the page was opened again. Three later tries.
 'chunk-CWPcZtWR.js':[
  // The title only repeated itself in a box. It shows when the line is cut off.
  ['nv(2),Qf(`matTooltip`,i.title()),nv(),uc$1(` `,i.title(),` `)','nv(2),Qf(`matTooltip`,(h=>h&&h.scrollWidth>h.clientWidth?i.title():``)(document.querySelector(`.player-shell__title`))),nv(),uc$1(` `,i.title(),` `)'],
  ['this.ownership=jo$1({','this.craftOpen=Ae(!globalThis.craftStreams);this.craftAt=Ae(null);ys$2(()=>{this.resolvedPlayback()?.streamUrl;this.playbackSourceRevisionToken();const e=!!globalThis.electron&&this.selectedPlayer()===`embedded-mpv`;re(()=>globalThis.craftStreams?.view(this,e))});this.ownership=jo$1({'],
  ['renderable:()=>!this.liveAutoFormat.pending()','renderable:()=>this.craftOpen()&&!this.liveAutoFormat.pending()'],
  ['this.effectiveStartTime=it(()=>','this.effectiveStartTime=it(()=>this.craftAt()??'],
  ['ngOnDestroy(){this.activity.flush(),this.live','ngOnDestroy(){globalThis.craftStreams?.gone(this);this.activity.flush(),this.live'],
  ['onImageError(n,t){','onImageError(n,t){const tries=this.craftTries??=new Map(),k=tries.get(t)||0;if(k<3){tries.set(t,k+1);setTimeout(()=>this.failedArtworkUrls.update(i=>{let o=new Set(i);return o.delete(t),o}),[4e3,2e4,6e4][k])}'],
  ['onImageError(){this.artworkFailed.set(!0)}','onImageError(){const url=this.posterUrl(),tries=this.craftTries??=new Map(),k=tries.get(url)||0;if(k<3){tries.set(url,k+1);setTimeout(()=>{if(this.posterUrl()===url)this.artworkFailed.set(!1)},[4e3,2e4,6e4][k])}this.artworkFailed.set(!0)}']],
 // Continue a film or an episode of another device at its position.
 'chunk-D42SfieH.js':[['f=t?this.routePlaybackPosition():null;','craftAt=t?globalThis.craftStreams?.start("vod",k):void 0,f=craftAt!==void 0?{positionSeconds:craftAt}:t?this.routePlaybackPosition():null;'],
  ['this.initializeVodDetails(e,t))}),this.watched.bind(','this.initializeVodDetails(e,t))}),ys(()=>{const v=this.playableVodItem(),t=this.selectedVodId(),e=this.xtreamStore.currentPlaylist()?.id;v&&re$2(()=>{globalThis.craftStreams?.ready("vod",e,t)&&this.resumeVod(v)})}),this.watched.bind('],
  ['startTime:n?0:y?.positionSeconds','startTime:n?0:globalThis.craftStreams?.start("episode",e.id)??y?.positionSeconds']],
 // The dashboard rows gave up after one failure too.
 'chunk-l_Ki-OXd.js':[['markFailed({id:e,imageUrl:t}){t&&(','markFailed({id:e,imageUrl:t}){if(t&&this.manageImageFailures()){const tries=this.craftTries??=new Map(),k=tries.get(t)||0;if(k<3){tries.set(t,k+1);setTimeout(()=>this.failedImages.update(a=>{const o={...a};if(o[e]===t)delete o[e];return o}),[4e3,2e4,6e4][k])}}t&&(']],
 // The Embedded MPV bar had its own subtitle menu.
 'chunk-kp_XsZZW.js':[['n.capabilities().subtitles&&n.hasSubtitleTracks()?36:-1','-1'],
  // Its picture size button had the icon of "Picture and sound", which holds that choice now.
  ['n.videoFitCommand()?38:-1','-1'],
  // An open panel hid the whole picture. The shell cuts openings instead (shell/electron.js).
  ['this.overlayVisibility.overlayActive()?ut:z(t)','z(t)']],
 // The settings panel had a subtitle section.
 'chunk-w9s4wKzW.js':[['subtitles:n.subtitles&&t.subtitleTracks.length>0||n.externalSubtitles,quality:','subtitles:!1,quality:']],
 'craft-media.js':[
  // CC takes the place of the menu it replaces and is filled while subtitles are on.
  ["target.insertBefore(p.cc,host?.querySelector(':scope > .player-controls__tune,:scope > .vjs-fullscreen-control')||null);",
   "target.insertBefore(p.cc,host?.querySelector(':scope > .embedded-mpv-player__volume-group')?.nextSibling||host?.querySelector(':scope > .player-controls__tune,:scope > .vjs-fullscreen-control')||null);"],
  [" function tick(p){"," function lit(p){\n  const s=p.adapter?.state?.(),on=s?.subtitleTracks?.length?s.subtitlesEnabled??s.subtitleTracks.some(t=>t.selected):textTracks(p,p.root.querySelector('video')).some(t=>t.mode==='showing');\n  if(p.lit===!!on||!p.cc)return;\n  p.lit=!!on;Object.assign(p.cc.firstChild.style,on?{background:'#fff',color:'#111',borderColor:'#fff'}:{background:'',color:'',borderColor:''});\n }\n function tick(p){"],
  ["  button(p);\n  if(!embedded)renderText(p);","  button(p);lit(p);moreButtons(p);\n  if(!embedded)renderText(p);"],
  // Without a player the page only looks for its settings row, and rarely (shell/streams.js holds the rest).
  ["let lastPoll=0;\n setInterval(()=>{",source('streams.js')+" let lastPoll=0;\n (function beat(){\n  setTimeout(beat,players.size||dialog.open?125:700);"],[" },125);\n"," })();\n"],
  ["native(session,{style});","{native(session,{style});if(tuned())native(session,{tune})}"],
  // The panel looks like the settings panel, stays open while a file is chosen and says when one cannot be read.
  ["'<header><span class=\"craft-badge\">CC</span><h2 id=\"craft-title\">Subtitles & tracks</h2><button aria-label=\"Close\">✕</button></header>'+\n '<div class=\"craft-preview\"><div class=\"craft-demo\"><span>Every story has a beginning.</span></div></div>'+\n '<section><div class=\"craft-tracks\"></div><div class=\"craft-title\">Saved presets</div>'+\n '<div class=\"craft-row\"><select",
   "'<header><h2 id=\"craft-title\">Subtitles</h2><button class=\"craft-done\" type=\"button\" aria-label=\"Close\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M19 6.4 17.6 5 12 10.6 6.4 5 5 6.4 10.6 12 5 17.6 6.4 19 12 13.4 17.6 19 19 17.6 13.4 12z\"/></svg></button></header>'+\n '<section><div class=\"craft-status\" role=\"status\"></div><div class=\"craft-tracks\"></div><div class=\"craft-title\">Appearance</div><div class=\"craft-preview\"><div class=\"craft-demo\"><span>Every story has a beginning.</span></div></div><div class=\"craft-fields\"></div><div class=\"craft-title\">Presets</div>'+\n '<div class=\"craft-row craft-line\"><select"],
  ["'<div class=\"craft-row\"><input aria-label=\"Preset name\"","'<div class=\"craft-row craft-line\"><input aria-label=\"Preset name\""],
  [" '<div class=\"craft-title\">Subtitle appearance</div><div class=\"craft-fields\"></div>'+\n '<small>Saved on this device. Native fullscreen and image subtitles may use the player’s own styling.</small><small class=\"craft-status\" role=\"status\"></small></section>'+\n '<footer><button data-action=\"reset\">Reset to defaults</button><button class=\"craft-done\">Done</button></footer>';",
   " '<button class=\"craft-option craft-load\" data-action=\"reset\"><span>Reset to defaults</span></button><small>Saved on this device. Native fullscreen and image subtitles may use the player’s own styling.</small></section>';"],
  ['tracks.after(row,fillRow,',"tracks.after(el('div','craft-title','iPhone'),mode,external,row,fillRow,"],
  ["  tracks.before(mode,external);\n",""],["external=el('button','','Open in VLC')","external=el('button','craft-option','Open in VLC')"],
  ["   q('section').scrollTop=0;","   place();q('section').scrollTop=0;"],
  ["if(dialog.open)paint(q('.craft-demo'),0,true)","if(dialog.open){place();paint(q('.craft-demo'),0,true)}"],
  ["lastPoll=Date.now();settings();","lastPoll=Date.now();settings();healthButton();for(const p of players.values())keepFile(p);"],
  // Video.js lists its own tracks only, so a loaded file was selected and never drawn.
  ["return list(own?.length?own:v?.textTracks).filter(","return [...new Set([...list(own),...list(v?.textTracks)])].filter("],
  // Subtitles stay on the picture: our own layer and Apple's full-screen player.
  [" function renderText(p){",source('subtitle-place.js')+" function renderText(p){"],
  ["  fitPicture(p,v);\n  const lines=[];","  fitPicture(p,v);\n  const craftNative=v.webkitDisplayingFullscreen===true||v===(document.fullscreenElement||document.webkitFullscreenElement);\n  if(textTracks(p,v).some(t=>t.mode==='showing'))measureBars(p,v);\n  if(!craftNative)placeOverlay(p,v);\n  if(craftNative||p.placed?.size)placeCues(p,v,craftNative);\n  const lines=[];"],
  [/ async function fillTracks\(p,force=false\)\{[\s\S]*?\n \}\n(?= function textTracks\()/,source('subtitle-panel.js')]],
 'craft-media.css':[[/dialog\.craft-dialog\{[\s\S]*?@media\(max-height:440px\)[^\n]*\n/,source('subtitle-panel.css')+source('streams.css')],['.craft-dialog input[type=checkbox]{width:20px;height:20px}',''],['.craft-dialog select{max-width:100%}','']],
 // The browser players take a file from that panel, whatever happened to the stream while it was chosen.
 'chunk-BcXrYV0g.js':[['addExternalSubtitleFile:()=>{try{this.opts.addExternalSubtitleFile?.()}catch{}}','addExternalSubtitleFile:f=>{try{return this.opts.addExternalSubtitleFile?.(f)}catch{}}']],
 'chunk-maRuN63G.js':[['addExternalSubtitleFile:()=>this.pickExternalSubtitle()','addExternalSubtitleFile:f=>this.pickExternalSubtitle(f)'],
  ['pickExternalSubtitle(){let e=','async pickExternalSubtitle(f){if(f){const content=globalThis.craftSubtitle(Jc(await f.arrayBuffer())),ok=!this.destroyed&&this.tracks.addExternalSubtitleFile({name:f.name,format:"srt",content});this.config.adapter.refresh();return ok}let e=']]
};
// Desktop only. "Open in external player" shows every installed player (shell/player-choice.js), so the menu names none.
const choose=[/\nfunction chooseLocalPlaybackApp\(\) \{[\s\S]*?\n\}\n/,'\nfunction chooseLocalPlaybackApp(){return globalThis.craftApp.choose()}\n'],hint=["hint:`VLC / MPV`",'hint:null'];
const desktop={
 'chunk-CWPcZtWR.js':[hint,choose],'chunk-D42SfieH.js':[hint,choose],'chunk-BkX2S6DH.js':[choose],
 'chunk-L7wE3vvd.js':[['hint:n.externalPlayerHint','hint:null'],['this.session().player.toUpperCase()','(this.session().app??this.session().player.toUpperCase())']],
 'main-3FKE5A56.js':[['return await window.electron[a?`openInMpv`:`openInVlc`](','return await(globalThis.craftApp?.take()??window.electron[a?`openInMpv`:`openInVlc`])('],
  ['this.showPlayerLaunchError(a?`MPV`:`VLC`,d)','this.showPlayerLaunchError(d?.craftName??(a?`MPV`:`VLC`),d)']]
};
module.exports={about,edits,desktop,patch(name,code,set=edits){for(const [a,b] of set[name]||[]){assert.equal(code.split(a).length,2,name+': '+String(a).slice(0,80));code=code.replace(a,()=>b);}return code;}};
