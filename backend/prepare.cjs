'use strict';
// Stage target/backend from the pinned archive and the local adapters.
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process'),assert=require('node:assert/strict');
const {files,bytes,read,zip}=require('../checks/optimized-input.cjs');
const base=path.resolve(__dirname,'..'),out=path.join(base,'target/backend');
fs.rmSync(out,{recursive:true,force:true});
const put=(name,data)=>{const f=path.join(out,name);fs.mkdirSync(path.dirname(f),{recursive:true});fs.writeFileSync(f,data,{flag:'wx'});};
const member=n=>cp.execFileSync('tar.exe',['-xOf',zip,'Portable/Runtime/App/resources/'+n],{maxBuffer:4e6,windowsHide:true});
for(const f of ['start','share','link','codec','electron','hook','sqlite','updater','utility','mpv','apps','vlc','posters','streams','tune'])put(f+'.cjs',fs.readFileSync(path.join(__dirname,f+'.cjs')));
function edit(text,pairs){for(const [a,b,n=1] of pairs){assert.equal(text.split(a).length-1,n,a);text=text.replaceAll(a,()=>b);}return text;}
put('electron-backend/main.app.js',edit(read('electron-backend/main.app.js'),[
 // The user's choice to start the server by hand outlives the next manual start.
 ["        autoStart: store_service_1.store.get(store_service_1.HOSTED_SERVER_ENABLED, false),","        autoStart: store_service_1.store.get(store_service_1.HOSTED_SERVER_ENABLED, false),\n        noAutoStart: store_service_1.store.get('IPTVCRAFT_NO_AUTOSTART', false),\n        share: globalThis.craftShare?.enabled() ?? false,"],
 // backend/share.cjs keeps the server's copy of this library up to date while it runs.
 ["function setHostedServerSession(value) {\n    session = value;\n","function setHostedServerSession(value) {\n    session = value;\n    globalThis.craftShare?.session(value);\n"],
 ["function stopHostedServerOnQuit() {\n","globalThis.craftStore = store_service_1.store;\nfunction stopHostedServerOnQuit() {\n"],
 // Connecting to a server restarts the app. A running server continues afterwards.
 ["function stopHostedServerForRestart() {\n","function stopHostedServerForRestart() {\n    store_service_1.store.set('IPTVCRAFT_RESUME_SERVER', state.state === 'running');\n"],
 ["        if (store_service_1.store.get(store_service_1.HOSTED_SERVER_ENABLED, false))\n","        const resumeServer = store_service_1.store.get('IPTVCRAFT_RESUME_SERVER', false);\n        if (resumeServer)\n            store_service_1.store.set('IPTVCRAFT_RESUME_SERVER', false);\n        if (resumeServer || store_service_1.store.get(store_service_1.HOSTED_SERVER_ENABLED, false))\n"],
 ["store_service_1.store.set(store_service_1.HOSTED_SERVER_ENABLED, true);","store_service_1.store.set(store_service_1.HOSTED_SERVER_ENABLED, !store_service_1.store.get('IPTVCRAFT_NO_AUTOSTART', false));"],
 ["        if (command === 'stop')\n            return run(async () => {","        if (command && typeof command === 'object' && typeof command.share === 'boolean') {\n            globalThis.craftShare.set(command.share);\n            return status();\n        }\n        // A connected app needs its server at every start.\n        if (command && typeof command === 'object' && command.craftConnect === true && state.state === 'running')\n            return globalThis.craftShare.flush().then(() => run(async () => {\n                store_service_1.store.set('IPTVCRAFT_NO_AUTOSTART', false);\n                store_service_1.store.set(store_service_1.HOSTED_SERVER_ENABLED, true);\n            }));\n        if (command && typeof command === 'object' && typeof command.autoStart === 'boolean')\n            return run(async () => {\n                store_service_1.store.set('IPTVCRAFT_NO_AUTOSTART', !command.autoStart);\n                store_service_1.store.set(store_service_1.HOSTED_SERVER_ENABLED, command.autoStart && state.state === 'running');\n            });\n        if (command === 'stop')\n            return run(async () => {"],
 ["(root, 'hosted-backend/main.cjs')","(root, '../Hosted/hosted-backend/main.cjs')"],
 ["(root, 'hosted-pwa')","(root, '../Hosted/hosted-pwa')"],
 ["(process.resourcesPath, 'cloudflared', process.platform","(process.resourcesPath, '../Hosted', process.platform"],
]));
put('electron-backend/deferred-events.js',edit(read('electron-backend/deferred-events.js'),[
 // Picture and sound options (tune.cjs).
 ["  if(Number.isFinite(request.delay))set('sub-delay'","  if(request.tune)for(const [key,value] of Object.entries(require('../tune.cjs')(request.tune)))set(key,value);\n  if(Number.isFinite(request.delay))set('sub-delay'"],
 // Posters and ratings that the full movie list leaves out (posters.cjs).
 ["        // Xtream API returns JSON data\n        const result = {\n            payload: response.data,","        await require('../posters.cjs').fill(params, response.data, async (id) => {\n            const part = buildXtreamApiUrl(url, { ...params, category_id: id }).toString();\n            const answer = await (0, validated_axios_1.requestWithValidatedRedirects)(part, { method: 'GET', url: part, headers: config.headers, timeout: 15000, signal: config.signal }, { allowPrivateNetworks: true });\n            return answer.data;\n        }, config.signal);\n        // Xtream API returns JSON data\n        const result = {\n            payload: response.data,"],
 // VLC answers over TCP without a prompt, so take its number line. Both numbers are 0 while a film loads.
 ["    const parse = legacy ? parseVlcRcNumericLine : parseVlcRcNumericResponse;\n    const complete = legacy\n        ? (data) => parseVlcRcNumericLine(data) !== undefined\n        : undefined;","    const parse = parseVlcRcNumericLine;\n    const complete = (data) => parseVlcRcNumericLine(data) !== undefined;"],
 ["    if (Number.isNaN(time) || (legacy && time === 0 && duration === 0))","    if (Number.isNaN(time) || (time === 0 && !duration))"],
 ["        durationSeconds: Number.isNaN(duration) ? null : duration,\n    };\n}\n\n\n/***/ },\n\n/***/ \"./apps/electron-backend/src/app/events/vlc-reusable","        durationSeconds: duration || null,\n    };\n}\n\n\n/***/ },\n\n/***/ \"./apps/electron-backend/src/app/events/vlc-reusable"],
 // VLC is not part of the package. Use the installed one.
 ["        return [path_1.default.resolve(path_1.default.dirname(process.execPath), '..', player.toUpperCase(), player + '.exe')];","        const bundled = path_1.default.resolve(path_1.default.dirname(process.execPath), '..', player.toUpperCase(), player + '.exe');\n        return player === 'vlc' ? [...require('../vlc.cjs').paths(), bundled] : [bundled];"],
 // Players beside VLC and MPV (apps.cjs).
 ["exports[\"default\"] = PlayerEvents;\n","exports[\"default\"] = PlayerEvents;\nrequire('../apps.cjs').register({ sessions: external_player_runtime_1.externalPlayerSessions, playerPath: kind => kind === 'vlc'\n        ? (0, external_player_launch_context_1.normalizeCustomPlayerPath)(store_service_1.store.get(store_service_1.VLC_PLAYER_PATH)) ?? (0, external_player_launch_context_1.getDefaultVlcPath)({})\n        : (0, external_player_launch_context_1.normalizeCustomPlayerPath)(store_service_1.store.get(store_service_1.MPV_PLAYER_PATH)) ?? (0, external_player_launch_context_1.getDefaultMpvPath)({}) });\n"],
 // The checks set this. It only narrows the phone remote to this PC, so Windows Firewall has nothing to ask.
 ["server.listen(this.port, () => {","server.listen(this.port, process.env.IPTVCRAFT_LOCAL_ONLY === '1' ? '127.0.0.1' : undefined, () => {"],["(appPath, 'remote-control-web', 'browser')","(appPath, '../Hosted/remote-control-web', 'browser')"],["function bootstrapDeferredEvents(context) {\n","function bootstrapDeferredEvents(context) {\n    globalThis.craftSource = __webpack_require__(\"./libs/shared/interfaces/src/lib/source-definition.util.ts\");\n"]]));
