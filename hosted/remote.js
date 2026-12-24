// Limit authorization to same-origin remote calls.
function authorize(value){
 const url=new URL(value,location.href);
 if(url.origin!==location.origin||!url.pathname.startsWith('/api/remote-control/'))return;
 const connection=JSON.parse(localStorage.getItem('iptvcraft:source-server')||'null');
 const token=connection&&localStorage.getItem('iptvcraft:paired-browser:'+connection.instanceId);
 return token?'Bearer '+token:null;
}
const open=XMLHttpRequest.prototype.open;
XMLHttpRequest.prototype.open=function(method,url,...rest){
 open.call(this,method,url,...rest);
 const auth=authorize(url);if(auth)this.setRequestHeader('Authorization',auth);
};
const send=window.fetch.bind(window);
window.fetch=(req,init={})=>{
 const auth=authorize(req.url||req);
 if(auth){
  const headers=new Headers(init.headers||req.headers);headers.set('Authorization',auth);
  init={...init,headers};
 }
 return send(req,init);
};
