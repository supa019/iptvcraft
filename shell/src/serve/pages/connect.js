
const fields = new URLSearchParams(location.hash.slice(1));
const instance = fields.get('iptvcraft-access') || fields.get('iptvnator-access') || '';
const inviteId = fields.get('invite') || '';
const button = document.getElementById('connect');
const status = document.getElementById('status');
history.replaceState(null, '', location.pathname);
if (/^[A-Za-z0-9_-]{1,200}$/.test(instance) && /^[A-Za-z0-9_-]{43}$/.test(inviteId)) {
    button.hidden = false;
    status.textContent = 'Register this browser with the host computer to open the shared library.';
    button.onclick = async () => {
        button.disabled = true;
        try {
            const response = await fetch('/api/v1/device-pairing/cloudflare', {
                method: 'POST',
                redirect: 'error',
                headers: { 'Content-Type': 'application/json', 'X-IPTVCraft-Instance-Id': instance },
                body: JSON.stringify({ inviteId, name: 'Web browser' }),
            });
            if (response.status === 204) {
                try {
                    const connection = { apiUrl: location.origin + '/api', instanceId: instance };
                    localStorage.setItem('iptvcraft:source-server', JSON.stringify(connection));
                    localStorage.removeItem('iptvcraft:source-server-disabled');
                } catch {
                    status.textContent = 'Allow this site to save browser data, then try connecting again.';
                    button.disabled = false;
                    return;
                }
                location.replace('/');
            } else if (response.headers.get('X-IPTVCraft-Device-Status') === 'revoked') {
                status.textContent = 'This browser was revoked on the host computer.';
            } else {
                status.textContent = 'Open a fresh pairing link from IPTVCraft on the host computer.';
            }
        } catch {
            status.textContent = 'Could not contact the host computer. Try again.';
            button.disabled = false;
        }
    };
}
