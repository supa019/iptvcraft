'use strict';
const fs=require('node:fs'),z=require('node:zlib'),path=require('node:path');
const before=require('./p13-final-size.json').after;
const measure=file=>{
 const b=fs.readFileSync(file);
 return {bytes:b.length,deflate:z.deflateRawSync(b,{level:9}).length};
};
const after=measure('target/measure/iptvcraft-shell.exe');
const dir=path.resolve('target/Hosted fixtures/Runtime/Hosted');
const optional={},total={bytes:0,deflate:0};
for(const name of fs.readdirSync(dir,{recursive:true})){
 const file=path.join(dir,name);
 if(!fs.statSync(file).isFile())continue;
 const key=name.split(path.sep)[0];
 const sizes=measure(file);
 const group=optional[key]??={bytes:0,deflate:0};
 for(const k of Object.keys(total)){group[k]+=sizes[k];total[k]+=sizes[k];}
}
const report={before,after,additionalBytes:after.bytes-before.bytes,optional,total,standaloneShellWithHosting:after.bytes+total.bytes};
const conversion={bytes:0,deflate:0};
for(const k of ['ffmpeg.exe','ffprobe.exe','LICENSE','README.txt']){
 const size=measure(path.join(dir,'../FFmpeg',k));
 conversion.bytes+=size.bytes;conversion.deflate+=size.deflate;
}
report.optionalConversion=conversion;
report.shellHostingAndConversion=report.standaloneShellWithHosting+conversion.bytes;
fs.writeFileSync('checks/p14-final-size.json',JSON.stringify(report,null,2)+'\n');console.log(report);
