const fs=require('fs'),path=require('path'),assert=require('assert/strict'),{execFileSync}=require('child_process');
process.env.IPTVCRAFT_PANELS='1'; // The small panels of the shell, debug builds only.
const work=path.resolve(__dirname,'../target/Embedded fixtures'),app=path.resolve(__dirname,'../..');
const dll=path.join(work,'Runtime/MPV/libmpv-2.dll');
const hash=p=>require('crypto').createHash('sha256').update(fs.readFileSync(p)).digest('hex');
fs.mkdirSync(path.dirname(dll),{recursive:true});
if(!fs.existsSync(dll)){
 const label='IPTVCraft_v0.0.2_conservative_optz',zip=path.join(app,label,label+'_x64.zip');
 assert.equal(hash(zip),'44eddad0a8186c4af647652a4d1e2ae717374242274add7c13d887ffbd53d8a3');
 execFileSync('tar.exe',['-xf',zip,'--strip-components','7','Portable/Runtime/App/resources/app.asar.unpacked/electron-backend/native/libmpv-2.dll'],{cwd:path.dirname(dll)});
}
assert.equal(hash(dll),'4cb5254c4cbbd3c8e47f2f7ce226ff1a52b543baacb6d0a7e80ac8e8a6e5dbf0');
const captions=process.argv.includes('--captions'),profile=(captions?'Captions':'Embedded')+Date.now(),exe=path.join(work,'IPTVCraft.exe');
console.log(profile);
const debug=path.resolve(work,'../debug/iptvcraft-shell.exe');
if(!fs.existsSync(exe)||hash(debug)!==hash(exe))fs.copyFileSync(debug,exe);
fs.writeFileSync(path.join(work,'chapters.txt'),';FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1\nSTART=0\nEND=10\ntitle=A\n[CHAPTER]\nTIMEBASE=1/1\nSTART=10\nEND=40\ntitle=B\n');
const ff=args=>execFileSync('ffmpeg.exe',['-v','error','-y',...args],{cwd:work,windowsHide:true});
if(!captions)ff(['-f','lavfi','-i','testsrc2=d=40:s=320x180:r=25','-f','lavfi','-i','sine=frequency=440:duration=40','-i','chapters.txt','-map_chapters','2','-af','volume=0.05','-c:v','mpeg4','-c:a','aac','clip.mkv']);
const downloads=path.join(work,'Data/Profiles/user-'+profile+'/active/Downloads');
if(captions){
 fs.mkdirSync(downloads,{recursive:true});
 fs.writeFileSync(path.join(downloads,'fixture.srt'),'1\n00:00:01,000 --> 00:00:05,000\nCRAFT CC\n\n');
 ff(['-f','lavfi','-i','color=black:s=640x360:d=30','-f','lavfi','-i','sine=frequency=440:duration=30','-f','lavfi','-i','sine=frequency=660:duration=30','-map','0:v','-map','1:a','-map','2:a','-metadata:s:a:0','language=eng','-metadata:s:a:1','language=fra','-af','volume=0.01','-c:v','mpeg4','-c:a','aac','captions.mkv']);
}
const bytes=fs.readFileSync(path.join(work,captions?'captions.mkv':'clip.mkv'));
let loads=0;
const server=require('http').createServer((req,res)=>{
 const offset=Number(req.headers.range?.match(/bytes=(\d+)/)?.[1]||0);
 if(!offset)loads++;
 if(!captions&&loads===1){res.writeHead(200,{'Content-Type':'video/x-matroska','Connection':'close'});res.write(bytes.subarray(0,bytes.length/14));setTimeout(()=>res.destroy(),1300);return;}
 res.setHeader('Accept-Ranges','bytes');
 if(req.headers.range){res.statusCode=206;res.setHeader('Content-Range','bytes '+offset+'-'+(bytes.length-1)+'/'+bytes.length);}
 res.setHeader('Content-Length',bytes.length-offset);res.end(bytes.subarray(offset));
});
server.listen(0,'127.0.0.1',async()=>{
 try{
 for(let phase=1;phase<=(captions?2:1);phase++){
 const r=await require('util').promisify(require('child_process').execFile)('powershell.exe',['-NoProfile','-ExecutionPolicy','Bypass','-File',path.join(__dirname,'profile-ui.ps1'),exe,profile,captions?'Captions '+phase:process.argv.includes('--scaled')?'Embedded 96':'Embedded','embedded'],{windowsHide:true,timeout:80000,env:{...process.env,...(captions?{IPTVCRAFT_CAPTIONS:String(phase)}:{}),...(process.argv.includes('--scaled')?{IPTVCRAFT_TEST_96:'1'}:{}),IPTVCRAFT_TEST_PORT:String(server.address().port)}});
 console.log(r.stdout.trim());}
 if(captions){
  const pixels=[1,2,3,4,5].map(i=>{
   const rgb=execFileSync('ffmpeg.exe',['-v','error','-i',path.join(downloads,'frame-'+i+'.png'),'-pix_fmt','rgb24','-f','rawvideo','-'],{windowsHide:true});
   let lit=0,red=0;
   for(let j=0;j<rgb.length;j+=3){if(rgb[j]>100)lit++;if(rgb[j]>150&&rgb[j+1]<90)red++;}
   return {lit,red};
  });
  console.log(pixels);
  assert(pixels[0].lit>100&&pixels[1].lit===0&&pixels[2].red>pixels[0].lit&&pixels[3].lit===0&&pixels[4].red>100,'cue timing/style/off/restart');
  return;
 }
 assert(loads>=3);
 const dir=path.join(work,'Data/Profiles/user-'+profile+'/active/Downloads');
 ff(['-xerror','-i',path.join(dir,'frame.png'),'-f','null','-']);
 const files=fs.readdirSync(dir).filter(n=>n.startsWith('Recording-'));assert.equal(files.length,2);for(const name of files){const file=path.join(dir,name);
 ff(['-xerror','-i',file,'-map','0:v','-map','0:a','-f','null','-']);
 console.log('Recording decoded',fs.statSync(file).size);}
 }catch(e){console.error(e.stderr||e.message);process.exitCode=1}
 finally{server.closeAllConnections();server.close()}
});
