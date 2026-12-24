'use strict';
// Frames on stdin and stdout: u32 length, u8 kind, u32 id, payload. JSON uses codec.cjs tags.
// Kinds in: 0 config, 1 invoke, 2 send, 3 host answer. Out: 1 result, 2 error, 3 event, 4 host question, 5 ready.
const {encode,decode}=require('./codec.cjs');
const out=process.stdout.write.bind(process.stdout);
process.stdout.write=(...a)=>{const f=a.find(x=>typeof x==='function');if(f)f();return true;};
const link=module.exports={config:null,receive:null};
link.frame=(kind,id,text)=>{
 const body=typeof text==='string'?Buffer.from(text):text,head=Buffer.alloc(9);
 head.writeUInt32LE(body.length+5,0);head[4]=kind;head.writeUInt32LE(id,5);out(head);out(body);
};
let next=0;const waiting=new Map();
link.ask=(method,args)=>new Promise((ok,fail)=>{const id=++next;waiting.set(id,{ok,fail});link.frame(4,id,encode({method,args}));});
link.send=(type,value)=>link.frame(type==='event'?3:4,0,encode(value));
link.ready=()=>link.frame(5,0,'');
let parts=[],size=0;
process.stdin.on('data',chunk=>{
 parts.push(chunk);size+=chunk.length;
 while(size>=4){
  if(parts[0].length<4)parts=[Buffer.concat(parts)];
  const need=parts[0].readUInt32LE(0)+4;
  if(size<need)return;
  const all=parts.length>1?Buffer.concat(parts):parts[0],kind=all[4],id=all.readUInt32LE(5),body=all.subarray(9,need);
  parts=need<all.length?[all.subarray(need)]:[];size=all.length-need;
  if(kind===0){link.config=JSON.parse(body.toString());link.start();}
  else if(kind===3){const w=waiting.get(id);waiting.delete(id);const v=decode(body.toString());v.error?w?.fail(Error(v.error)):w?.ok(v.value);}
  else if(kind===6)link.video?.(JSON.parse(body.toString()));
  else link.receive(kind,id,body);
 }
});
process.stdin.on('end',()=>link.stop?link.stop():process.exit(0));
