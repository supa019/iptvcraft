'use strict';
// Picture and sound options of the PC player, measured with the bundled MPV: node checks/tune.cjs. Needs ffmpeg.exe.
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process'),assert=require('node:assert/strict');
// The options as the app gives them to the player.
const tune=v=>Object.fromEntries(cp.execFileSync(path.resolve(__dirname,'../target/debug/iptvcraft-shell.exe'),['--check-tune',JSON.stringify(v)],{encoding:'utf8',windowsHide:true}).trim().split(/\r?\n/).map(l=>[l.slice(0,l.indexOf('=')),l.slice(l.indexOf('=')+1)]));
const mpv=path.resolve(__dirname,'../target/Player fixtures/Runtime/MPV/mpv.exe'),dir=fs.mkdtempSync(path.resolve(__dirname,'../target/Tune test ')),at=n=>path.join(dir,n);
const ff=args=>cp.spawnSync('ffmpeg.exe',['-y','-hide_banner','-nostats',...args],{windowsHide:true,encoding:'utf8',maxBuffer:1e8}),run=(file,args)=>{const r=cp.spawnSync(mpv,['--no-config','--msg-level=all=warn',...args,file],{windowsHide:true,encoding:'utf8',timeout:60000});assert.equal(r.status,0,args.join(' ')+r.stdout+r.stderr);};
const plain=tune({});assert.deepEqual(plain,{'audio-delay':'0',af:'',deinterlace:'no',scale:'lanczos'});
assert.deepEqual(tune({delay:99,speech:'yes',deinterlace:'x;y',sharp:1}),{...plain,'audio-delay':'5'},'Only known values reach the player');
// Sound: a quiet and a loud part, each with rumble (80 Hz) and voice (2600 Hz).
assert.equal(ff(['-f','lavfi','-i','sine=f=80:d=16','-f','lavfi','-i','sine=f=2600:d=16','-filter_complex',"[0][1]amix=2:normalize=0,volume='if(lt(t,8),0.05,3)':eval=frame",'-ac','2','-ar','48000',at('sound.wav')]).status,0);
const level=(file,from,filter='')=>{const r=ff(['-ss',String(from),'-t','4','-i',file,'-af',(filter?filter+',':'')+'volumedetect','-f','null','-']).stderr,v=n=>+new RegExp(n+'_volume: (-?[\\d.]+)').exec(r)[1];return {mean:v('mean'),max:v('max')};};
const render=(name,options)=>{const t=tune(options);run(at('sound.wav'),['--vo=null','--ao=pcm','--ao-pcm-file='+at(name),'--af='+t.af,'--audio-delay='+t['audio-delay']]);const f=at(name),part=s=>({all:level(f,s).mean,peak:level(f,s).max,voice:level(f,s,'highpass=f=1500:p=2').mean,rumble:level(f,s,'lowpass=f=200:p=2').mean});return {quiet:part(3),loud:part(11)};};
const a=render('plain.wav',{}),s=render('speech.wav',{speech:true}),n=render('night.wav',{night:true}),b=render('both.wav',{speech:true,night:true}),gap=x=>x.loud.all-x.quiet.all;
console.log(JSON.stringify({plain:a,speech:s,night:n,both:b}));
assert(s.quiet.voice-a.quiet.voice>4,'Voices are louder');assert(s.quiet.rumble-a.quiet.rumble<-1,'Rumble is lower');
assert(gap(a)-gap(n)>6,'Night mode evens the levels');assert(n.quiet.all>a.quiet.all+3&&n.loud.all<=a.loud.all+.5);
for(const x of [s,n,b])assert(x.loud.peak<=-.3,'No clipping');console.log('Sound options passed');
// Picture: one interlaced second and a small still, written by the player as images.
assert.equal(ff(['-f','lavfi','-i','testsrc2=s=720x576:r=50:d=2,interlace','-c:v','mpeg2video','-flags','+ildct+ilme','-top','1','-b:v','8M',at('inter.ts')]).status,0);
const frames=v=>{const out=at('frames-'+v);fs.mkdirSync(out);run(at('inter.ts'),['--ao=null','--vo=image','--vo-image-outdir='+out,'--deinterlace='+tune({deinterlace:v}).deinterlace]);return fs.readdirSync(out).length;};
const off=frames('off'),on=frames('yes'),auto=frames('auto');console.log('Frames off',off,'on',on,'automatic',auto);assert(on>off*1.8,'Each field becomes a picture');assert(auto>off*1.8,'Automatic sees the interlaced clip');
fs.rmSync(dir,{recursive:true});console.log('Picture and sound checks passed');
