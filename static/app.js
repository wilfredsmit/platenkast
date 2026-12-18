'use strict';
const app = document.getElementById('app');
const MEDIA = [['CD', 'CD'], ['LP', 'LP'], ['Digital', 'MP3 / digitaal'], ['Overig', 'Overig']];
const MEDIA_LABEL = Object.fromEntries(MEDIA);

/* ---------- helpers ---------- */
function h(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k === 'class') e.className = v;
    else e.setAttribute(k, v === true ? '' : v);
  }
  for (const k of kids.flat()) {
    if (k == null || k === false) continue;
    e.append(k.nodeType ? k : document.createTextNode(k));
  }
  return e;
}

async function api(path, opts = {}) {
  const r = await fetch('/api' + path, {
    ...opts,
    headers: typeof opts.body === 'string' ? { 'Content-Type': 'application/json' } : undefined,
  });
  if (!r.ok) {
    let msg = r.statusText;
    try { msg = (await r.json()).error || msg; } catch { /* geen JSON */ }
    throw new Error(msg);
  }
  return r.status === 204 ? null : r.json();
}

let toastTimer;
function toast(msg, isErr) {
  const t = document.getElementById('toast');
  t.textContent = msg;
  t.className = 'show' + (isErr ? ' err' : '');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.className = ''), 4500);
}
const fail = (e) => toast(e.message || String(e), true);

const coverEl = (r, cls) =>
  r.cover
    ? h('img', { src: '/covers/' + encodeURIComponent(r.cover), alt: 'Hoes van ' + r.title, loading: 'lazy', class: cls })
    : h('div', { class: 'nocover ' + (cls || ''), role: 'img', 'aria-label': 'Geen hoes' });
const badge = (m) => h('span', { class: 'badge m-' + m }, MEDIA_LABEL[m] || m);
const facts = (r) => [r.year, r.label, r.catno, r.country].filter(Boolean).join(', ');
const card = (r) =>
  h('a', { class: 'card', href: '#/release/' + r.id },
    coverEl(r), h('b', null, r.title), h('span', { class: 'sub' }, r.artist), badge(r.medium));

/* ---------- start ---------- */
function infoBlock(r, full) {
  return h('div', { class: 'info' },
    h('p', { class: 'artist' }, r.artist),
    h('h1', null, r.title),
    h('p', { class: 'facts' }, badge(r.medium), ' ', facts(r)),
    r.genres || r.styles ? h('p', null, [r.genres, r.styles].filter(Boolean).join(', ')) : null,
    r.tracks.length
      ? h('ol', { class: 'tracks' },
          (full ? r.tracks : r.tracks.slice(0, 8)).map((t) =>
            h('li', null,
              h('span', { class: 'pos' }, t.position),
              h('span', null, t.title, t.artist ? h('small', null, ' – ' + t.artist) : null),
              h('span', { class: 'lead' }),
              h('span', { class: 'dur' }, t.duration))))
      : null);
}

async function viewHome() {
  const box = h('section', { class: 'featured' });
  const shuffle = h('button', { class: 'btn ghost', type: 'button', onclick: loadFeatured }, 'Andere plaat');
  async function loadFeatured() {
    try {
      const r = await api('/random');
      if (!r) {
        box.replaceChildren(h('div', { class: 'stack' },
          h('h1', null, 'Je collectie is nog leeg'),
          h('a', { class: 'btn', href: '#/toevoegen' }, 'Voeg je eerste plaat toe'),
          h('a', { href: '#/export' }, 'Of importeer een eerdere export')));
        return;
      }
      const more = r.tracks.length > 8 ? h('a', { href: '#/release/' + r.id }, 'Alle ' + r.tracks.length + ' nummers') : null;
      const info = infoBlock(r, false);
      info.append(h('div', { class: 'row' },
        h('a', { class: 'btn', href: '#/release/' + r.id }, 'Bekijk details'), shuffle));
      if (more) info.append(h('p', null, more));
      box.replaceChildren(h('div', { class: 'sleeve' }, coverEl(r)), info);
    } catch (e) { fail(e); }
  }
  app.replaceChildren(box, listView(false));
  loadFeatured();
}

