'use strict';
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const root=path.resolve(__dirname,'../..');
const label='IPTVCraft_v0.0.2_conservative_optz',zip=path.join(root,label,label+'_x64.zip');
const proof=JSON.parse(fs.readFileSync(path.join(__dirname,'baseline.json')));
assert.equal(require('node:crypto').createHash('sha256').update(fs.readFileSync(zip)).digest('hex'),proof.digest);
const b=require('node:child_process').execFileSync('tar.exe',['-xOf',zip,'Portable/Runtime/App/resources/app.asar'],{maxBuffer:100000000,windowsHide:true});
const h=JSON.parse(b.subarray(16,16+b.readUInt32LE(12))),base=8+b.readUInt32LE(4),files={};
function index(tree,p=''){for(const [n,f] of Object.entries(tree)){if(f.files)index(f.files,p+n+'/');else files[p+n]=f}}
index(h.files);
const read=k=>{const f=files[k];assert(f&&!f.unpacked,k);const i=base+Number(f.offset);return b.toString('utf8',i,i+f.size)};

function bytes(k){
 const f=files[k];assert(f&&!f.unpacked,k);const i=base+Number(f.offset);
 const data=b.subarray(i,i+f.size);assert.equal(data.length,f.size);return data;
}
module.exports={files,bytes,read,zip};
