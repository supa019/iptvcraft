'use strict';
// Some providers leave posters and ratings out of their full movie list and send them only with the lists of the categories.
// Fill the gaps from there. Used by the desktop backend and the hosted server. Never fails the import.
const none=v=>v==null||v==='';
exports.fill=async(params,list,load,signal,{limit=30000,at=4}={})=>{
 if(params?.action!=='get_vod_streams'||!none(params.category_id)||!Array.isArray(list))return list;
 const gaps=new Map(),byId=new Map();
 for(const x of list)if(x&&none(x.stream_icon)&&!none(x.category_id)){const c=String(x.category_id);gaps.set(c,(gaps.get(c)||0)+1);}
 if([...gaps.values()].reduce((a,b)=>a+b,0)<10)return list;
 for(const x of list)if(x&&(none(x.stream_icon)||none(x.rating)))byId.set(String(x.stream_id),x);
 // Largest gaps first. A provider without these posters is asked a few times only.
 const queue=[...gaps].sort((a,b)=>b[1]-a[1]).map(g=>g[0]),end=Date.now()+limit;let asked=0,found=0,failed=0;
 await Promise.all(Array.from({length:at},async()=>{
  while(queue.length&&Date.now()<end&&failed<3&&(found||asked<8)){
   const id=queue.shift();asked++;
   try{
    const part=await load(id);
    if(Array.isArray(part))for(const y of part){
     const x=y&&byId.get(String(y.stream_id));if(!x)continue;
     if(none(x.stream_icon)&&!none(y.stream_icon)){x.stream_icon=y.stream_icon;found++;}
     if(none(x.rating)&&!none(y.rating))x.rating=y.rating;
    }
   }catch(e){if(signal?.aborted)throw e;failed++;}
  }
 }));
 return list;
};