/* ---------- lijst met zoeken (start + collectie) ---------- */
function listView(all) {
  const PAGE = 48;
  const st = { q: '', medium: '', offset: 0 };
  const input = h('input', { type: 'search', placeholder: 'Zoek op artiest, titel, label, nummer of barcode', autocomplete: 'off', 'aria-label': 'Zoeken' });
  const info = h('p', { class: 'muted' });
  const grid = h('div', { class: 'grid' });
  const more = h('button', { class: 'btn ghost', type: 'button', hidden: true, onclick: () => load(false) }, 'Meer laden');
  const chips = all
    ? h('div', { class: 'chips', role: 'group', 'aria-label': 'Filter op medium' },
        [['', 'Alles'], ['CD', 'CD'], ['LP', 'LP'], ['Digital', 'MP3']].map(([v, l]) =>
          h('button', { class: 'chip', type: 'button', 'aria-pressed': String(v === ''), 'data-v': v, onclick: (ev) => {
            st.medium = v;
            chips.querySelectorAll('.chip').forEach((c) => c.setAttribute('aria-pressed', String(c === ev.currentTarget)));
            load(true);
          } }, l)))
    : null;

  async function load(reset) {
    if (reset) { st.offset = 0; grid.replaceChildren(); }
    if (!all && !st.q) { info.textContent = ''; more.hidden = true; return; }
    try {
      const p = new URLSearchParams({ q: st.q, medium: st.medium, limit: PAGE, offset: st.offset });
      const d = await api('/releases?' + p);
      d.items.forEach((r) => grid.append(card(r)));
      st.offset += d.items.length;
      more.hidden = st.offset >= d.total;
      info.textContent = d.total
        ? d.total + (d.total === 1 ? ' uitgave' : ' uitgaven')
        : st.q || st.medium ? 'Niets gevonden.' : 'Nog niets in je collectie.';
    } catch (e) { fail(e); }
  }
  let t;
  input.addEventListener('input', () => {
    clearTimeout(t);
    t = setTimeout(() => { st.q = input.value.trim(); load(true); }, 250);
  });
  const wrap = h('section', { class: 'search' }, input, chips, info, grid, more);
  load(true);
  return wrap;
}

function viewCollection() {
  app.replaceChildren(
    h('div', { class: 'row head' }, h('h2', null, 'Collectie'), h('a', { class: 'btn ghost', href: '#/export' }, 'Export / import')),
    listView(true));
}

/* ---------- export en import ---------- */
const albums = (n) => n + (n === 1 ? ' album' : ' albums');

