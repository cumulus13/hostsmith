(() => {
  'use strict';

  const app = document.getElementById('app');
  const S = { user: null, revision: null, status: null };

  // ------------------------------------------------------------ helpers --
  function h(tag, attrs, ...kids) {
    const el = document.createElement(tag);
    let pendingValue;
    for (const [k, v] of Object.entries(attrs || {})) {
      if (v === null || v === undefined || v === false) continue;
      if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
      else if (k === 'class') el.className = v;
      else if (k === 'value') pendingValue = v;
      else if (k === 'checked' || k === 'disabled' || k === 'selected') el[k] = true;
      else el.setAttribute(k, v === true ? '' : v);
    }
    for (const kid of kids.flat(Infinity)) {
      if (kid === null || kid === undefined || kid === false) continue;
      el.append(kid.nodeType ? kid : document.createTextNode(String(kid)));
    }
    if (pendingValue !== undefined) el.value = pendingValue;
    return el;
  }

  function toast(msg, isError) {
    const t = h('div', { class: 'toast' + (isError ? ' error' : '') }, msg);
    document.getElementById('toasts').append(t);
    setTimeout(() => t.remove(), isError ? 7000 : 3500);
  }

  async function api(method, path, body, headers) {
    const opts = {
      method,
      credentials: 'same-origin',
      headers: Object.assign({ 'X-Requested-With': 'hostsmith' }, headers || {}),
    };
    if (body !== undefined) {
      opts.headers['Content-Type'] = 'application/json';
      opts.body = JSON.stringify(body);
    }
    const res = await fetch('/api/v1' + path, opts);
    if (res.status === 401 && path !== '/auth/login') {
      S.user = null;
      renderLogin();
      throw new Error('Please sign in again');
    }
    if (!res.ok) {
      let msg = res.statusText;
      try { msg = (await res.json()).error || msg; } catch (_) { /* not json */ }
      const err = new Error(msg);
      err.status = res.status;
      throw err;
    }
    if (res.status === 204) return null;
    return (res.headers.get('content-type') || '').includes('json') ? res.json() : res.text();
  }

  const mutate = (method, path, body) =>
    api(method, path, body, S.revision ? { 'If-Match': S.revision } : {});

  async function guard(fn) {
    try { return await fn(); } catch (e) { toast(e.message, true); return undefined; }
  }

  const canEdit = () => S.user && (S.user.role === 'editor' || S.user.role === 'admin');
  const isAdmin = () => S.user && S.user.role === 'admin';
  const fmtTime = (s) => (s ? new Date(s).toLocaleString() : '-');
  const fmtSize = (n) => (n < 1024 ? n + ' B' : (n / 1024).toFixed(1) + ' KiB');

  // -------------------------------------------------------------- theme --
  function applyTheme(t) {
    document.documentElement.dataset.theme = t;
    try { localStorage.setItem('hostsmith-theme', t); } catch (_) { /* ignore */ }
  }
  (function initTheme() {
    let t = null;
    try { t = localStorage.getItem('hostsmith-theme'); } catch (_) { /* ignore */ }
    if (!t) t = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
    document.documentElement.dataset.theme = t;
  })();
  const toggleTheme = () =>
    applyTheme(document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark');

  // -------------------------------------------------------------- modal --
  function modal(title, body, actions, wide) {
    const close = () => overlay.remove();
    const overlay = h('div', { class: 'overlay', onmousedown: (e) => { if (e.target === overlay) close(); } },
      h('div', { class: 'modal' + (wide ? ' wide' : ''), role: 'dialog', 'aria-modal': 'true' },
        h('h2', {}, title), body,
        h('div', { class: 'modal-actions' }, (actions || []).map((a) =>
          h('button', { class: a.primary ? 'primary' : '', onclick: () => a.run(close) }, a.label)))));
    document.body.append(overlay);
    const first = overlay.querySelector('input, textarea, select');
    if (first) first.focus();
    return close;
  }

  // ------------------------------------------------------------- shell ---
  const ROUTES = ['entries', 'raw', 'history', 'users', 'account'];
  const currentRoute = () => {
    const r = location.hash.replace(/^#\/?/, '') || 'entries';
    return ROUTES.includes(r) ? r : 'entries';
  };

  function shell(main) {
    const route = currentRoute();
    const link = (r, label) => h('a', { href: '#/' + r, class: r === route ? 'active' : '' }, label);
    app.replaceChildren(
      h('header', { class: 'topbar' },
        h('div', { class: 'brand' }, h('img', { src: '/favicon.svg', alt: '' }), 'Hostsmith'),
        h('nav', { class: 'nav' },
          link('entries', 'Entries'), link('raw', 'Raw file'), link('history', 'History'),
          isAdmin() && link('users', 'Users'), link('account', 'Account')),
        h('div', { class: 'spacer' }),
        h('button', { class: 'icon-btn', title: 'Toggle dark / light', onclick: toggleTheme }, '◐'),
        h('span', { class: 'muted hide-sm' }, S.user.username, ' ', h('span', { class: 'badge ' + S.user.role }, S.user.role)),
        h('button', { class: 'small', onclick: logout }, 'Sign out')),
      h('main', { class: 'container' }, main));
  }

  async function logout() {
    await guard(() => api('POST', '/auth/logout'));
    S.user = null;
    renderLogin();
  }

  // ------------------------------------------------------------- login ---
  function renderLogin(message) {
    const user = h('input', { type: 'text', autocomplete: 'username', autofocus: true, required: true });
    const pass = h('input', { type: 'password', autocomplete: 'current-password', required: true });
    const err = h('div', { class: 'banner error hidden' });
    const form = h('form', {
      onsubmit: async (e) => {
        e.preventDefault();
        err.classList.add('hidden');
        try {
          const r = await api('POST', '/auth/login', { username: user.value, password: pass.value });
          S.user = r.user;
          route();
        } catch (ex) {
          err.textContent = ex.message;
          err.classList.remove('hidden');
        }
      },
    },
      err,
      h('label', {}, 'Username'), user,
      h('label', {}, 'Password'), pass,
      h('button', { class: 'primary', type: 'submit' }, 'Sign in'));
    app.replaceChildren(h('div', { class: 'login-wrap' },
      h('div', { class: 'card login-card' },
        h('div', { class: 'brand' }, h('img', { src: '/favicon.svg', alt: '' }), 'Hostsmith'),
        message && h('div', { class: 'banner' }, message), form)));
  }

  // ----------------------------------------------------------- entries ---
  async function viewEntries() {
    const main = h('div', {});
    shell(main);
    const view = { entries: [], q: '', en: 'all' };
    const tbody = h('tbody', {});
    const banners = h('div', {});

    async function load() {
      const [data, status] = await Promise.all([api('GET', '/entries'), api('GET', '/status')]);
      S.revision = data.revision;
      S.status = status;
      view.entries = data.entries;
      banners.replaceChildren(
        !status.writable && h('div', { class: 'banner warn' },
          'The hosts file is read-only for the server process. Run Hostsmith as Administrator/root to enable editing.'),
        data.conflicts.length > 0 && h('div', { class: 'banner warn' },
          'Hostnames defined more than once: ',
          data.conflicts.map((c) => h('span', { class: 'chip' }, c.hostname + ' (lines ' + c.lines.join(', ') + ')'))));
      renderRows();
    }

    function renderRows() {
      const q = view.q.trim().toLowerCase();
      const rows = view.entries.filter((e) => {
        if (view.en === 'on' && !e.enabled) return false;
        if (view.en === 'off' && e.enabled) return false;
        if (!q) return true;
        return e.ip.toLowerCase().includes(q) || e.hostnames.some((x) => x.toLowerCase().includes(q)) ||
          (e.comment || '').toLowerCase().includes(q);
      });
      if (!rows.length) {
        tbody.replaceChildren(h('tr', {}, h('td', { colspan: 6, class: 'empty' }, 'No entries match.')));
        return;
      }
      tbody.replaceChildren(...rows.map((e) => h('tr', { class: e.enabled ? '' : 'disabled' },
        h('td', {}, h('label', { class: 'switch', title: e.enabled ? 'Disable' : 'Enable' },
          h('input', {
            type: 'checkbox', checked: e.enabled, disabled: !canEdit(),
            onchange: (ev) => guard(async () => {
              const r = await mutate('PUT', '/entries/' + e.line + '/enabled', { enabled: ev.target.checked });
              S.revision = r.revision;
              await load();
            }).then(() => guard(load)),
          }), h('span', {}))),
        h('td', { class: 'mono' }, e.ip),
        h('td', {}, e.hostnames.map((n) => h('span', { class: 'chip' }, n))),
        h('td', { class: 'muted' }, e.comment || ''),
        h('td', { class: 'muted mono' }, e.line),
        h('td', { class: 'actions' },
          canEdit() && h('button', { class: 'small', onclick: () => entryModal(e) }, 'Edit'), ' ',
          canEdit() && h('button', { class: 'small danger', onclick: () => remove(e) }, 'Delete')))));
    }

    async function remove(e) {
      if (!confirm('Delete ' + e.hostnames.join(', ') + ' (' + e.ip + ')?')) return;
      await guard(async () => { const r = await mutate('DELETE', '/entries/' + e.line); S.revision = r.revision; toast('Entry deleted'); });
      load();
    }

    function entryModal(existing) {
      const ip = h('input', { type: 'text', value: existing ? existing.ip : '', placeholder: '127.0.0.1', autocomplete: 'off' });
      const names = h('input', { type: 'text', value: existing ? existing.hostnames.join(' ') : '', placeholder: 'example.test www.example.test', autocomplete: 'off' });
      const comment = h('input', { type: 'text', value: existing ? existing.comment || '' : '', autocomplete: 'off' });
      const enabled = h('input', { type: 'checkbox', checked: existing ? existing.enabled : true });
      modal(existing ? 'Edit entry' : 'Add entry',
        h('div', {},
          h('label', {}, 'IP address'), ip,
          h('label', {}, 'Hostnames (space or comma separated)'), names,
          h('label', {}, 'Comment (optional)'), comment,
          h('label', {}, enabled, ' Enabled')),
        [
          { label: 'Cancel', run: (close) => close() },
          {
            label: existing ? 'Save' : 'Add', primary: true,
            run: async (close) => {
              const body = {
                ip: ip.value.trim(),
                hostnames: names.value.split(/[\s,]+/).filter(Boolean),
                comment: comment.value.trim() || null,
                enabled: enabled.checked,
              };
              const ok = await guard(async () => {
                const r = existing ? await mutate('PUT', '/entries/' + existing.line, body) : await mutate('POST', '/entries', body);
                S.revision = r.revision;
                return true;
              });
              if (ok) { close(); toast(existing ? 'Entry updated' : 'Entry added'); }
              load();
            },
          },
        ]);
    }

    function importModal() {
      const text = h('textarea', { placeholder: 'Paste hosts file content here' });
      const file = h('input', { type: 'file', accept: '.txt,text/plain,*/*' });
      file.addEventListener('change', async () => { if (file.files[0]) text.value = await file.files[0].text(); });
      const mode = h('select', { value: 'merge' },
        h('option', { value: 'merge' }, 'Merge - add entries that do not exist yet'),
        h('option', { value: 'replace' }, 'Replace - overwrite the whole file'));
      modal('Import', h('div', {}, h('label', {}, 'File'), file, h('label', {}, 'Content'), text, h('label', {}, 'Mode'), mode), [
        { label: 'Cancel', run: (c) => c() },
        {
          label: 'Import', primary: true,
          run: async (close) => {
            if (mode.value === 'replace' && !confirm('Replace the entire hosts file? A history snapshot is kept.')) return;
            const r = await guard(() => mutate('POST', '/import', { content: text.value, mode: mode.value }));
            if (r) { S.revision = r.revision; close(); toast(mode.value === 'merge' ? r.added + ' entries added' : 'File replaced'); load(); }
          },
        },
      ], true);
    }

    const search = h('input', { type: 'search', placeholder: 'Search IP, hostname or comment...', class: 'grow', oninput: (e) => { view.q = e.target.value; renderRows(); } });
    const filter = h('select', { onchange: (e) => { view.en = e.target.value; renderRows(); } },
      h('option', { value: 'all' }, 'All'), h('option', { value: 'on' }, 'Enabled'), h('option', { value: 'off' }, 'Disabled'));
    main.append(
      h('h2', {}, 'Hosts entries'),
      banners,
      h('div', { class: 'toolbar' }, search, filter,
        canEdit() && h('button', { class: 'primary', onclick: () => entryModal(null) }, '+ Add entry'),
        canEdit() && h('button', { onclick: importModal }, 'Import'),
        h('a', { href: '/api/v1/export', download: 'hosts' }, h('button', {}, 'Export')),
        canEdit() && h('button', {
          title: 'Flush the operating system DNS cache',
          onclick: async () => { const r = await guard(() => api('POST', '/flush-dns')); if (r) toast(r.message, !r.ok); },
        }, 'Flush DNS')),
      h('div', { class: 'card table-wrap' },
        h('table', {}, h('thead', {}, h('tr', {}, ['On', 'IP', 'Hostnames', 'Comment', 'Line', ''].map((t) => h('th', {}, t)))), tbody)),
      h('p', { class: 'muted' }, 'Commented-out entries (# 127.0.0.1 host) are shown as disabled. Changes are written to ',
        h('code', {}, (S.status && S.status.hosts_path) || 'the hosts file'), ' and recorded in History.'));
    await guard(load);
  }

  // --------------------------------------------------------------- raw ---
  async function viewRaw() {
    const main = h('div', {});
    shell(main);
    const area = h('textarea', { spellcheck: 'false', disabled: !canEdit() });
    const info = h('span', { class: 'muted' });
    async function load() {
      const r = await api('GET', '/raw');
      S.revision = r.revision;
      area.value = r.content;
      info.textContent = 'revision ' + r.revision;
    }
    main.append(
      h('h2', {}, 'Raw hosts file'),
      h('div', { class: 'toolbar' },
        canEdit() && h('button', {
          class: 'primary',
          onclick: async () => {
            const r = await guard(() => mutate('PUT', '/raw', { content: area.value }));
            if (r) { S.revision = r.revision; toast(r.history_id ? 'Saved' : 'No changes'); }
          },
        }, 'Save'),
        h('button', { onclick: () => guard(load) }, 'Reload'), info),
      h('div', { class: 'card' }, area));
    await guard(load);
  }

  // ----------------------------------------------------------- history ---
  function renderDiff(text) {
    if (!text.trim()) return h('p', { class: 'muted' }, 'No differences.');
    return h('pre', { class: 'diff' }, text.split('\n').map((l) => {
      let cls = '';
      if (l.startsWith('+++') || l.startsWith('---')) cls = 'hunk';
      else if (l.startsWith('@@')) cls = 'hunk';
      else if (l.startsWith('+')) cls = 'add';
      else if (l.startsWith('-')) cls = 'del';
      return h('span', { class: cls }, l || ' ');
    }));
  }

  async function viewHistory() {
    const main = h('div', {});
    shell(main);
    const tbody = h('tbody', {});
    const more = h('button', { class: 'hidden' }, 'Load more');
    let offset = 0;
    const PAGE = 50;

    async function diffModal(item) {
      const holder = h('div', {});
      const against = h('select', {},
        h('option', { value: 'previous' }, 'Compared with the previous snapshot'),
        h('option', { value: 'current' }, 'Compared with the current file'));
      const show = async () => {
        const d = await guard(() => api('GET', '/history/' + item.id + '/diff?against=' + against.value));
        if (d) holder.replaceChildren(h('p', { class: 'muted' }, d.from + ' → ' + d.to), renderDiff(d.diff));
      };
      against.addEventListener('change', show);
      modal('Snapshot #' + item.id + ' - ' + item.summary, h('div', {}, against, h('div', { class: 'toolbar' }), holder),
        [{ label: 'Close', run: (c) => c() }], true);
      show();
    }

    async function viewContent(item) {
      const d = await guard(() => api('GET', '/history/' + item.id));
      if (d) modal('Snapshot #' + item.id, h('pre', { class: 'diff' }, d.content), [{ label: 'Close', run: (c) => c() }], true);
    }

    async function restore(item) {
      if (!confirm('Restore the hosts file to snapshot #' + item.id + '?')) return;
      const r = await guard(() => api('POST', '/history/' + item.id + '/restore'));
      if (r) { S.revision = r.revision; toast('Snapshot restored'); reload(); }
    }

    function addRows(items) {
      for (const it of items) {
        tbody.append(h('tr', {},
          h('td', { class: 'mono' }, '#' + it.id), h('td', {}, fmtTime(it.created_at)), h('td', {}, it.actor),
          h('td', {}, h('span', { class: 'badge' }, it.action)), h('td', {}, it.summary),
          h('td', { class: 'muted hide-sm' }, fmtSize(it.size)),
          h('td', { class: 'actions' },
            h('button', { class: 'small', onclick: () => diffModal(it) }, 'Diff'), ' ',
            h('button', { class: 'small', onclick: () => viewContent(it) }, 'View'), ' ',
            canEdit() && h('button', { class: 'small', onclick: () => restore(it) }, 'Restore'))));
      }
    }

    async function loadPage() {
      const items = await api('GET', '/history?limit=' + PAGE + '&offset=' + offset);
      addRows(items);
      offset += items.length;
      more.classList.toggle('hidden', items.length < PAGE);
    }
    async function reload() { tbody.replaceChildren(); offset = 0; await guard(loadPage); }

    more.addEventListener('click', () => guard(loadPage));
    main.append(
      h('h2', {}, 'History'),
      h('p', { class: 'muted' }, 'Every change is stored as a snapshot. Changes made outside Hostsmith are detected and recorded as well.'),
      h('div', { class: 'card table-wrap' },
        h('table', {}, h('thead', {}, h('tr', {}, ['ID', 'When', 'Who', 'Action', 'Summary', 'Size', ''].map((t) => h('th', {}, t)))), tbody)),
      more);
    await reload();
  }

  // ------------------------------------------------------------- users ---
  async function viewUsers() {
    if (!isAdmin()) { location.hash = '#/entries'; return; }
    const main = h('div', {});
    shell(main);
    const tbody = h('tbody', {});

    async function load() {
      const users = await api('GET', '/users');
      tbody.replaceChildren(...users.map((u) => h('tr', {},
        h('td', {}, u.username),
        h('td', {}, h('select', {
          value: u.role,
          onchange: async (e) => { await guard(() => api('PATCH', '/users/' + u.id, { role: e.target.value })); load(); },
        }, ['viewer', 'editor', 'admin'].map((r) => h('option', { value: r }, r)))),
        h('td', { class: 'muted' }, fmtTime(u.created_at)),
        h('td', { class: 'actions' },
          h('button', { class: 'small', onclick: () => setPassword(u) }, 'Set password'), ' ',
          u.id !== S.user.id && h('button', {
            class: 'small danger',
            onclick: async () => {
              if (!confirm('Delete user ' + u.username + '?')) return;
              await guard(() => api('DELETE', '/users/' + u.id));
              load();
            },
          }, 'Delete')))));
    }

    function setPassword(u) {
      const pw = h('input', { type: 'password', autocomplete: 'new-password' });
      modal('Set password for ' + u.username, h('div', {}, h('label', {}, 'New password (min. 8 characters)'), pw), [
        { label: 'Cancel', run: (c) => c() },
        { label: 'Save', primary: true, run: async (close) => { const r = await guard(() => api('PATCH', '/users/' + u.id, { password: pw.value })); if (r) { close(); toast('Password updated'); } } },
      ]);
    }

    const name = h('input', { type: 'text', autocomplete: 'off' });
    const pass = h('input', { type: 'password', autocomplete: 'new-password' });
    const role = h('select', { value: 'editor' }, ['viewer', 'editor', 'admin'].map((r) => h('option', { value: r }, r)));
    main.append(
      h('h2', {}, 'Users'),
      h('div', { class: 'card table-wrap' }, h('table', {}, h('thead', {}, h('tr', {}, ['Username', 'Role', 'Created', ''].map((t) => h('th', {}, t)))), tbody)),
      h('div', { class: 'card' }, h('h3', {}, 'Add user'),
        h('div', { class: 'row' }, h('div', {}, h('label', {}, 'Username'), name), h('div', {}, h('label', {}, 'Password'), pass), h('div', {}, h('label', {}, 'Role'), role)),
        h('div', { class: 'modal-actions' }, h('button', {
          class: 'primary',
          onclick: async () => {
            const r = await guard(() => api('POST', '/users', { username: name.value, password: pass.value, role: role.value }));
            if (r) { name.value = ''; pass.value = ''; toast('User created'); load(); }
          },
        }, 'Create user'))),
      h('p', { class: 'muted' }, 'viewer: read-only • editor: can change hosts entries • admin: also manages users.'));
    await guard(load);
  }

  // ----------------------------------------------------------- account ---
  async function viewAccount() {
    const main = h('div', {});
    shell(main);
    const tbody = h('tbody', {});
    const cur = h('input', { type: 'password', autocomplete: 'current-password' });
    const next = h('input', { type: 'password', autocomplete: 'new-password' });
    const tname = h('input', { type: 'text', placeholder: 'e.g. laptop-cli', autocomplete: 'off' });
    const days = h('input', { type: 'text', placeholder: 'never', autocomplete: 'off' });

    async function load() {
      const tokens = await api('GET', '/tokens');
      tbody.replaceChildren(...tokens.map((t) => h('tr', {},
        h('td', {}, t.name), h('td', {}, h('span', { class: 'badge' }, t.kind)),
        h('td', { class: 'muted' }, fmtTime(t.created_at)), h('td', { class: 'muted' }, t.expires_at ? fmtTime(t.expires_at) : 'never'),
        h('td', { class: 'muted' }, fmtTime(t.last_used_at)),
        h('td', { class: 'actions' }, h('button', {
          class: 'small danger',
          onclick: async () => { await guard(() => api('DELETE', '/tokens/' + t.id)); load(); },
        }, 'Revoke')))));
    }

    main.append(
      h('h2', {}, 'Account'),
      h('div', { class: 'card' }, h('h3', {}, 'Change password'),
        h('div', { class: 'row' }, h('div', {}, h('label', {}, 'Current password'), cur), h('div', {}, h('label', {}, 'New password (min. 8 characters)'), next)),
        h('div', { class: 'modal-actions' }, h('button', {
          class: 'primary',
          onclick: async () => {
            const r = await guard(async () => { await api('POST', '/auth/password', { current_password: cur.value, new_password: next.value }); return true; });
            if (r) { cur.value = ''; next.value = ''; toast('Password changed; other sessions were signed out'); load(); }
          },
        }, 'Change password'))),
      h('div', { class: 'card' }, h('h3', {}, 'API tokens & sessions'),
        h('p', { class: 'muted' }, 'Tokens let the CLI and scripts call the API (Authorization: Bearer ...).'),
        h('div', { class: 'table-wrap' }, h('table', {}, h('thead', {}, h('tr', {}, ['Name', 'Type', 'Created', 'Expires', 'Last used', ''].map((t) => h('th', {}, t)))), tbody)),
        h('div', { class: 'row' }, h('div', {}, h('label', {}, 'New token name'), tname), h('div', {}, h('label', {}, 'Expires in days (optional)'), days)),
        h('div', { class: 'modal-actions' }, h('button', {
          class: 'primary',
          onclick: async () => {
            const n = days.value.trim();
            const body = { name: tname.value, expires_in_days: n ? parseInt(n, 10) : null };
            const r = await guard(() => api('POST', '/tokens', body));
            if (!r) return;
            tname.value = ''; days.value = '';
            modal('Token created', h('div', {}, h('p', {}, 'Copy it now - it will not be shown again.'), h('div', { class: 'tokenbox' }, r.token)),
              [{ label: 'Copy', run: () => navigator.clipboard && navigator.clipboard.writeText(r.token).then(() => toast('Copied')) },
               { label: 'Done', primary: true, run: (c) => c() }]);
            load();
          },
        }, 'Create token'))));
    await guard(load);
  }

  // ------------------------------------------------------------ router ---
  function route() {
    if (!S.user) return renderLogin();
    const r = currentRoute();
    const views = { entries: viewEntries, raw: viewRaw, history: viewHistory, users: viewUsers, account: viewAccount };
    views[r]();
  }
  window.addEventListener('hashchange', route);

  (async function boot() {
    try { S.user = await api('GET', '/auth/me'); } catch (_) { S.user = null; }
    route();
  })();
})();