put('package.json',JSON.stringify({name:'iptvcraft-backend',version:JSON.parse(read('package.json')).version,main:'electron-backend/main.app.js'}));
for(const n of ['database','epg-parser','playlist-refresh']){
 const file=`dist/apps/electron-backend/workers/${n}.worker.js`;let code=member(file);
 // A list of a large library leaves the worker as finished text (start.cjs), not as many thousand objects to copy.
 if(n==='database')code=edit(code.toString(),[["  if (execution.success) {\n    postMessage({","  if (execution.success && message.operation === \"DB_GET_CONTENT\" && Array.isArray(execution.result) && execution.result.length > 500) {\n    const craftJson = new TextEncoder().encode(JSON.stringify(execution.result));\n    flushWorkerSqlStatementCount();\n    import_worker_threads2.parentPort?.postMessage({ type: \"response\", requestId: message.requestId, success: true, result: { craftJson } }, [craftJson.buffer]);\n    return;\n  }\n  if (execution.success) {\n    postMessage({"]]);
 put(file,code);
}
// Markers for the original support check. hook.cjs and the shell provide the player itself.
for(const f of ['embedded_mpv.node','libmpv-2.dll'])put('app.asar.unpacked/electron-backend/native/'+f,'Provided by the IPTVCraft shell\n');
const seen=new Set(),todo=['@noble/hashes','axios','date-fns','drizzle-orm','electron-conf','iptv-playlist-parser','proxy-from-env','shell-path'];
while(todo.length){
 const n=todo.pop();if(seen.has(n))continue;seen.add(n);
 const dir='node_modules/'+n+'/',p=JSON.parse(files[dir+'package.json'].unpacked?member('app.asar.unpacked/'+dir+'package.json'):read(dir+'package.json'));
 for(const d of Object.keys(p.dependencies||{}))if(files['node_modules/'+d+'/package.json'])todo.push(d);
 for(const k of Object.keys(files).filter(k=>k.startsWith(dir))){
  const name=k.slice(dir.length);
  if(/\.(d\.[cm]?ts|ts|map|flow|md)$|(^|\/)(test|tests|docs|example|examples|\.github)\//i.test(name)&&!/licen[sc]e/i.test(name))continue;
  // Drizzle and date-fns ship both module formats. Node loads the CommonJS one.
  if(n==='drizzle-orm'&&(/\.js$/.test(name)||/^(aws|bun|d1|durable|expo|gel|mysql|neon|netlify|node-|op-|pg-proxy|pglite|planetscale|postgres|prisma|singlestore|supabase|sql-js|tidb|vercel|xata|libsql|effect|cockroach|mssql|seed|zod|typebox|valibot|arktype)/.test(name)&&!/^(sqlite|better)/.test(name)))continue;
  if(n==='date-fns'&&(/^(locale|fp|docs)\//.test(name)&&!/^locale\/(en-US|_lib)/.test(name)||/\.js$/.test(name)&&files[dir+name.replace(/\.js$/,'.cjs')]||/^cdn/.test(name)))continue;
  put(k,files[k].unpacked?member('app.asar.unpacked/'+k):bytes(k));
 }
}
// release/build.cjs lists the packages in the notices.
fs.writeFileSync(path.join(base,'target/backend-packages.json'),JSON.stringify(require('./pack.cjs')(out)));
let n=0,size=0;for(const e of fs.readdirSync(out,{recursive:true,withFileTypes:true}))if(e.isFile()){n++;size+=fs.statSync(path.join(e.parentPath,e.name)).size;}
console.log('Backend',n,'files',size,'bytes',seen.size,'packages');