function viewExport() {
  /* export */
  const link = h('a', { class: 'btn', download: true, onclick: () => toast('Export wordt klaargezet, de download start vanzelf…') }, 'Exporteren');
  const boxes = MEDIA.map(([v, l]) => {
    const cb = h('input', { type: 'checkbox', value: v, disabled: true, onchange: update });
    const n = h('span', { class: 'muted' });
    return { v, cb, n, el: h('label', { class: 'check' }, cb, l, ' ', n) };
  });
  function update() {
    const sel = boxes.filter((b) => b.cb.checked).map((b) => b.v);
    if (sel.length) link.setAttribute('href', '/api/export?media=' + sel.join(','));
    else link.removeAttribute('href');
    link.setAttribute('aria-disabled', String(!sel.length));
  }
  async function counts() {
    try {
      await Promise.all(boxes.map(async (b) => {
        const { total } = await api('/releases?' + new URLSearchParams({ medium: b.v, limit: 1 }));
        b.n.textContent = '(' + total + ')';
        b.cb.disabled = !total;
        b.cb.checked = total > 0;
      }));
    } catch (e) { fail(e); }
    update();
  }

  /* import */
  const out = h('div', { 'aria-live': 'polite' });
  const file = h('input', { type: 'file', accept: '.zip,application/zip', hidden: true, onchange: async () => {
    const f = file.files[0];
    if (!f) return;
    pick.disabled = true;
    out.replaceChildren(h('p', { class: 'muted' }, 'Bestand uploaden en controleren…'));
    try { showPreview(f.name, await api('/import', { method: 'POST', body: f })); }
    catch (e) { out.replaceChildren(h('p', { class: 'error' }, e.message)); pick.disabled = false; }
    file.value = '';
  } });
  const pick = h('button', { class: 'btn', type: 'button', onclick: () => file.click() }, 'Kies exportbestand');

  function showPreview(name, p) {
    const over = h('input', { type: 'checkbox', onchange: label });
    const go = h('button', { class: 'btn', type: 'button', onclick: async () => {
      go.disabled = cancel.disabled = over.disabled = true;
      go.textContent = 'Bezig met importeren…';
      try {
        const r = await api('/import/' + p.id, { method: 'POST', body: JSON.stringify({ overschrijven: over.checked }) });
        out.replaceChildren(h('div', { class: 'panel' },
          h('b', null, 'Import klaar'),
          h('p', null, [albums(r.toegevoegd) + ' toegevoegd', r.overschreven && r.overschreven + ' overschreven',
            r.overgeslagen && r.overgeslagen + ' overgeslagen', r.hoezen + (r.hoezen === 1 ? ' hoes' : ' hoezen') + ' ingelezen'].filter(Boolean).join(', ') + '.'),
          h('a', { href: '#/collectie' }, 'Bekijk je collectie')));
        counts();
      } catch (e) {
        out.replaceChildren(h('p', { class: 'error' }, 'Importeren mislukt, je collectie is niet gewijzigd. ' + e.message));
      }
      pick.disabled = false;
    } });
    const cancel = h('button', { class: 'btn ghost', type: 'button', onclick: () => {
      api('/import/' + p.id, { method: 'DELETE' }).catch(() => {});
      out.replaceChildren();
      pick.disabled = false;
    } }, 'Annuleren');
    function label() {
      const n = over.checked ? p.totaal : p.nieuw;
      go.textContent = n ? albums(n) + ' importeren' : 'Niets nieuws om te importeren';
      go.disabled = !n;
    }
    label();
    out.replaceChildren(h('div', { class: 'panel' },
      h('b', null, name),
      h('p', null, MEDIA.filter(([v]) => p.per_medium[v]).map(([v, l]) => p.per_medium[v] + '× ' + l).join(', ') || 'Geen albums'),
      h('p', null, p.nieuw + ' nieuw, ' + p.bestaand + ' al in je collectie, ' + p.hoezen + ' met hoes.'),
      p.hoezen_ontbreken ? h('p', { class: 'error' }, 'Van ' + albums(p.hoezen_ontbreken) + ' ontbreekt de hoes in het bestand.') : null,
      p.bestaand ? h('label', { class: 'check' }, over, 'Bestaande albums overschrijven') : null,
      h('div', { class: 'row' }, go, cancel)));
  }

  app.replaceChildren(
    h('h2', null, 'Export en import'),
    h('section', { class: 'block' },
      h('h3', null, 'Exporteren'),
      h('p', { class: 'muted' }, 'Je krijgt één zip-bestand met alle gegevens, notities, nummers en hoezen.'),
      h('div', { class: 'checks', role: 'group', 'aria-label': 'Wat wil je exporteren?' }, boxes.map((b) => b.el)),
      link),
    h('section', { class: 'block' },
      h('h3', null, 'Importeren'),
      h('p', { class: 'muted' }, 'Kies een eerder gemaakte export. Je ziet eerst wat erin staat; daarna bevestig je.'),
      pick, file, out));
  update();
  counts();
}

/* ---------- detail ---------- */
async function viewRelease(id) {
  try {
    const r = await api('/releases/' + id);
    const sel = h('select', { id: 'medium', 'aria-label': 'Medium' },
      MEDIA.map(([v, l]) => h('option', { value: v, selected: v === r.medium }, l)));
    const notes = h('textarea', { id: 'notes', 'aria-label': 'Notities' }, r.notes);
    const save = h('button', { class: 'btn', type: 'button', onclick: async () => {
      try { await api('/releases/' + id, { method: 'PATCH', body: JSON.stringify({ medium: sel.value, notes: notes.value }) }); toast('Opgeslagen'); }
      catch (e) { fail(e); }
    } }, 'Opslaan');
    const del = h('button', { class: 'btn danger', type: 'button', onclick: async () => {
      if (!confirm('“' + r.title + '” uit je collectie verwijderen?')) return;
      try { await api('/releases/' + id, { method: 'DELETE' }); toast('Verwijderd'); location.hash = '#/collectie'; }
      catch (e) { fail(e); }
    } }, 'Verwijderen');
    const info = infoBlock(r, true);
    info.append(
      r.barcode ? h('p', { class: 'muted' }, 'Barcode: ' + r.barcode) : null,
      r.discogs_id ? h('p', null, h('a', { href: 'https://www.discogs.com/release/' + r.discogs_id, target: '_blank', rel: 'noopener' }, 'Bekijk op Discogs')) : null,
      h('div', { class: 'stack' },
        h('label', { for: 'medium' }, 'Medium'), sel,
        h('label', { for: 'notes' }, 'Notities'), notes,
        h('div', { class: 'row' }, save, del)));
    app.replaceChildren(h('section', { class: 'featured' }, h('div', { class: 'sleeve' }, coverEl(r)), info));
  } catch (e) {
    app.replaceChildren(h('p', null, e.message), h('a', { href: '#/collectie' }, 'Terug naar de collectie'));
  }
}

