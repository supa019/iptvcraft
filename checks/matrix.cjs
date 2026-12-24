'use strict';
const fs=require('node:fs'),cp=require('node:child_process'),assert=require('node:assert/strict');
const suites=['shell.ps1','desktop.ps1','profile','sources','catalog','players','embedded','embedded --scaled','embedded --captions','embedded --captions --scaled','hosted','media','browser-media','recovery','integrity'];
const report='checks/p15-matrix.json';
const results=fs.existsSync(report)?JSON.parse(fs.readFileSync(report)):[]; 
const start=process.argv[2]||suites[0];
assert(suites.includes(start));
for(const suite of suites.slice(suites.indexOf(start))){
 const [name,...args]=suite.split(' '),ps=name.endsWith('.ps1');
 const cmd=ps?'powershell.exe':process.execPath;
 const params=ps?['-NoProfile','-ExecutionPolicy','Bypass','-File','checks/'+name]:['checks/'+name+'.cjs',...args];
 const r=cp.spawnSync(cmd,params,{encoding:'utf8',windowsHide:true,timeout:360000});
 const out=r.stdout||'';
 const evidence=[...new Set(out.match(/(?:Shell test |Desktop-|Migration test |Library test |Source test |Players|Embedded|Captions|Hosted|Media-|Media|Browser-|Recovery-|Test-)[a-zA-Z0-9-]{6,}|(?:Embedded|Captions) (?:96|120|144|168|192)/g))];
 const row={suite,passed:r.status===0,evidence,utc:new Date().toISOString()};
 results.push(row); fs.writeFileSync(report,JSON.stringify(results,null,2)+'\n');
 console.log(suite,row.passed,evidence.join(' '));
 if(!row.passed){console.error((r.stderr||r.error?.message||'').replace(/https?:\S+/gi,'[local]').slice(-720));process.exit(1)}
}
