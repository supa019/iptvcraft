'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {createHash} = require('node:crypto');
const {execFileSync} = require('node:child_process');
const read = name => fs.readFileSync(path.resolve(__dirname, name));
const hash = b => createHash('sha256').update(b).digest('hex');
assert.equal(process.version,'v24.22.1');
assert.equal(execFileSync(process.execPath,[path.resolve(__dirname,'../toolchain/package/bin/pnpm.cjs'),'--version'],{encoding:'utf8'}).trim(),'10.33.0');
assert.equal(hash(read('../../../iptvnator/pnpm-lock.yaml')),'c419fc12164db9c6401a99c63a6dc25f1b48736fba99d2bcaa748b92ee525e06');
const b = read('../../../IPTVnator-App/resources/app.asar');
assert.equal(hash(b),'d98ad0ae8a46a423416cb5b8464c9de492c284ea73f04035dec8c1ea71072738');
const web = JSON.parse(b.toString('utf8',16,16+b.readUInt32LE(12))).files.web.files;
const base = 8+b.readUInt32LE(4);
function asset(name) {
  const f = name.split('/').reduce((dir,key)=>dir.files[key],{files:web}), start = base+Number(f.offset);
  assert(f.size && start>=base && start+f.size<=b.length);
  return b.subarray(start,start+f.size);
}
const html = asset('index.html').toString();
assert(html.includes('main-3FKE5A56.js'));
const scripts = [...html.matchAll(/src="([^"]+\.js)"/g)];
assert(scripts.length);
for(const [,name] of scripts) asset(name.replace(/^\.\//,''));
console.log('Pinned ASAR web/index.html and',scripts.length,'scripts OK');

module.exports={web,asset,html};
