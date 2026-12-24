'use strict';
// Build the installer from a finished package. Load env.ps1 first. node release/setup.cjs v0.0.1
const fs=require('node:fs'),path=require('node:path'),crypto=require('node:crypto'),cp=require('node:child_process'),assert=require('node:assert/strict');
const label=process.argv[2];assert.match(label||'',/^v\d+\.\d+\.\d+(_rc\d+)?$/);
process.chdir(path.join(__dirname,'..'));
const rel=path.resolve('..','IPTVCraft_'+label),zip=path.join(rel,`IPTVCraft_${label}_x64.zip`),file=`IPTVCraft_${label}_x64_setup.exe`,out=path.join(rel,file),sums=path.join(rel,'SHA256SUMS.txt');
assert(!fs.existsSync(out),'This installer exists');
const sha=f=>crypto.createHash('sha256').update(fs.readFileSync(f)).digest('hex');
assert(fs.readFileSync(sums,'utf8').includes(sha(zip)+'  '+path.basename(zip)),'The package does not match its checksum');
const stage=fs.mkdtempSync(path.resolve('target')+'/Setup-'),root=path.join(stage,'Portable'),payload=path.join(stage,'payload.bin');
const env={...process.env,IPTVCRAFT_VERSION:/^v([\d.]+)/.exec(label)[1],IPTVCRAFT_PAYLOAD:payload,CARGO_ENCODED_RUSTFLAGS:['-Ctarget-feature=+crt-static',`--remap-path-prefix=${path.resolve('toolchain/home/registry/src')}=crates`,`--remap-path-prefix=${path.resolve('.')}=iptvcraft`].join('\x1f')};
const exe='target/release/iptvcraft-setup.exe',build=feature=>cp.execFileSync('cargo.exe',['build','--frozen','--release','-q','--manifest-path','installer/Cargo.toml',...(feature?['--features',feature]:[])],{stdio:'inherit',env});
try{
 cp.execFileSync('C:/Windows/System32/tar.exe',['-xf',zip,'-C',stage]);
 build();fs.copyFileSync(exe,path.join(root,'Uninstall.exe'));
 build('pack');console.log(cp.execFileSync(exe,[root,payload],{encoding:'utf8'}).trim());
 build('payload');
 const all=fs.readFileSync(exe).toString('latin1');assert(!/[A-Z]:\\(Codex|Users)\\/.test(all),'Local path left in the installer');
 fs.copyFileSync(exe,out);
}finally{fs.rmSync(stage,{recursive:true});}
fs.writeFileSync(sums,fs.readFileSync(sums,"utf8").split("\n").filter(l=>l&&!l.endsWith(file)).join("\n")+"\n"+sha(out)+'  '+file+'\n');
console.log(file,fs.statSync(out).size,'bytes',sha(out));
