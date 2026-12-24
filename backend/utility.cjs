'use strict';
const {EventEmitter}=require('node:events'),port=new EventEmitter();
port.postMessage=m=>{if(process.connected)process.send(m);};
process.on('message',data=>port.emit('message',{data,ports:[]}));
process.on('disconnect',()=>process.exit(0));
process.parentPort=port;
const [file,...args]=process.argv.splice(2);process.argv.push(...args);
// host.cjs serves the standalone service over stdin. The desktop backend controls this one directly.
const host=require('node:path').resolve(file,'../../host.cjs');
require.cache[host]={id:host,filename:host,loaded:true,exports:{mount(){}}};
require(file);
