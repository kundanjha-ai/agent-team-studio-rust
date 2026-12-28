// The page script. Pages are made in Rust; this only sends what you click and puts the new HTML in place.
// data-post / data-dialog / data-go / data-q / data-change / data-open : what a click or change does (see src/web/html.rs)
// data-root : a part with its own address. data-live : a piece of it that is replaced when it changed.
(() => {
  const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const HEAD = { 'X-Studio': '1' }, PART = { ...HEAD, 'X-Part': '1' };
  const Z = () => parseFloat(getComputedStyle(document.documentElement).zoom) || 1;
  const rootOf = e => e.closest('[data-root]');
  const urlOf = r => r.dataset.root || location.pathname + location.search;
  const formOf = e => e.closest('[data-form],dialog,[data-root]') || document.body;
  const lives = r => $$('[data-live]', r).filter(e => rootOf(e) === r);
  const TEXT = 'input:not([type=checkbox]):not([type=radio]),textarea,select';

  // ----- messages -----
  function toast(text, kind = 'info', ms = 5000, actions = []) {
    let box = $('#toasts');
    if (!box) { box = document.createElement('div'); box.id = 'toasts'; box.popover = 'manual'; box.setAttribute('role', 'status'); document.body.append(box); }
    const t = document.createElement('div');
    t.className = 'toast ' + kind; t.append(document.createElement('span')); t.firstChild.textContent = text;
    if (!ms) actions = [...actions, ['OK', () => {}]];
    for (const [label, fn] of actions) {
      const b = document.createElement('button'); b.type = 'button'; b.className = 'btn flat'; b.textContent = label;
      b.onclick = e => { e.stopPropagation(); t.remove(); fn(); }; t.append(b);
    }
    box.append(t);
    hostToasts();
    if (ms) setTimeout(() => t.remove(), ms);
  }
  function hostToasts() {   // inside the top dialog, else its buttons can't be pressed
    const box = $('#toasts'), host = $$('dialog[open]').at(-1) || document.body;
    if (!box) return;
    if (box.parentElement !== host) host.append(box);
    if (box.matches(':popover-open')) box.hidePopover();   // shown again, so it is above a dialog opened since
    if (box.children.length) box.showPopover();
  }

  // ----- forms -----
  function fields(f) {
    return $$('input[name],textarea[name],select[name]', f).filter(i => !i.disabled && formOf(i) === f && (!/checkbox|radio/.test(i.type) || i.checked));
  }
  function data(f, only) {
    const b = new URLSearchParams();
    for (const i of fields(f)) if (!only || only.includes(i.name)) b.append(i.name, i.value);
    return b;
  }
  function valueOf(f, name) {
    const c = $$(`[name="${name}"]`, f).filter(i => formOf(i) === f);
    if (!c.length) return '';
    if (/checkbox|radio/.test(c[0].type)) return c.find(i => i.checked)?.value || '';
    return c[0].value;
  }
  function shows(f) {
    for (const e of $$('[data-show]', f)) {
      const [, name, not, vals] = e.dataset.show.match(/^(\w+)(!?)=(.*)$/);
      e.hidden = vals.split('|').includes(valueOf(formOf(e.parentElement), name)) === !!not;
    }
  }
  function grow(t) { if (t.offsetParent) { t.style.height = 'auto'; t.style.height = Math.min(t.scrollHeight + 2, 420) + 'px'; } }
  function echoes(scope) {   // a text the server makes from the form while you fill it in
    for (const e of $$('[data-echo]', scope)) {
      clearTimeout(e._t);
      e._t = setTimeout(async () => {
        const q = data(formOf(e.parentElement), e.dataset.on?.split(',')).toString();
        if (e._q === q) return;
        e._q = q;
        const r = await fetch(e.dataset.echo + (e.dataset.echo.includes('?') ? '&' : '?') + q, { headers: HEAD });
        const t = await r.text();
        if (e._q === q && r.ok) { e.innerHTML = t; hydrate(e); }
      }, e._q === undefined ? 0 : 300);
    }
  }
  function multiText(d) { d.querySelector('summary').textContent = $$('input:checked', d).map(i => i.nextSibling.textContent).join(', '); }

  // ----- search in a list: hides what does not have all your words. data-part = a group's name, data-words = more words -----
  function filter(i) {
    const f = formOf(i), words = i.value.toLowerCase().split(/\s+/).filter(Boolean), has = t => words.every(w => t.toLowerCase().includes(w));
    const text = r => { const c = r.cloneNode(true); $$('select,button,details.menu', c).forEach(x => x.remove()); return c.textContent; };
    const all = $$(i.dataset.filter, f), any = v => v.some(r => !r.hidden);
    for (const r of all) r.hidden = !has(`${text(r)} ${r.dataset.words || ''} ${r.closest('[data-part]')?.dataset.part || ''}`);
    const parts = $$('[data-part]', f);
    for (const p of parts) p.hidden = words.length > 0 && !has(p.dataset.part) && !any($$(i.dataset.filter, p));
    for (const n of $$('[data-nomatch]', f)) n.hidden = !words.length || any(all) || any(parts);
  }

  // ----- parts that load later, once per address -----
  const cache = new Map();
  function loads(scope) {
    for (const e of $$('[data-load]', scope)) {
      const u = e.dataset.load;
      if (e._u === u) continue;
      e._u = u;
      if (!cache.has(u)) cache.set(u, fetch(u, { headers: HEAD }).then(r => r.text()).catch(() => ''));
      cache.get(u).then(t => { if (e.isConnected && e._u === u) { e.innerHTML = t; hydrate(e); } });
    }
  }
  function hydrate(scope) {
    loads(scope); shows(scope); echoes(scope); marks();
    $$('[data-filter]').forEach(i => i.value && filter(i));   // new pieces follow the search too
    for (const e of $$('[data-go],[data-dialog],[data-q],[data-post]', scope))
      if (!/^(BUTTON|A|INPUT|SELECT|TEXTAREA|LABEL)$/.test(e.tagName) && !e.hasAttribute('tabindex')) { e.tabIndex = 0; e.setAttribute('role', 'button'); }
    $$('textarea', scope).forEach(grow);
  }
  const bottom = b => { if (b) { b.scrollTop = 1e7; setTimeout(() => b.scrollTop = 1e7, 300); } };

  // ----- keep pages up to date -----
  function busy(el) {   // you are using this piece: replace it later
    const a = document.activeElement;
    if ($('details.menu[open]', el) || (el.contains(a) && a.matches(TEXT))) return true;
    return $$('input:not([data-q]):not([data-change]):not([type=checkbox]):not([type=radio]),textarea', el).some(i => i.value !== i.defaultValue);
  }
  function swap(el, n) {
    const open = new Map($$('details[data-k]', el).map(d => [d.dataset.k, d.open]));
    const keep = new Map($$('[data-keep]', el).map(s => [s.dataset.keep, [s.scrollTop, s.scrollLeft]]));
    const a = document.activeElement, name = el.contains(a) && a.name, at = name && a.type !== 'number' ? a.selectionStart : null;
    const b = el.closest('[data-bottom]') || $('[data-bottom]', el), low = b && b.scrollHeight - b.scrollTop - b.clientHeight < 80;
    el._src = n.innerHTML;
    el.innerHTML = el._src;
    el.className = n.className; el.style.cssText = n.style.cssText; el.hidden = n.hidden;
    for (const d of $$('details[data-k]', el)) if (open.has(d.dataset.k) && !d.matches('.menu')) d.open = open.get(d.dataset.k);
    for (const s of $$('[data-keep]', el)) if (keep.has(s.dataset.keep)) [s.scrollTop, s.scrollLeft] = keep.get(s.dataset.keep);
    if (name) { const i = $(`[name="${name}"]`, el); if (i) { i.focus(); if (at != null) try { i.setSelectionRange(at, at); } catch {} } }
    hydrate(el);
    if (low) bottom(el.closest('[data-bottom]') || $('[data-bottom]', el));
  }
  async function refresh(root, force) {
    if (root._now && !force) return;
    const n = root._now = (root._n = (root._n || 0) + 1);
    try {
      const r = await fetch(urlOf(root), { headers: PART });
      if (!r.ok || n !== root._n || !root.isConnected) return;
      const doc = new DOMParser().parseFromString(await r.text(), 'text/html');
      if (n !== root._n) return;
      for (const el of lives(root)) {
        const x = doc.getElementById(el.id);
        if (x && x.innerHTML !== el._src && (force ? !$('details.menu[open]', el) : !busy(el))) swap(el, x);
      }
      document.body.classList.remove('gone');
    } catch { document.body.classList.add('gone'); }
    finally { if (n === root._n) root._now = 0; }
  }
  function start(root) {
    lives(root).forEach(e => e._src = e.innerHTML);
    hydrate(root);
    $$('[data-bottom]', root).forEach(bottom);
    const s = +root.dataset.every;
    clearInterval(root._timer);
    if (s) root._timer = setInterval(() => {
      if (!root.isConnected) return clearInterval(root._timer);
      if (!document.hidden && !root.closest('[hidden]')) refresh(root);
    }, s * 1000);
  }
  function setQ(root, set) {
    const u = new URL(urlOf(root), location.origin);
    for (const [k, v] of new URLSearchParams(set)) v === '' ? u.searchParams.delete(k) : u.searchParams.set(k, v);
    const to = u.pathname + u.search;
    if (root.dataset.root) root.dataset.root = to; else history.replaceState(null, '', to + location.hash);
    refresh(root, true);
  }
  async function openIn(root, url) {   // another view in the same part
    const r = await fetch(url, { headers: PART }), t = await r.text();
    if (!r.ok) return toast(t, 'warning');
    root.dataset.root = url; root.innerHTML = t;
    start(root);
  }

  // ----- dialogs -----
  async function dialog(url) {
    const r = await fetch(url, { headers: PART }).catch(() => null);
    if (!r) return toast('The Studio does not answer. Is it still running?', 'negative');
    const t = await r.text();
    if (!r.ok) return toast(t, 'warning');
    if (!t) return;
    const d = document.createElement('dialog');
    d.dataset.root = url; d.innerHTML = t;
    const c = d.firstElementChild;
    if (c.dataset.every) d.dataset.every = c.dataset.every;
    const h = $('h2', d);
    if (h) d.setAttribute('aria-label', h.textContent);
    let down;
    d.addEventListener('mousedown', e => down = e.target);
    d.addEventListener('click', e => { if (e.target === d && down === d && !c.dataset.stay) d.close(); });
    d.addEventListener('cancel', e => { if (c.dataset.stay) e.preventDefault(); });
    d.addEventListener('close', () => { hostToasts(); if (c.dataset.closing) send(c.dataset.closing, new URLSearchParams()); d.remove(); });
    document.body.append(d);
    d.showModal();
    hostToasts();
    start(d);
  }

  // ----- actions -----
  const send = (url, body) => fetch(url, { method: 'POST', headers: HEAD, body });
  async function post(t, url, extra) {
    if (t.classList.contains('busy')) return;
    const f = formOf(t), b = data(f);
    for (const [k, v] of Object.entries(extra || {})) b.set(k, v);
    if ('picks' in t.dataset) b.set('ids', [...sel].join(','));
    t.classList.add('busy');
    try {
      const r = await send(url, b);
      if (!r.ok) return toast(await r.text(), 'warning', 9000);
      await run(await r.json(), t, f);
    } catch (e) { console.error(e); toast('The Studio does not answer. Is it still running?', 'negative'); }
    finally { t.classList.remove('busy'); }
    if (t.matches(TEXT)) t.blur();
    cache.clear();
    $$('[data-load]').forEach(e => e._u = null); $$('[data-echo]').forEach(e => e._q = undefined);
    const all = $$('[data-root]').filter(r => !r.closest('[hidden]'));
    await Promise.all(all.map(r => { r._now = 0; return refresh(r); }));
    hydrate(document);
  }
  async function run(cmds, t, f) {
    for (const c of cmds) {
      if (c.do === 'toast') toast(c.text, c.kind, c.ms);
      else if (c.do === 'go') location.href = c.url;
      else if (c.do === 'web') window.open(c.url, '_blank', 'noopener');
      else if (c.do === 'reload') location.reload();
      else if (c.do === 'close') { t.closest('dialog')?.close(); if (c.name) $$(`dialog:has(> [data-name="${c.name}"])`).forEach(d => d.close()); }
      else if (c.do === 'dialog') await dialog(c.url);
      else if (c.do === 'open') await openIn(rootOf(t), c.url);
      else if (c.do === 'root') { const r = document.getElementById(c.id); if (r) await openIn(r, c.url); }
      else if (c.do === 'unpick') { sel.clear(); marks(); }
      else if (c.do === 'zoom') { document.documentElement.style.setProperty('--z', c.z); document.documentElement.style.zoom = c.z; }
      else if (c.do === 'theme') document.documentElement.dataset.theme = c.theme;
      else if (c.do === 'set') {   // all: also in the windows behind this one
        for (const i of $$(`[name="${c.name}"]`, c.all ? document : f)) { if (/radio|checkbox/.test(i.type)) i.checked = c.value.split(',').includes(i.value); else i.value = c.value; if (c.value) { const m = i.closest('[data-more]'); if (m) m.hidden = false; } i.dispatchEvent(new Event('change', { bubbles: true })); i.dispatchEvent(new Event('input', { bubbles: true })); }
      } else if (c.do === 'clear') {
        for (const i of $$('textarea,input:not([type=hidden]):not([type=checkbox]):not([type=radio])', f)) if (c.names.includes(i.name)) { i.value = ''; if (i.tagName === 'TEXTAREA') { i.defaultValue = ''; grow(i); } }
        $$('.shot', f).forEach(s => s.remove());
      }
    }
  }

  // ----- choosing several tasks -----
  const sel = new Set();
  let last = null;
  function marks() {
    const all = $$('[data-pick]');
    for (const i of [...sel]) if (!all.some(e => e.dataset.pick === i)) sel.delete(i);
    for (const e of all) {
      const on = sel.has(e.dataset.pick), b = $('[data-pickbox]', e);
      e.classList.toggle('picked', on);
      if (b) { b.textContent = on ? 'check_box' : 'check_box_outline_blank'; b.style.color = on ? 'var(--ink)' : ''; b.setAttribute('aria-checked', on); }
    }
    for (const b of $$('[data-pickbar]')) {
      if (b.dataset.pickbar === 'auto') b.hidden = !sel.size;
      $$('[data-n]', b).forEach(e => e.textContent = sel.size ? e.dataset.n.replace('#', sel.size) : e.dataset.none || '');
      $$('[data-picks]', b).forEach(e => e.disabled = !sel.size);
      $$('[data-many]', b).forEach(e => e.lastChild.textContent = sel.size > 1 ? e.dataset.many : e.dataset.one);
    }
  }
  function pick(i, shift) {
    const order = $$('[data-pick]').map(e => e.dataset.pick);
    if (shift && order.includes(last)) {
      const [a, b] = [order.indexOf(last), order.indexOf(i)].sort((x, y) => x - y);
      order.slice(a, b + 1).forEach(x => sel.add(x));
    } else sel.has(i) ? sel.delete(i) : sel.add(i);
    last = i;
    marks();
  }

  // ----- pictures -----
  async function upload(f, sub, files) {
    for (const file of files) {
      if (!/\.(png|jpe?g|gif|webp)$/i.test(file.name) || file.size > 20 * 1024 * 1024) { toast('Only PNG, JPG, GIF or WebP pictures up to 20 MB.', 'warning'); continue; }
      const r = await fetch(`/do/upload/${sub}?name=${encodeURIComponent(file.name)}`, { method: 'POST', headers: HEAD, body: file });
      if (!r.ok) { toast(await r.text(), 'warning'); continue; }
      const p = await r.json(), s = document.createElement('div');
      s.className = 'shot';
      const img = document.createElement('img'), hid = document.createElement('input'), x = document.createElement('button');
      img.src = p.url; img.alt = 'Added picture'; hid.type = 'hidden'; hid.name = 'pic'; hid.value = p.path;
      x.type = 'button'; x.textContent = '×'; x.title = 'Remove'; x.onclick = e => { e.stopPropagation(); send('/do/unpic', new URLSearchParams({ pic: p.path })); s.remove(); };
      s.append(img, hid, x);
      $('.shots', f).append(s);
    }
  }
  document.addEventListener('paste', e => {
    const f = e.target.matches?.('textarea,input') && formOf(e.target), b = f && $('[data-pics]', f);
    if (!b) return;
    const pics = [...e.clipboardData.files].filter(x => x.type.startsWith('image/'));
    if (pics.length && !e.clipboardData.getData('text/plain')) { e.preventDefault(); upload(f, b.dataset.pics, pics); }
  });

  // ----- small jobs -----
  async function copy(text, what) {
    try { await navigator.clipboard.writeText(text); }
    catch {
      const a = document.createElement('textarea'); a.value = text; ($('dialog[open]:last-of-type') || document.body).append(a); a.select();
      document.execCommand('copy'); a.remove();
    }
    toast(`${what || 'Text'} copied`, 'positive', 1500);
  }
  const JS = {
    menu: () => document.body.classList.toggle('side-open'),
    right: () => { const r = $('#right'); r.hidden = !r.hidden; document.body.classList.toggle('right-open', !r.hidden); if (!r.hidden) refresh(r); },
    show: t => { const e = document.getElementById(t.dataset.to); e.hidden = !e.hidden; t.setAttribute('aria-expanded', !e.hidden); },
    close: t => t.closest('dialog').close(),
    more: t => {   // the next hidden source, and the comment for the first folder
      const h = $$('[data-more][hidden]', formOf(t)), show = h.slice(0, h[0]?.dataset.more === 'about' ? 2 : 1);
      show.forEach(e => e.hidden = false); t.disabled = h.length <= show.length; $('input', show.at(-1))?.focus();
    },
    less: t => { const b = t.closest('[data-more]'), a = $('[data-js="more"]', formOf(t)); $$('input', b).forEach(i => { if (i.type !== 'checkbox') i.value = ''; }); b.hidden = true; a.disabled = false; a.focus(); },
    unpick: () => { sel.clear(); marks(); },
    float: () => chatFloat(),
    clamp: t => t.classList.toggle('clamp2'),
    pics: t => { const i = document.createElement('input'); i.type = 'file'; i.multiple = true; i.accept = 'image/png,image/jpeg,image/gif,image/webp'; i.onchange = () => upload(formOf(t), t.dataset.pics, i.files); i.click(); },
    all: t => { const b = $$('input[type=checkbox]:not(:disabled)', formOf(t)).filter(i => i.offsetParent), on = !b.every(i => i.checked); b.forEach(i => i.checked = on); formOf(t).dispatchEvent(new Event('change', { bubbles: true })); },
    fill: t => { const i = $(`[name="${t.dataset.to}"]`, formOf(t)); i.value = t.dataset.text; i.dispatchEvent(new Event('input', { bubbles: true })); i.focus(); },
    eye: t => { const i = t.parentElement.querySelector('input'); i.type = i.type === 'password' ? 'text' : 'password'; },
    sort: t => {
      const n = [...t.parentElement.children].indexOf(t), b = t.closest('table').tBodies[0], up = t.dataset.up = t.dataset.up === '1' ? '0' : '1';
      const key = r => r.cells[n].dataset.v || r.cells[n].textContent;
      b.append(...[...b.rows].sort((x, y) => key(x).localeCompare(key(y), undefined, { numeric: true }) * (up === '1' ? 1 : -1)));
    },
  };
  document.addEventListener('click', async e => {
    if (!e.target.closest) return;
    const t = e.target.closest('[data-post],[data-dialog],[data-go],[data-q],[data-open],[data-js],[data-pickbox],[data-copy],[data-stop],[data-login],a[href],input,select,textarea,summary,label,button');
    const m = e.target.closest('details.menu');
    $$('details.menu[open]').forEach(d => { if (d !== m) d.open = false; });
    const p = e.target.closest('[data-pick]');
    if (p && (e.shiftKey || e.ctrlKey || e.metaKey) && !(t && t !== p && p.contains(t))) { e.preventDefault(); return pick(p.dataset.pick, e.shiftKey); }
    if (!t || t.disabled) return;
    const d = t.dataset;
    if ('pickbox' in d) return pick(p.dataset.pick, e.shiftKey);
    if (t.matches('input,select,textarea') || !(d.post || d.dialog || d.go || d.q || d.open || d.js || 'copy' in d)) return;
    e.preventDefault();
    if (m && !t.matches('summary')) m.open = false;
    if (d.js) JS[d.js](t);
    else if ('copy' in d) copy(d.copy, d.what);
    else if (d.post) post(t, d.post);
    else if (d.dialog) dialog(d.dialog + ('picks' in d ? (d.dialog.includes('?') ? '&' : '?') + 'ids=' + [...sel].join(',') : ''));
    else if (d.q) setQ(rootOf(t), d.q);
    else if (d.open) openIn(rootOf(t), d.open);
    else if (d.go) { const u = new URL(d.go, location.href); if (e.ctrlKey || d.new) window.open(u, '_blank'); else { location.href = u; if (u.pathname === location.pathname && u.hash) $(u.hash)?.scrollIntoView(); } }
  });
  document.addEventListener('keydown', e => {
    const t = e.target;
    if (e.key !== 'Enter' || e.isComposing || !t.matches) return;
    if (t.matches('[data-enter]') && !e.shiftKey) { e.preventDefault(); $('[data-main]', formOf(t))?.click(); }
    else if (t.matches('[tabindex]')) { e.preventDefault(); t.click(); }
  });
  const late = new WeakMap();
  document.addEventListener('input', e => {
    const t = e.target;
    if (t.tagName === 'TEXTAREA') grow(t);
    echoes(formOf(t));
    if (t.dataset?.filter) filter(t);
    if (t.dataset?.q && t.matches('input:not([type=checkbox]):not([type=date])')) {
      clearTimeout(late.get(t));
      late.set(t, setTimeout(() => setQ(rootOf(t), new URLSearchParams({ [t.dataset.q]: t.value }).toString()), 350));
    }
  });
  document.addEventListener('change', e => {
    const t = e.target, m = t.closest?.('.multi');
    if (m) multiText(m);
    if (t.matches?.('[data-kind]')) $$('.kindcard', formOf(t)).forEach(c => c.classList.toggle('on', $('input', c)?.checked));
    shows(document); echoes(formOf(t));
    $$('textarea', formOf(t)).forEach(grow);
    const val = t.type === 'checkbox' ? (t.checked ? '1' : '0') : t.value;
    const box = t.closest?.('.pop[data-q],.pop[data-change]');
    if (box?.dataset.q) setQ(rootOf(t), new URLSearchParams({ [box.dataset.q]: $$('input:checked', box).map(i => i.value).join('|') }).toString());
    else if (box?.dataset.change) post(t, box.dataset.change);
    else if (t.dataset?.change) post(t, t.dataset.change, { value: val });
    else if (t.dataset?.q && !t.matches('input:not([type=checkbox]):not([type=date])')) setQ(rootOf(t), new URLSearchParams({ [t.dataset.q]: val }).toString());
  });
  document.addEventListener('toggle', e => {   // menus open above everything, inside the window
    const d = e.target;
    if (d.matches?.('details.fold')) $$('textarea', d).forEach(grow);
    if (!d.matches?.('details.menu')) return;
    const p = $('.pop', d);
    if (!p) return;
    if (!d.open) { if (p.matches(':popover-open')) p.hidePopover(); return; }
    p.showPopover();
    const z = Z(), r = d.getBoundingClientRect(), w = p.getBoundingClientRect();
    p.style.left = Math.max(8, Math.min(r.left, innerWidth - w.width - 12)) / z + 'px';
    p.style.top = Math.max(8, r.bottom + w.height > innerHeight - 8 && r.top > w.height ? r.top - w.height - 4 : Math.min(r.bottom + 4, innerHeight - w.height - 8)) / z + 'px';
  }, true);

  // ----- the chat panel: drag its edge, float it -----
  const P = () => $('#chatpanel');
  const save = () => { const p = P(); if (p) localStorage.setItem('atsChat', JSON.stringify({ w: p.style.width, fl: p.classList.contains('floating'), l: p.style.left, t: p.style.top, h: p.style.height })); };
  function chatRestore() {
    const p = P(), s = JSON.parse(localStorage.getItem('atsChat') || '{}');
    if (!p) return;
    if (s.w) p.style.width = s.w;
    if (s.fl) { p.classList.add('floating'); p.style.left = s.l || '60%'; p.style.top = s.t || '120px'; p.style.height = s.h || '560px'; }
  }
  function chatFloat() {
    const p = P();
    if (p.classList.toggle('floating')) { const r = p.getBoundingClientRect(), z = Z(); p.style.left = (r.left / z + 40) + 'px'; p.style.top = (r.top / z + 20) + 'px'; p.style.height = '560px'; }
    else p.style.left = p.style.top = p.style.height = '';
    save();
  }
  let mode = null, sx, sy, sl, st;
  document.addEventListener('mousedown', e => {
    const p = P();
    if (!p || !e.target.closest) return;
    if (e.target.closest('.chat-resize')) { mode = 'w'; e.preventDefault(); }
    else if (p.classList.contains('floating') && e.target.closest('.chat-drag') && !e.target.closest('button')) {
      mode = 'move'; sx = e.clientX; sy = e.clientY; sl = parseFloat(p.style.left) || 0; st = parseFloat(p.style.top) || 0; e.preventDefault();
    }
  });
  document.addEventListener('mousemove', e => {
    const p = P(), z = Z();
    if (!mode || !p) return;
    if (mode === 'w') p.style.width = Math.max(260, Math.min(900, (e.clientX - p.getBoundingClientRect().left) / z)) + 'px';
    else { p.style.left = (sl + (e.clientX - sx) / z) + 'px'; p.style.top = Math.max(0, st + (e.clientY - sy) / z) + 'px'; }
  });
  document.addEventListener('mouseup', () => { if (mode || P()?.classList.contains('floating')) { mode = null; save(); } });

  // ----- something needs you: a note on every page -----
  async function needs() {
    let now;
    try { now = await (await fetch('/needs', { headers: HEAD })).json(); } catch { return; }
    const old = JSON.parse(sessionStorage.getItem('needs') || 'null');
    sessionStorage.setItem('needs', JSON.stringify(now.map(x => x.id)));
    for (const x of now) if (old && !old.includes(x.id)) {
      if (x.limit) dialog('/dlg/ai/limit/' + x.id);
      else toast(`Needs you · ${x.team} #${x.id}: ${x.title}\n${x.reason}`, 'needs', 15000, [['Open', () => location.href = '/task/' + x.id], ['Later', () => {}]]);
    }
  }

  $$('[data-root]').forEach(start);
  chatRestore();
  if (location.hash) $(location.hash)?.scrollIntoView();
  if ($('#side')) { needs(); setInterval(needs, 3000); }
})();
