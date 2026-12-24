'use strict';
const fs=require('node:fs'),assert=require('node:assert/strict');
const suiteLog=require('./p15-matrix.json'),size=require('./p15-compact.json'),perf=require('./p15-perf.json');
const old=require('./p15-size.json'),map=require('./bridge-map.json'),contract=require('./contracts.json');
const current=Object.fromEntries(suiteLog.map(x=>[x.suite,x]));
const matrix=fs.readFileSync('PARITY.md','utf8').split(/\r?\n/).filter(s=>/^\| P(0[3-9]|1[0-4]) /.test(s)).map(s=>s.split('|').map(x=>x.trim()));
const tests={
 P03:['shell.ps1','desktop.ps1'],P04:['shell.ps1','browser-media'],P05:['profile'],
 P06:['sources'],P07:['catalog','profile'],P08:['players'],P09:['embedded','embedded --scaled'],
 P10:['embedded --captions','embedded --captions --scaled'],P11:['hosted'],P12:['media','browser-media'],
 P13:['desktop.ps1','players','shell.ps1'],P14:['recovery','integrity','profile','hosted']
};
const rows=matrix.map(([,part,feature])=>{
 const suites=tests[part];assert(suites.every(x=>current[x]?.passed),part);
 return {part,feature,localSuites:suites};
});
assert.equal(rows.length,20);
assert.deepEqual(map.map(x=>x.name),contract.preload.map(x=>x.name));
const disabled={};
for(const item of map.filter(x=>x.route==='disabled'))(disabled[item.owner]??=[]).push(item.name);
const median=values=>{
 assert(values.length&&values.every(Number.isFinite));
 const sorted=[...values].sort((a,b)=>a-b),m=Math.floor(values.length/2);
 return (sorted[m]+sorted[sorted.length-1-m])/2;
};
const runs={};
for(const app of ['Portable','Tauri']){
 const list=perf.filter(x=>x.app===app);
 assert.deepEqual(list.map(x=>x.round),[1,2,3]);
 const seeks=list.flatMap(x=>x.mpv.seeks);
 assert(seeks.length===9&&seeks.every(x=>Math.abs(x.target-x.seconds)<0.35));
 runs[app]={};
 for(const field of ['windowMs','workingSet','privateBytes','processes','idleOneCorePercent']){
  const observed=list.map(x=>x[field]).filter(Number.isFinite);
  runs[app][field]=observed.length?median(observed):null;
 }
 runs[app].mpvOneCorePercent=median(list.map(x=>x.mpv.oneCorePercent));
 runs[app].seekMs=median(seeks.map(x=>x.ms));
 runs[app].maxSeekErrorSeconds=+Math.max(...seeks.map(x=>Math.abs(x.seconds-x.target))).toFixed(4);
}
const delta=key=>Object.fromEntries(['bytes','zipEstimate'].map(m=>[m,size.cases[key][m]-size.cases.electron[m]]));
const report={rows,disabled,excluded:map.filter(x=>x.route==='excluded').map(x=>x.name),medians:runs,
 importSavings:old.groups.import.bytes-size.groups.import.bytes,withoutImportDelta:delta('withoutImport'),withImportDelta:delta('withImport')};
fs.writeFileSync('checks/p15-report.json',JSON.stringify(report,null,2)+'\n');
console.log(runs,report.withoutImportDelta,report.withImportDelta);
