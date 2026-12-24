
const approvalPath = '/approve-device';
const fromLink = /^[/]approve-device[/]([A-Za-z0-9_-]{43})$/.exec(location.pathname)?.[1];
const saved = location.pathname === approvalPath ? history.state?.claimId : undefined;
const claimId = fromLink ?? (typeof saved === 'string' && /^[A-Za-z0-9_-]{43}$/.test(saved) ? saved : undefined);
// Keep only the public request identifier in this HTTPS tab's entry while approval is pending.
history.replaceState(claimId && location.protocol === 'https:' ? { claimId } : null, '', approvalPath);
const status = document.getElementById('status');
const signIn = document.getElementById('sign-in');
const password = document.getElementById('owner-password');
const request = document.getElementById('request');
const approve = document.getElementById('approve');
const signInButton = signIn.querySelector('button');
const expired = 'This request has expired or was already approved. Check your TV or start pairing again.';
const unavailable = 'Could not reach IPTVCraft. Check the server and try again.';
const useApp = 'Open IPTVCraft on a paired phone with approval permission and select Scan TV QR.';

const post = (action, data) => fetch('/api/v1/device-pairing/' + action, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    credentials: 'same-origin',
    redirect: 'error',
    cache: 'no-store',
    body: JSON.stringify(data),
    signal: AbortSignal.timeout(10000),
});

function requireSignIn() {
    request.hidden = true;
    signIn.hidden = false;
    status.textContent = 'Sign in with the password you set in Server settings on your computer.';
    password.focus();
}

async function readRequest() {
    const response = await post('browser-request', { claimId });
    if (response.status === 401) {
        requireSignIn();
        return;
    }
    if (response.status === 404) {
        history.replaceState(null, '', approvalPath);
        status.textContent = expired;
        return;
    }
    if (response.status === 409) {
        signIn.hidden = true;
        request.hidden = true;
        status.textContent = 'Set a phone approval password in Server settings to approve in the browser. ' + useApp;
        return;
    }
    if (!response.ok) throw new Error('Pairing request unavailable');
    const details = await response.json();
    if (typeof details.name !== 'string' ||
        typeof details.confirmationCode !== 'string' ||
        !/^[0-9]{6}$/.test(details.confirmationCode)) {
        throw new Error('Invalid pairing request');
    }
    document.getElementById('device-name').textContent = details.name;
    document.getElementById('confirmation-code').textContent = details.confirmationCode;
    signIn.hidden = true;
    status.textContent = '';
    request.hidden = false;
    approve.focus();
}

signIn.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (signInButton.disabled) return;
    signInButton.disabled = true;
    const attempt = password.value;
    password.value = '';
    try {
        const response = await post('browser-session', { password: attempt });
        if (response.status === 401) {
            status.textContent = 'Check the phone approval password on your computer and try again.';
            password.focus();
        } else if (response.status === 429) {
            status.textContent = 'Too many attempts. Wait a minute and try again.';
        } else if (response.ok) {
            signIn.hidden = true;
            await readRequest();
        } else {
            throw new Error('Sign-in unavailable');
        }
    } catch {
        status.textContent = unavailable;
    } finally {
        signInButton.disabled = false;
    }
});

approve.addEventListener('click', async () => {
    if (approve.disabled) return;
    approve.disabled = true;
    try {
        const response = await post('browser-approve', { claimId });
        if (response.status === 401) {
            await readRequest();
        } else if (response.status === 404) {
            history.replaceState(null, '', approvalPath);
            request.hidden = true;
            status.textContent = expired;
        } else if (response.ok) {
            history.replaceState(null, '', approvalPath);
            request.hidden = true;
            status.textContent = 'TV approved. Your library will open on the TV.';
        } else {
            throw new Error('Approval unavailable');
        }
    } catch {
        status.textContent = unavailable;
    } finally {
        approve.disabled = false;
    }
});

if (!claimId) {
    status.textContent = 'Scan the QR code shown on your TV to open its pairing request.';
} else if (location.protocol !== 'https:') {
    status.textContent = 'Browser approval requires HTTPS. ' + useApp + ' You can also approve on the PC.';
} else {
    readRequest().catch(() => { status.textContent = unavailable; });
}