/* ---------- barcode lezen ---------- */
const FORMATS = ['ean_13', 'ean_8', 'upc_a', 'upc_e'];
let zxingPromise;
function loadZXing() {
  zxingPromise ||= new Promise((ok, no) => {
    if (window.ZXing) return ok();
    const s = h('script', { src: '/zxing.min.js' });
    s.onload = ok;
    s.onerror = () => no(new Error('Scanner kon niet geladen worden'));
    document.head.append(s);
  });
  return zxingPromise;
}
async function zxingReader() {
  await loadZXing();
  const hints = new Map([[ZXing.DecodeHintType.POSSIBLE_FORMATS,
    [ZXing.BarcodeFormat.EAN_13, ZXing.BarcodeFormat.EAN_8, ZXing.BarcodeFormat.UPC_A, ZXing.BarcodeFormat.UPC_E]]]);
  return new ZXing.BrowserMultiFormatReader(hints);
}

async function decodeFile(file) {
  if ('BarcodeDetector' in window) {
    const bmp = await createImageBitmap(file);
    const found = await new BarcodeDetector({ formats: FORMATS }).detect(bmp);
    return found[0] ? found[0].rawValue : null;
  }
  const url = URL.createObjectURL(file);
  try { return (await (await zxingReader()).decodeFromImageUrl(url)).getText(); }
  catch { return null; }
  finally { URL.revokeObjectURL(url); }
}

async function scanWithCamera() {
  if (!window.isSecureContext || !navigator.mediaDevices) {
    throw new Error('De camera werkt alleen via HTTPS. Gebruik “Foto van barcode” of open de app via een https-adres.');
  }
  return new Promise(async (resolve, reject) => {
    const video = h('video', { playsinline: true, muted: true, autoplay: true });
    let stop = () => {};
    const done = (val, err) => { stop(); overlay.remove(); err ? reject(err) : resolve(val); };
    const overlay = h('div', { class: 'scanner' },
      h('p', null, 'Houd de barcode in beeld'), video,
      h('button', { class: 'btn ghost', type: 'button', style: 'color:var(--paper);border-color:var(--paper)', onclick: () => done(null) }, 'Annuleren'));
    document.body.append(overlay);
    try {
      if ('BarcodeDetector' in window) {
        const stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: 'environment' } } });
        video.srcObject = stream;
        await video.play();
        const det = new BarcodeDetector({ formats: FORMATS });
        let on = true;
        stop = () => { on = false; stream.getTracks().forEach((t) => t.stop()); };
        const tick = async () => {
          if (!on) return;
          try { const f = await det.detect(video); if (f.length) return done(f[0].rawValue); } catch { /* volgende frame */ }
          setTimeout(tick, 200);
        };
        tick();
      } else {
        const reader = await zxingReader();
        stop = () => reader.reset();
        reader.decodeFromVideoDevice(undefined, video, (res) => { if (res) done(res.getText()); });
      }
    } catch (e) { done(null, e); }
  });
}

