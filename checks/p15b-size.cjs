'use strict';
// Only the shell changed since p15-compact.json. integrity.cjs verifies the other groups.
const fs=require('node:fs'),path=require('node:path'),z=require('node:zlib'),assert=require('node:assert/strict');
const before=require('./p15-compact.json'),out=path.join(__dirname,'p15b-size.json');
assert(!fs.existsSync(out),'Preserve the earlier report');
const data=fs.readFileSync('target/measure/iptvcraft-shell.exe'),deflate=z.deflateRawSync(data,{level:9}).length,old=before.groups.shell;
const shell={files:1,bytes:data.length,deflate,zipEntries:Math.min(deflate,data.length)+76+2*Buffer.byteLength('Portable/IPTVCraft.exe')};
assert.equal(old.zipEntries-old.deflate,shell.zipEntries-shell.deflate);
const cases=Object.fromEntries(Object.entries(before.cases).map(([k,v])=>[k,k==='electron'?v:{...v,bytes:v.bytes-old.bytes+shell.bytes,zipEstimate:v.zipEstimate-old.zipEntries+shell.zipEntries}]));
const report={previousShell:old.bytes,shellDelta:shell.bytes-old.bytes,deflateDelta:deflate-old.deflate,shell,cases};
fs.writeFileSync(out,JSON.stringify(report,null,2)+'\n');
console.log(report);
