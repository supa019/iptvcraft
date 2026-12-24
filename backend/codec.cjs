'use strict';
// JSON plus the structured-clone values the desktop contract uses. Mirrored in shell/electron.js.
const T='\u0001craft';
function pack(k,v){
 const raw=this[k];
 if(raw===undefined)return Array.isArray(this)?{[T]:'u'}:undefined;
 if(raw instanceof Date)return {[T]:'d',v:raw.getTime()};
 if(raw instanceof Map)return {[T]:'m',v:[...raw]};
 if(raw instanceof Set)return {[T]:'s',v:[...raw]};
 if(raw instanceof Error)return {[T]:'e',v:{name:raw.name,message:raw.message}};
 if(ArrayBuffer.isView(raw)||raw instanceof ArrayBuffer){const b=raw instanceof ArrayBuffer?Buffer.from(raw):Buffer.from(raw.buffer,raw.byteOffset,raw.byteLength);return {[T]:'b',v:b.toString('base64')};}
 if(typeof raw==='bigint')return Number(raw);
 return v;
}
function open(k,v){
 if(!v||typeof v!=='object'||!(T in v))return v;
 switch(v[T]){
  case 'u':return undefined;case 'd':return new Date(v.v);case 'm':return new Map(v.v);case 's':return new Set(v.v);
  case 'e':return Object.assign(Error(v.v.message),{name:v.v.name});case 'b':return new Uint8Array(Buffer.from(v.v,'base64'));
 }
 return v;
}
exports.encode=v=>JSON.stringify(v===undefined?{[T]:'u'}:v,pack)??'null';
exports.decode=t=>{
 // Undefined array members survive as holes in a reviver, so restore them explicitly.
 const v=t.includes(T)||t.includes('\\u0001craft')?JSON.parse(t,open):JSON.parse(t);
 if(Array.isArray(v))for(let i=0;i<v.length;i++)if(!(i in v))v[i]=undefined;
 return v;
};
