'use strict';
// Build step: join the CommonJS packages of the backend that are really used in one file. Hundreds of small files cost
// time at each start. Packages in the newer module format stay as files. Returns the names of all packages for the notices.
const fs=require('node:fs'),path=require('node:path'),{createRequire,isBuiltin}=require('node:module'),assert=require('node:assert/strict');
module.exports=out=>{
 const dir=path.join(out,'node_modules'),text=f=>fs.readFileSync(f,'utf8'),rel=f=>path.relative(out,f).replaceAll('\\','/');
 const walk=d=>fs.readdirSync(d,{recursive:true,withFileTypes:true}).filter(e=>e.isFile()).map(e=>path.join(e.parentPath,e.name));
 const app=[path.join(out,'electron-backend/main.app.js'),path.join(out,'electron-backend/deferred-events.js'),...walk(path.join(out,'dist')).filter(f=>f.endsWith('.js'))];
 const calls=s=>[...s.replace(/\/\*[\s\S]*?\*\//g,'').replace(/^\s*\/\/.*$/gm,'').matchAll(/\brequire\(([^)]*)\)/g)].map(m=>{const q=/^\s*["']([^"']+)["']\s*$/.exec(m[1]);return q?q[1]:null;});
 const wanted=new Set(app.flatMap(f=>calls(text(f))).filter(n=>n&&!n.startsWith('.')&&!isBuiltin(n))),from=createRequire(app[0]);
 const packages=walk(dir).filter(f=>/node_modules[\\/](@[^\\/]+[\\/])?[^\\/]+[\\/]package\.json$/.test(f)).map(f=>rel(path.dirname(f)).slice(13)).sort();
 const shims=new Set(['electron','better-sqlite3','electron-updater']);
 const manifest=f=>{for(let d=path.dirname(f);;d=path.dirname(d))if(fs.existsSync(path.join(d,'package.json'))&&JSON.parse(text(path.join(d,'package.json'))).name)return path.join(d,'package.json');};
 const newer=f=>/\.mjs$/.test(f)||/\.js$/.test(f)&&JSON.parse(text(manifest(f))).type==='module';
 const files=new Map(),list=[],entries={},keep=new Set();
 // Only parseISO of date-fns is used. Its index would load 300 files.
 const used=new Set(app.flatMap(f=>[...text(f).matchAll(/date_fns_\d+\.(\w+)/g)].map(m=>m[1])));assert.deepEqual([...used],['parseISO']);
 const index=from.resolve('date-fns');
 const add=file=>{
  if(files.has(file))return files.get(file);
  const id=list.length,item={name:rel(file),links:{},code:text(file)};files.set(file,id);list.push(item);
  if(file.endsWith('.json')){item.code='module.exports='+item.code;return id;}
  if(file===index)item.code="'use strict';\n"+[...used].map(n=>`exports.${n}=require("./${n}.cjs").${n};`).join('\n');
  const near=createRequire(file);
  for(const n of calls(item.code)){
   assert(n,'Computed require in '+item.name);if(isBuiltin(n)||shims.has(n)||Object.hasOwn(item.links,n))continue;
   let to;try{to=near.resolve(n);}catch{assert.equal(n,'supports-color',item.name+' '+n);continue;}
   assert(!newer(to),n);item.links[n]=add(to);
  }
  return id;
 };
 const todo=[];
 for(const n of [...wanted].sort()){
  if(shims.has(n))continue;const file=from.resolve(n);
  if(newer(file))todo.push(file);else entries[n]=add(file);
 }
 // The files that the newer packages reach.
 while(todo.length){
  const f=todo.pop();if(keep.has(f))continue;keep.add(f);keep.add(manifest(f));if(!/\.m?js$|\.cjs$/.test(f))continue;
  const s=text(f);for(const n of newer(f)?[...s.matchAll(/(?:from|import)\s*["']([\w@./:-]+)["']/g)].map(m=>m[1]):calls(s).filter(Boolean))if(!isBuiltin(n))todo.push(createRequire(f).resolve(n));
 }
 const body=list.map(m=>`[${JSON.stringify(m.name)},${JSON.stringify(m.links)},function(exports,require,module,__filename,__dirname){${m.code}\n}]`).join(',\n');
 fs.writeFileSync(path.join(out,'modules.cjs'),`'use strict';
// Packages of the backend, joined by backend/pack.cjs. Their licenses are in Notices/Hosted.txt.
const path=require('node:path'),native=require('node:module').createRequire(path.join(__dirname,'electron-backend/main.app.js')),cache=[];
const load=i=>{
 if(cache[i])return cache[i].exports;
 const [name,links,run]=list[i],filename=path.join(__dirname,name),m=cache[i]={exports:{},id:filename,filename,loaded:false,children:[],paths:[]};
 const require=n=>Object.hasOwn(links,n)?load(links[n]):native(n);
 try{run.call(m.exports,m.exports,require,m,filename,path.dirname(filename));}catch(e){delete cache[i];throw e;}
 m.loaded=true;return m.exports;
};
exports.entries=${JSON.stringify(entries)};
exports.load=n=>load(exports.entries[n]);
`.replace('const load=i','const list=[\n@@];\nconst load=i').replace('@@',()=>body));
 for(const f of walk(dir))if(!keep.has(f))fs.rmSync(f);
 for(const e of fs.readdirSync(dir,{recursive:true,withFileTypes:true}).filter(e=>e.isDirectory()).map(e=>path.join(e.parentPath,e.name)).sort((a,b)=>b.length-a.length))if(!fs.readdirSync(e).length)fs.rmdirSync(e);
 console.log('Joined',list.length,'files, kept',keep.size);
 return packages;
};
