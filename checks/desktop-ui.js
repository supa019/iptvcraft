window.checkDesktop=async api=>{
 const call=kind=>window.__TAURI_INTERNALS__.invoke('desktop',{op:'shell',action:{kind}});
 const wait=()=>new Promise(r=>setTimeout(r,350));
 const check=(ok,name)=>{if(!ok)throw Error(name)};
 const until=async(fn,name)=>{for(let i=0;i<24;i++){if(await fn())return;await wait()}throw Error(name)};
 if(localStorage.getItem('desktop-test')){
  await until(()=>document.body.innerText.includes('Bienvenue')&&document.body.classList.contains('light-theme'),'Angular restart');
  check((await call('inspect'))[2]===725,'restored bounds');
  window.craftMenu('settings');
  check(document.querySelector('#craft-settings select[name=locale]').value==='fr','locale restart');
  document.title='Desktop passed';await wait();await call('exit');return;
 }
 check(!window.electron?.checkForAppUpdate&&document.querySelector('#craft-settings').textContent.includes('Offline updates only'),'offline only');
 try{await api.writeFile('unselected','test');throw Error('write without dialog')}catch(e){check(e==='dialog','write permission')}
 check(!(await call('inspect'))[0],'minimized startup');
 await call('trayClick');await wait();
 check((await call('inspect'))[0],'tray restore');
 const file=document.querySelector('#edit input[type=file]');
 check(file.files[0].name==='test.m3u'&&!await call('playlist'),'ack');
 check(api.getPathForFile(file.files[0]).endsWith('test.m3u'),'file path');
 file.closest('dialog').close();
 document.title='Ready for second playlist';
 await until(()=>file.files[0]?.name==='second.m3u8','second launch').catch(async e=>{throw Error(e.message+' '+[file.files[0]?.name,file.closest('dialog').open,(await call('playlist'))?.name])});
 check(!await call('playlist'),'second ack');file.closest('dialog').close();
 await api.minimizeWindow();await wait();check((await call('inspect'))[1],'minimize');await call('trayClick');
 await call('hide');await wait();await call('restore');await wait();
 check(await call('checkMenu'),'native menu');
 check(await api.adjustZoomLevel('in')===.5&&await api.adjustZoomLevel('reset')===0,'zoom');
 await api.toggleMaximizeWindow();await wait();check((await api.getWindowState()).isMaximized,'maximize');
 await api.toggleMaximizeWindow();await wait();
 window.dispatchEvent(new KeyboardEvent('keydown',{key:'F11'}));await wait();
 check((await api.getWindowState()).isFullScreen,'fullscreen');await api.toggleFullScreenWindow();
 const d=document.querySelector('#craft-settings'),f=d.querySelector('form');
 window.dispatchEvent(new KeyboardEvent('keydown',{code:'Comma',ctrlKey:true}));
 check(d.open&&f.locale.value==='en','shortcut');
 f.locale.value='fr';f.locale.dispatchEvent(new Event('change',{bubbles:true}));
 await wait();let guarded=false;window.confirm=()=>{guarded=true;return false};
 await api.closeWindow();await wait();check(guarded&&d.open,'guard');
 d.querySelector('[type=button]').click();window.craftMenu('settings');check(f.locale.value==='en','discard');
 f.locale.value='fr';f.theme.value='light';f.tray.checked=true;f.requestSubmit();
 await until(()=>!d.open,'save');
 // Ctrl+comma also opens the settings page, which may already cover the welcome.
 await until(()=>/Bienvenue|Paramètres/.test(document.body.innerText)&&document.body.classList.contains('light-theme'),'Angular French').catch(e=>{throw Error(e.message+' '+[document.body.className,document.visibilityState,document.body.innerText.trim().replace(/\s+/g,' ').slice(0,50)].join('|'))});
 await api.closeWindow();await wait();check(!(await call('inspect'))[0],'close to tray');
 await call('trayClick');await wait();check((await call('inspect'))[0],'tray');
 localStorage.setItem('desktop-test','1');
 check(document.documentElement.lang==='fr'&&d.textContent.includes('Enregistrer')&&document.documentElement.style.colorScheme==='light','save');
 await api.setPlaybackKeepAwake(true);await api.setPlaybackKeepAwake(false);
 document.title='Desktop passed';await wait();await call('exit');
}
