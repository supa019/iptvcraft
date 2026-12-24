const count = Number(localStorage.getItem('shell.launches') || 0) + 1;
localStorage.setItem('shell.launches', String(count));
document.getElementById('status').textContent = 'WebView2 ready. Local storage active.';
document.title = 'IPTVCraft | Portable shell ' + count;
