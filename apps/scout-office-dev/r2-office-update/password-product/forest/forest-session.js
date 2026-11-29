'use strict';
(() => {
  const channel = typeof BroadcastChannel === 'function' ? new BroadcastChannel('portal-session-events') : null;
  let timer;
  let generation = 0;
  function lock() {
    generation++;
    clearTimeout(timer);
    document.body.hidden = true;
  }
  function erase() {
    lock();
    document.body.replaceChildren();
  }
  function signIn() {
    lock();
    location.replace('/login');
  }
  async function check() {
    const seq = ++generation;
    try {
      const response = await fetch('/session', {cache: 'no-store', credentials: 'same-origin', redirect: 'error'});
      if (!response.ok) throw Error();
      const session = await response.json();
      if (seq !== generation) return;
      if (session.authenticated !== true || !Number.isFinite(session.remainingMs) || session.remainingMs < 1) throw Error();
      clearTimeout(timer);
      timer = setTimeout(signIn, session.remainingMs);
      document.body.hidden = document.hidden;
    } catch {
      if (seq === generation) signIn();
    }
  }
  async function logout() {
    lock();
    try {
      const proof = await fetch('/api/village/session', {credentials:'same-origin', cache:'no-store', redirect:'error'});
      if (proof.status === 401) { signIn(); return; }
      if (!proof.ok) throw Error();
      const {csrf} = await proof.json();
      const response = await fetch('/session/logout', {method: 'POST', credentials: 'same-origin',
        headers: {'Content-Type': 'application/json','X-Scout-CSRF':csrf}, body: '{}', cache: 'no-store', redirect: 'error'});
      if (!response.ok) throw Error();
      channel?.postMessage('closed');
      signIn();
    } catch {
      location.replace('/forest-signout');
    }
  }
  document.getElementById('forest-logout').addEventListener('click', logout);
  channel?.addEventListener('message', event => { if (event.data === 'closed') signIn(); });
  addEventListener('pagehide', erase, {capture: true});
  document.addEventListener('freeze', erase, {capture: true});
  addEventListener('pageshow', event => { if (event.persisted) location.reload(); });
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) { generation++; document.body.hidden = true; } else check();
  });
  check();
})();