/* ---------- toevoegen ---------- */
function viewAdd() {
  const modes = {
    barcode: { label: 'Barcode', ph: 'Cijfers onder de streepjescode', param: 'barcode' },
    catno: { label: 'Catalogusnummer', ph: 'Bijvoorbeeld SHVL 804', param: 'catno' },
    q: { label: 'Zoeken op naam', ph: 'Artiest en titel', param: 'q' },
  };
  let mode = 'barcode';
  let lastBarcode = '';
  const input = h('input', { type: 'text', inputmode: 'search', autocomplete: 'off', 'aria-label': 'Zoekterm' });
  const results = h('div');
  const tools = h('div', { class: 'row' });
  const tabs = h('div', { class: 'tabs', role: 'tablist' });

  function drawModes() {
    tabs.replaceChildren(...Object.entries(modes).map(([k, m]) =>
      h('button', { class: 'chip', type: 'button', role: 'tab', 'aria-pressed': String(k === mode), onclick: () => { mode = k; drawModes(); input.focus(); } }, m.label)));
    input.placeholder = modes[mode].ph;
    input.inputMode = mode === 'barcode' ? 'numeric' : 'search';
    const photo = h('input', { type: 'file', accept: 'image/*', capture: 'environment', hidden: true, onchange: async (ev) => {
      const f = ev.target.files[0];
      if (!f) return;
      try {
        const code = await decodeFile(f);
        code ? useBarcode(code) : toast('Geen barcode gevonden. Probeer een scherpere, goed belichte foto.', true);
      } catch (e) { fail(e); }
      ev.target.value = '';
    } });
    tools.replaceChildren(...(mode === 'barcode' ? [
      h('button', { class: 'btn ghost', type: 'button', onclick: async () => {
        try { const c = await scanWithCamera(); if (c) useBarcode(c); } catch (e) { fail(e); }
      } }, 'Scan met camera'),
      h('button', { class: 'btn ghost', type: 'button', onclick: () => photo.click() }, 'Foto van barcode'),
      photo] : []));
  }

  function useBarcode(code) {
    mode = 'barcode'; drawModes();
    input.value = code; lastBarcode = code;
    search();
  }

  async function search(ev) {
    ev && ev.preventDefault();
    const v = input.value.trim();
    if (!v) return;
    if (mode === 'barcode') lastBarcode = v;
    results.replaceChildren(h('p', { class: 'muted' }, 'Zoeken op Discogs…'));
    try {
      const hits = await api('/discogs/search?' + new URLSearchParams({ [modes[mode].param]: v }));
      results.replaceChildren(hits.length
        ? h('div', null, hits.map(hitRow))
        : h('p', null, 'Niets gevonden. Probeer een ander zoekveld, bijvoorbeeld het catalogusnummer of de naam.'));
    } catch (e) { results.replaceChildren(); fail(e); }
  }

  function hitRow(hit) {
    const guess = /\bCD\b/.test(hit.formats) ? 'CD' : /Vinyl|LP/.test(hit.formats) ? 'LP' : /File|MP3/.test(hit.formats) ? 'Digital' : '';
    const acts = h('div', { class: 'acts' });
    const addBtn = (m, label) => h('button', { class: 'btn' + (guess === m ? '' : ' ghost'), type: 'button', onclick: async (ev) => {
      acts.querySelectorAll('button').forEach((b) => (b.disabled = true));
      try {
        const r = await api('/releases', { method: 'POST', body: JSON.stringify({ discogs_id: hit.id, medium: m, barcode: mode === 'barcode' ? lastBarcode : '' }) });
        toast('Toegevoegd: ' + r.title);
        acts.replaceChildren(h('a', { class: 'btn ghost', href: '#/release/' + r.id }, 'Bekijk in collectie'));
      } catch (e) {
        fail(e);
        acts.querySelectorAll('button').forEach((b) => (b.disabled = false));
      }
    } }, '+ ' + label);
    acts.append(addBtn('CD', 'CD'), addBtn('LP', 'LP'), addBtn('Digital', 'MP3'));
    const thumb = hit.thumb
      ? h('img', { src: '/api/discogs/img?url=' + encodeURIComponent(hit.thumb), alt: '', loading: 'lazy' })
      : h('div', { class: 'nocover' });
    return h('div', { class: 'hit' }, thumb,
      h('div', null, h('b', null, hit.title),
        h('small', null, [hit.formats, hit.year, hit.country].filter(Boolean).join(', ')),
        h('small', null, [hit.label, hit.catno].filter(Boolean).join(', '))),
      acts);
  }

  app.replaceChildren(
    h('h2', null, 'Toevoegen'),
    h('p', { class: 'muted' }, 'Zoek de uitgave op Discogs en kies het medium dat je bezit.'),
    tabs,
    h('form', { class: 'stack', onsubmit: search },
      input, h('div', { class: 'row' }, h('button', { class: 'btn', type: 'submit' }, 'Zoeken'), tools)),
    results);
  drawModes();
  input.focus();
}

/* ---------- router ---------- */
function route() {
  const path = location.hash.replace(/^#\/?/, '');
  const [first, arg] = path.split('/');
  const key = first === 'release' || first === 'export' ? 'collectie' : first || 'home';
  document.querySelectorAll('nav a').forEach((a) => a.dataset.r === key ? a.setAttribute('aria-current', 'page') : a.removeAttribute('aria-current'));
  window.scrollTo(0, 0);
  if (first === 'collectie') viewCollection();
  else if (first === 'toevoegen') viewAdd();
  else if (first === 'export') viewExport();
  else if (first === 'release' && arg) viewRelease(arg);
  else viewHome();
}
addEventListener('hashchange', route);
route();
