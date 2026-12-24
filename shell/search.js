// The search window of the debug panels.
export function installSearch(library){
 const dialog=document.createElement('dialog');
 dialog.setAttribute('aria-label','Portable library');
 dialog.innerHTML='<form method="dialog"><button>Close</button></form><h2>Portable library</h2><form id="find"><input aria-label="Search titles" maxlength="256" required><button>Search</button></form><form id="unlock"><input aria-label="Parental PIN" type="password" pattern="[0-9]{4,8}" required><button>Unlock</button></form><p role="status"></p><ol></ol>';
 document.body.append(dialog);
 const output=dialog.querySelector('ol'),status=dialog.querySelector('p');
 let generation=0,timeout;
 function relock(){
  clearTimeout(timeout);
  generation++;
  output.replaceChildren();
  status.textContent='';
  dialog.querySelector('#unlock').reset();
  library.lock().catch(()=>{status.textContent='Close the application to lock this session';});
 }
 dialog.onclose=relock;
 document.addEventListener('keydown',e=>{
  if(e.ctrlKey&&e.shiftKey&&e.code==='KeyF'){e.preventDefault();dialog.showModal();dialog.querySelector('input').focus();}
 });
 dialog.querySelector('#find').onsubmit=async e=>{
  e.preventDefault();
  const seq=++generation;
  output.replaceChildren();
  try{
   const items=await library.dbGlobalSearch(e.target.elements[0].value);
   if(seq!==generation)return;
   status.textContent=items.length+' results';
   for(const item of items){
    const li=document.createElement('li');li.textContent=item.title;output.append(li);
   }
  }catch{status.textContent='Search unavailable';}
 };
 dialog.querySelector('#unlock').onsubmit=async e=>{
  e.preventDefault();
  const pin=e.target.elements[0].value;
  e.target.reset();
  output.replaceChildren();
  const seq=++generation;
  try{await library.unlock(pin);if(!dialog.open||seq!==generation){relock();return;}clearTimeout(timeout);timeout=setTimeout(relock,300000);status.textContent='Unlocked for five minutes';}
  catch{status.textContent='Locked';}
 };
}
