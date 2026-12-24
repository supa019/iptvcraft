
const invite = location.hash.slice(1);
history.replaceState(null, '', location.pathname);
const validSecret = value => typeof value === 'string' && /^[A-Za-z0-9_-]{43}$/.test(value);
const status = document.getElementById('pairing-help');
const code = document.getElementById('confirmation-code');
const button = document.getElementById('pair-browser');
const freshLink = 'Open a fresh pairing link from IPTVCraft on the host computer.';

async function post(action, data) {
    const response = await fetch('/api/v1/device-pairing/' + action, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(data),
        redirect: 'error',
        cache: 'no-store',
        signal: AbortSignal.timeout(10000),
    });
    if (!response.ok) throw new Error('Pairing request failed');
    return response.json();
}

if (validSecret(invite)) {
    const open = document.getElementById('open-iptvcraft');
    const link = new URL('iptvnator://pair');
    link.searchParams.set('server', location.origin);
    link.searchParams.set('invite', invite);
    open.href = link.href;
    open.hidden = false;
    button.hidden = false;
    status.textContent = 'Pair this browser to open the web player, or open IPTVCraft on Android.';
    button.onclick = async () => {
        if (button.disabled) return;
        button.disabled = true;
        open.hidden = true;
        open.removeAttribute('href');
        status.textContent = 'Requesting pairing…';
        try {
            const { claimId, claimSecret, confirmationCode } = await post('claim', {
                inviteId: invite, name: 'Web browser',
            });
            if (!validSecret(claimId) || !validSecret(claimSecret) || !/^[0-9]{6}$/.test(confirmationCode))
                throw new Error('Invalid claim');
            code.textContent = confirmationCode;
            status.textContent = 'Compare this code with the one on the host computer and approve the browser there.';
            let result;
            do {
                await new Promise(resolve => setTimeout(resolve, 2000));
                result = await post('complete', { claimId, claimSecret });
            } while (result.status === 'pending');
            if (result.status !== 'approved' || !validSecret(result.token) ||
                typeof result.instanceId !== 'string' || !/^[A-Za-z0-9_-]{1,200}$/.test(result.instanceId))
                throw new Error('Invalid device credential');
            code.textContent = '';
            const connection = { apiUrl: location.origin + '/api', instanceId: result.instanceId };
            try {
                localStorage.setItem('iptvcraft:paired-browser:' + connection.instanceId, result.token);
                localStorage.setItem('iptvcraft:source-server', JSON.stringify(connection));
                localStorage.removeItem('iptvcraft:source-server-disabled');
            } catch {
                status.textContent = 'Allow this site to save browser data, then open a fresh pairing link.';
                return;
            }
            location.replace('/');
        } catch {
            code.textContent = '';
            status.textContent = 'Could not finish pairing. ' + freshLink;
        }
    };
}
