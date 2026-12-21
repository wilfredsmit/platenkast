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

const API = '/api/v1';
/* Elke wijziging heeft deze header nodig; een andere site kan hem niet meesturen. */
const EIGEN = { 'X-Platenkast': '1' };
const JSON_KOP = { ...EIGEN, 'Content-Type': 'application/json' };

/* Statusregel onderaan: alleen zichtbaar zolang de server of de database een storing heeft. */
const ONBEREIKBAAR = 'Platenkast is niet bereikbaar. Controleer je verbinding en of de server draait.';
let controle = null;
function controleer() {
  controle ||= (async () => {
    let storing = '';
    try {
      const r = await fetch('/api/health', { cache: 'no-store' });
      if (!r.ok) storing = (await r.json().catch(() => ({}))).error || ONBEREIKBAAR;
    } catch { storing = ONBEREIKBAAR; }
    const el = document.getElementById('storing');
    if (el.textContent !== storing) el.textContent = storing;
    el.hidden = !storing;
    controle = null;
  })();
}
setInterval(() => { if (!document.hidden) controleer(); }, 60_000);
document.addEventListener('visibilitychange', () => { if (!document.hidden) controleer(); });

async function api(path, opts = {}) {
  let r;
  try {
    r = await fetch(API + path, { ...opts, headers: typeof opts.body === 'string' ? JSON_KOP : EIGEN });
  } catch {
    controleer();
    throw new Error(ONBEREIKBAAR);
  }
  if (!r.ok) {
    if (r.status >= 500) controleer();
    let msg = 'De server gaf fout ' + r.status, code;
    try { ({ error: msg = msg, code } = await r.json()); } catch { /* geen JSON, bijvoorbeeld van een proxy */ }
    if (code === 'niet_ingelogd') {
      viewLogin(true);
      return new Promise(() => {}); // het scherm eronder is weg; na het inloggen wordt de pagina opnieuw geladen
    }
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

const SHORT = { CD: 'CD', LP: 'LP', Digital: 'MP3', Overig: 'Overig' };
const svg = (cls, box, inner) => {
  const t = document.createElement('template');
  t.innerHTML = `<svg class="${cls}" viewBox="${box}" aria-hidden="true">${inner}</svg>`;
  return t.content.firstChild;
};
const store = {
  get(k) { try { return localStorage.getItem(k); } catch { return null; } },
  set(k, v) { try { localStorage.setItem(k, v); } catch { /* opslag uit of vol */ } },
};

/* Onthoudt bij de huidige pagina in de geschiedenis waar je was, zodat teruggaan je daar weer brengt. */
history.scrollRestoration = 'manual';
function onthoud(data, url) {
  // Browsers begrenzen het aantal aanroepen; dan mist hooguit de laatste stand.
  try { history.replaceState({ ...history.state, ...data }, '', url); } catch { /* volgende keer weer */ }
}

/* ---------- kleur uit de hoes ---------- */
const INK = [23, 32, 58], WHITE = [255, 255, 255];
const NO_COVER = [[35, 64, 200], [207, 58, 28], [255, 210, 74], [158, 220, 192], [247, 175, 203], [169, 211, 245], [20, 87, 63], [201, 188, 245]];
const css = (c) => 'rgb(' + c.map(Math.round).join(',') + ')';
function luminance(c) {
  const [r, g, b] = c.map((v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}
/* Achtergrond plus een tekstkleur die er altijd leesbaar op is (minstens 4,5:1). */
function scheme(c) {
  if (luminance(c) > 0.86) c = c.map((v) => v * 0.92); // bijna wit valt weg tegen de pagina
  if (contrast(c, INK) >= 4.5) return { bg: css(c), fg: css(INK) };
  while (contrast(c, WHITE) < 4.5) c = c.map((v) => v * 0.95);
  return { bg: css(c), fg: '#fff' };
}
/* De meest voorkomende kleur, waarbij kleurige vlakken zwaarder tellen dan grijs, zwart en wit. */
function dominant(img) {
  const n = 32, cv = h('canvas', { width: n, height: n });
  const cx = cv.getContext('2d', { willReadFrequently: true });
  cx.drawImage(img, 0, 0, n, n);
  const px = cx.getImageData(0, 0, n, n).data, bins = new Map();
  for (let i = 0; i < px.length; i += 4) {
    const c = [px[i], px[i + 1], px[i + 2]];
    const w = 0.15 + (Math.max(...c) - Math.min(...c)) / 255;
    const key = (c[0] >> 5) * 64 + (c[1] >> 5) * 8 + (c[2] >> 5);
    const b = bins.get(key) || [0, 0, 0, 0];
    c.forEach((v, k) => (b[k] += v * w));
    b[3] += w;
    bins.set(key, b);
  }
  const top = [...bins.values()].reduce((a, b) => (b[3] > a[3] ? b : a));
  return top.slice(0, 3).map((v) => v / top[3]);
}
const colors = new Map();
function colorOf(r) {
  if (!r.cover) {
    const n = [...(r.artist + r.title)].reduce((a, ch) => (a * 31 + ch.codePointAt(0)) >>> 0, 7);
    return Promise.resolve(scheme(NO_COVER[n % NO_COVER.length]));
  }
  if (!colors.has(r.cover)) {
    colors.set(r.cover, new Promise((ok) => {
      const img = new Image();
      img.onload = () => { try { ok(scheme(dominant(img))); } catch { ok(scheme([217, 224, 235])); } };
      img.onerror = () => ok(scheme([217, 224, 235]));
      img.src = coverUrl(r);
    }));
  }
  return colors.get(r.cover);
}
const paint = (el, r) => colorOf(r).then((c) => { el.style.setProperty('--c', c.bg); el.style.setProperty('--f', c.fg); });
/* Kleur van het menu en de band bovenaan; zonder argument terug naar wit. */
function setBand(c) {
  const s = document.documentElement.style;
  if (c) { s.setProperty('--band', c.bg); s.setProperty('--band-fg', c.fg); }
  else { s.removeProperty('--band'); s.removeProperty('--band-fg'); }
  themeColor();
}
/* De balk van de browser krijgt dezelfde kleur als de bovenkant van de pagina. */
function themeColor() {
  const s = getComputedStyle(document.documentElement);
  document.querySelector('meta[name=theme-color]').content = (s.getPropertyValue('--band') || s.getPropertyValue('--bg')).trim();
}

/* ---------- licht en donker ---------- */
{
  const knoppen = document.querySelectorAll('#thema button');
  let keuze = thema.keuze();
  const toon = () => {
    thema.toepassen(keuze);
    knoppen.forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.v === keuze)));
    themeColor();
  };
  knoppen.forEach((b) => b.addEventListener('click', () => { keuze = b.dataset.v; store.set('thema', keuze); toon(); }));
  thema.systeem.addEventListener('change', toon); // telt alleen bij Automatisch
  toon();
}

const coverUrl = (r) => '/covers/' + encodeURIComponent(r.cover);
function coverEl(r) {
  if (r.cover) return h('img', { src: coverUrl(r), alt: 'Hoes van ' + r.title, loading: 'lazy', class: 'cover' });
  const e = h('div', { class: 'cover nocover' }, r.title);
  paint(e, r);
  return e;
}
const DISC = {
  LP: ['#0e1426', '#3a4460', '#ffd24a'],
  CD: ['#dce3ec', '#b4c0d0', '#f7f9fc'],
};
function sleeve(r) {
  const d = DISC[r.medium];
  return h('div', { class: 'sleeve' + (d ? '' : ' plain') },
    d && svg('disc', '0 0 100 100', `<circle cx="50" cy="50" r="50" fill="${d[0]}"/><g fill="none" stroke="${d[1]}" stroke-width=".5">`
      + [45, 38, 31, 24].map((x) => `<circle cx="50" cy="50" r="${x}"/>`).join('')
      + `</g><circle cx="50" cy="50" r="16" fill="${d[2]}"/><circle cx="50" cy="50" r="2" fill="${d[0]}"/>`),
    coverEl(r));
}
const facts = (r) => [r.year, r.label, r.catno, r.country].filter(Boolean).join(', ');
const card = (r) =>
  h('a', { class: 'card', href: '#/release/' + r.id, title: r.artist + ', ' + r.title },
    coverEl(r),
    h('div', { class: 'line' }, h('b', null, r.title), h('span', { class: 'med' }, SHORT[r.medium] || r.medium)),
    h('div', { class: 'sub' }, r.artist));
/* Een rug: knop op de startpagina, link in de collectie. De kleur volgt zodra de rug in beeld komt. */
const inView = new IntersectionObserver((es) => es.forEach((e) => {
  if (!e.isIntersecting) return;
  inView.unobserve(e.target);
  paint(e.target, e.target.release);
}), { rootMargin: '200px' });
function spine(r, onclick) {
  const name = r.artist + ', ' + r.title + ' (' + (SHORT[r.medium] || r.medium) + ')';
  const attrs = { class: 'spine m-' + r.medium, 'aria-label': name, title: name };
  const e = onclick
    ? h('button', { ...attrs, type: 'button', 'data-id': r.id, onclick }, h('span', null, r.title))
    : h('a', { ...attrs, href: '#/release/' + r.id }, h('span', null, r.title));
  e.release = r;
  inView.observe(e);
  return e;
}
const tracklist = (tracks, r) =>
  h('ol', { class: 'tracks' }, tracks.map((t) =>
    h('li', null,
      h('span', { class: 'pos' }, t.position),
      h('span', { class: 't' }, t.title, t.artist ? ' – ' + t.artist : null),
      h('span', { class: 'dur' }, t.duration),
      r && speelknop(t, r))));
/* De naam van de artiest, met een link per artiest die Discogs kent. "Various" krijgt geen pagina. */
const VARIOUS = 194;
function artiestLinks(r) {
  const out = [];
  let rest = r.artist;
  for (const a of (r.artiesten || []).filter((a) => a.id !== VARIOUS)) {
    const i = rest.indexOf(a.naam);
    if (i < 0) continue;
    out.push(rest.slice(0, i), h('a', { href: '#/artiest/' + a.id }, a.naam));
    rest = rest.slice(i + a.naam.length);
  }
  return [...out, rest];
}
const heading = (r) => [
  h('div', null,
    h('p', { class: 'artist' }, artiestLinks(r)),
    h('h1', { class: r.title.length > 28 ? 'long' : null }, r.title)),
  h('p', null, h('strong', null, SHORT[r.medium] || r.medium), facts(r) ? ', ' + facts(r) : null)];

/* ---------- Apple Music ---------- */
/* De speler staat buiten #app, zodat de muziek doorspeelt terwijl je verder bladert. */
let speelt = null; // ID van het nummer of album in de speler
function sluitSpeler() {
  const el = document.getElementById('speler');
  el.hidden = true;
  el.replaceChildren();
  speelt = null;
  document.body.classList.remove('speelt');
  merkSpelend();
}
function merkSpelend() {
  document.querySelectorAll('[data-apple]').forEach((b) => b.setAttribute('aria-pressed', String(Number(b.dataset.apple) === speelt)));
}
/* `url` komt van de server: een nummer (met ?i=) of een heel album. */
function speel(id, url, titel) {
  const bron = new URL(url), album = !bron.searchParams.has('i');
  bron.host = 'embed.music.apple.com';
  bron.searchParams.set('theme', document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light');
  // Steeds een nieuw kader: een ander adres in hetzelfde kader zou de terugknop van de browser in de war brengen.
  const kader = h('iframe', { src: bron.href, title: 'Apple Music: ' + titel, class: album ? 'album' : null, allow: 'autoplay *; encrypted-media *; clipboard-write',
    sandbox: 'allow-forms allow-popups allow-same-origin allow-scripts allow-storage-access-by-user-activation allow-top-navigation-by-user-activation' });
  const el = document.getElementById('speler');
  el.replaceChildren(h('div', { class: 'balk' },
    h('a', { href: url, target: '_blank', rel: 'noopener' }, 'Open in Apple Music'),
    h('button', { class: 'btn small ghost', type: 'button', onclick: sluitSpeler }, 'Sluiten')),
  window.isSecureContext ? '' : h('p', null, 'Hele nummers spelen alleen via je https-adres. Hier hoor je hooguit een fragment.'), kader);
  el.hidden = false;
  document.body.classList.add('speelt');
  speelt = id;
  merkSpelend();
}
const speelknop = (t, r) => t.apple
  ? h('button', { class: 'speel', type: 'button', 'aria-label': t.title + ' afspelen', title: 'Afspelen met Apple Music', 'data-apple': t.apple.id,
    'aria-pressed': String(t.apple.id === speelt), onclick: () => speel(t.apple.id, t.apple.url, t.title) }, svg('', '0 0 24 24', '<path d="M8 5v14l11-7z"/>'))
  : h('span', { class: 'speel', title: r.apple ? 'Niet gevonden op Apple Music' : null });
const nummers = (n) => n + (n === 1 ? ' nummer' : ' nummers');

/* De nummers van een album, met daarboven wat er op Apple Music is gevonden. */
function nummerDeel(r) {
  const lijst = h('div', { class: 'full' });
  const stand = h('div', { class: 'full apple', 'aria-live': 'polite' });
  const pad = '/releases/' + r.id + '/apple';
  let kiest = false, aan = true;
  const el = h('section', { class: 'wide stack' }, h('h2', null, 'Nummers'), stand, lijst);

  function neem(v) { r.apple = v.apple; r.tracks = v.tracks || []; teken(); }
  const knop = (tekst, cls, doe) => h('button', { class: 'btn small ' + cls, type: 'button', onclick: async (ev) => {
    const b = ev.currentTarget;
    b.disabled = true;
    try { await doe(); } catch (e) { fail(e); }
    b.disabled = false;
  } }, tekst);
  const stuur = (method, body) => api(pad, { method, body: body && JSON.stringify(body) });
  const kies = (album_id) => async () => { const v = await stuur('PUT', { album_id }); kiest = false; neem(v); };

  function keuze() {
    const input = h('input', { type: 'text', id: 'applezoek', autocomplete: 'off', placeholder: 'Artiest en titel, of plak een link' });
    const uit = h('div', { class: 'hits' });
    async function zoek(ev) {
      ev?.preventDefault();
      uit.replaceChildren(h('p', { class: 'muted' }, 'Zoeken op Apple Music…'));
      try {
        const v = await api(pad + '?' + new URLSearchParams({ q: input.value.trim() }));
        uit.replaceChildren(...v.length ? v.map((k) => h('div', { class: 'hit' },
          h('div', { class: 'what' }, h('b', null, k.titel), h('small', null, [k.artiest, k.jaar, nummers(k.aantal)].filter(Boolean).join(', ')),
            h('a', { href: k.url, target: '_blank', rel: 'noopener' }, 'Bekijk op Apple Music')),
          h('div', { class: 'acts' }, knop('Kies', '', kies(k.album_id))))) : [h('p', null, 'Niets gevonden. Probeer minder of andere woorden.')]);
      } catch (e) { uit.replaceChildren(); fail(e); }
    }
    zoek();
    return h('div', { class: 'panel' },
      h('form', { class: 'ask', onsubmit: zoek }, h('div', { class: 'field' }, h('label', { for: 'applezoek' }, 'Album op Apple Music'), input),
        h('button', { class: 'btn', type: 'submit' }, 'Zoeken')), uit,
      h('div', { class: 'row' },
        r.apple && r.apple.stand !== 'niets' && knop('Niet koppelen', 'ghost', async () => { const v = await stuur('DELETE'); kiest = false; neem(v); }),
        knop('Annuleren', 'ghost', async () => { kiest = false; teken(); })));
  }

  function teken() {
    const a = r.apple, n = r.tracks.filter((t) => t.apple).length;
    const anders = (tekst) => knop(tekst, 'ghost', async () => { kiest = true; teken(); });
    const album = (cls) => a.url && knop('Speel album', cls, async () => speel(a.album_id, a.url, a.titel));
    const deel = n + ' van de ' + nummers(r.tracks.length);
    stand.replaceChildren(...(!aan && !a ? [] : kiest ? [keuze()]
      : !a ? [h('p', { class: 'muted' }, 'Wordt nog opgezocht op Apple Music.')]
      : a.stand === 'controleren' ? [h('div', { class: 'panel' },
        h('p', null, 'Is dit hetzelfde album op Apple Music? ', h('b', null, a.titel), ' van ' + a.artiest + (r.tracks.length ? '. Gevonden: ' + deel + '.' : '.')),
        h('div', { class: 'row' }, knop('Ja, klopt', '', kies(a.album_id)), anders('Ander album'), album('ghost')))]
      : a.stand === 'gevonden' ? [h('div', { class: 'row' }, album(''), anders('Koppeling wijzigen'),
        n < r.tracks.length && h('span', { class: 'muted' }, deel + ' gevonden'))]
      : [h('div', { class: 'row' }, h('span', { class: 'muted' }, n ? 'Album niet gevonden op Apple Music, wel ' + deel + '.' : 'Niet gevonden op Apple Music.'), anders('Zelf zoeken'))]));
    lijst.replaceChildren(r.tracks.length ? tracklist(r.tracks, a && r) : h('p', { class: 'muted' }, 'Van deze uitgave zijn geen nummers bekend.'));
  }
  teken();
  (async () => {
    if (r.apple) return;
    try { aan = (await api('/apple')).aan; } catch { return; }
    if (!aan) return teken();
    while (!r.apple) {
      await new Promise((ok) => setTimeout(ok, 4000));
      if (!el.isConnected) return;
      if (document.hidden || kiest) continue;
      try { const v = await api('/releases/' + r.id); if (v.apple && !r.apple && !kiest) neem(v); } catch { /* volgende keer weer */ }
    }
  })();
  return el;
}

/* Voortgang van het opzoeken, en wat je zelf kunt nakijken. */
async function viewApple() {
  const box = h('div', { class: 'stack' });
  app.replaceChildren(h('div', { class: 'page' },
    h('div', { class: 'title' }, h('h1', null, 'Apple Music')), box));
  let vorige = '';
  while (box.isConnected) {
    if (!document.hidden) {
      try {
        const d = await api('/apple'), tekst = JSON.stringify(d);
        if (tekst !== vorige) { vorige = tekst; teken(d); }
      } catch (e) { if (!vorige) box.replaceChildren(h('p', null, e.message)); }
    }
    await new Promise((ok) => setTimeout(ok, 5000));
  }
  function teken(d) {
    if (!d.aan) return box.replaceChildren(h('p', null, 'De koppeling met Apple Music staat uit op de server.'));
    const wacht = d.albums - d.gevonden - d.controleren - d.niets;
    const groep = (stand, kop, uitleg) => {
      const v = d.nakijken.filter((i) => i.stand === stand);
      return v.length ? h('section', { class: 'full' }, h('h2', null, kop + ' (' + v.length + ')'), h('p', { class: 'muted' }, uitleg),
        h('ul', { class: 'nakijken' }, v.map((i) => h('li', null,
          h('a', { href: '#/release/' + i.id }, i.title), h('span', null, i.artist + ' (' + (SHORT[i.medium] || i.medium) + ')'),
          h('span', { class: 'muted' }, i.nummers_gevonden + ' van ' + nummers(i.nummers)))))) : '';
    };
    box.replaceChildren(
      h('p', null, h('b', null, d.nummers_gevonden), ' van de ' + nummers(d.nummers) + ' kun je afspelen. ' + d.gevonden + ' van de ' + albums(d.albums) + ' gevonden.'),
      d.fout ? h('p', { class: 'error' }, d.fout + '. Het opzoeken gaat vanzelf verder.')
        : wacht || d.los ? h('p', { class: 'muted' }, 'Opzoeken is bezig: nog ' + (wacht ? albums(wacht) : 'losse nummers van ' + albums(d.los)) + '. Je kunt deze pagina gewoon verlaten.')
        : h('p', { class: 'muted' }, 'Alles is opgezocht. Nieuwe platen volgen vanzelf.'),
      groep('controleren', 'Controleren', 'Deze lijken erop, maar niet genoeg om zeker te zijn. Open het album om te bevestigen.'),
      groep('niets', 'Album niet gevonden', 'Niet alles staat op Apple Music. Losse nummers kunnen wel gevonden zijn.'));
  }
}

/* ---------- start ---------- */
async function viewHome() {
  const box = h('section', { class: 'band' });
  const terug = history.state?.plaat;
  let current = null, turn = 0;
  const list = listView(false, (r) => show('/releases/' + r.id, true), () => current);
  async function show(path, scroll) {
    const mine = ++turn;
    try {
      const r = await api(path);
      const c = r && await colorOf(r);
      if (mine !== turn || !box.isConnected) return;
      if (!r) {
        list.hidden = true;
        setBand(null);
        box.replaceChildren(h('div', { class: 'stack' },
          h('h1', null, 'Je collectie is nog leeg'),
          h('a', { class: 'btn', href: '#/toevoegen' }, 'Voeg je eerste plaat toe'),
          h('a', { href: '#/export' }, 'Of importeer een eerdere export')));
        return;
      }
      r.tracks ||= []; // de server laat een lege lijst weg
      current = r.id;
      onthoud({ plaat: r.id });
      setBand(c);
      const more = r.tracks.length > 8;
      box.replaceChildren(h('div', { class: 'featured' }, sleeve(r),
        h('div', { class: 'info' }, h('p', { class: 'uitgelicht' }, 'Uitgelicht'), heading(r),
          r.tracks.length ? tracklist(r.tracks.slice(0, 8)) : null,
          h('div', { class: 'row' },
            h('a', { class: 'btn', href: '#/release/' + r.id }, more ? 'Bekijk alle ' + r.tracks.length + ' nummers' : 'Bekijk album'),
            h('button', { class: 'btn ghost', type: 'button', onclick: () => show('/random') }, 'Andere plaat')))));
      list.mark();
      if (scroll) scrollTo({ top: 0, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
    } catch (e) {
      if (path === '/releases/' + terug && !current) show('/random'); // intussen verwijderd
      else fail(e);
    }
  }
  app.replaceChildren(box, list);
  list.boven = show(terug ? '/releases/' + terug : '/random');
}

/* ---------- lijst met zoeken (start + collectie) ---------- */
const SORT = [['', 'Artiest'], ['titel', 'Titel'], ['nieuw', 'Laatst toegevoegd'], ['jaar', 'Jaar, oudste eerst'], ['jaar-af', 'Jaar, nieuwste eerst']];
const uitgaven = (n) => n + (n === 1 ? ' uitgave' : ' uitgaven');

/* Knoppen om de hoezen groter en kleiner te maken. Elke stap is precies één hoes per rij minder of meer.
   Bewaard wordt de breedte van een hoes, zodat de rij zich blijft aanpassen aan het scherm. */
function hoesformaat(grid, zichtbaar) {
  const GAP = 20, MIN = 72, MAX = 600; // GAP is gelijk aan de tussenruimte van .grid
  const zet = (px) => grid.style.setProperty('--hoes', `min(${px}px,100%)`);
  const breedte = (n) => Math.floor((grid.clientWidth + GAP) / n - GAP);
  const perRij = () => getComputedStyle(grid).gridTemplateColumns.split(' ').length;
  const kan = (n) => n >= 1 && breedte(n) >= MIN && breedte(n) <= MAX;
  const knop = (naam, stap, pad) => h('button', { type: 'button', 'aria-label': naam, title: naam, 'data-stap': stap, onclick: () => {
    const n = perRij() + stap;
    if (!kan(n)) return;
    zet(breedte(n));
    store.set('hoesbreedte', breedte(n));
    el.bij();
  } }, svg('', '0 0 24 24', `<path d="${pad}"/>`));
  const el = h('div', { class: 'switch maat', role: 'group', 'aria-label': 'Grootte van de hoezen' },
    knop('Hoezen kleiner', 1, 'M5 12h14'), knop('Hoezen groter', -1, 'M12 5v14M5 12h14'));
  el.bij = () => {
    el.hidden = !zichtbaar();
    if (el.hidden || !grid.clientWidth) return;
    const n = perRij();
    el.querySelectorAll('button').forEach((b) => b.setAttribute('aria-disabled', String(!kan(n + Number(b.dataset.stap)))));
  };
  const px = Number(store.get('hoesbreedte'));
  if (px >= MIN && px <= MAX) zet(px);
  el.hidden = !zichtbaar();
  new ResizeObserver(el.bij).observe(grid);
  return el;
}

/* all: de collectiepagina met hoezen of ruggen. Anders: de plank op de startpagina, waar `pick` een plaat uitlicht. */
function listView(all, pick, current) {
  const PAGE = 48;
  const was = history.state?.lijst || {}; // gevuld als je terugkomt op deze pagina
  const vraag = new URLSearchParams(all ? location.hash.split('?')[1] : was.vraag);
  const st = { q: vraag.get('q') || '', medium: MEDIA_LABEL[vraag.get('medium')] ? vraag.get('medium') : '',
    sort: SORT.some(([v]) => v === vraag.get('sort')) ? vraag.get('sort') : '', total: 0, items: [], busy: false, turn: 0 };
  let hier = location.hash, klaar = false;
  let ruggen = all && store.get('weergave') === 'ruggen';
  const input = h('input', { type: 'search', placeholder: 'Artiest, titel, label of nummer', autocomplete: 'off', 'aria-label': 'Zoeken in je collectie' });
  input.value = st.q;
  const info = h('p', { class: 'muted', role: 'status' });
  const body = h('div');
  /* Alleen zichtbaar als laden mislukt; normaal komt de volgende lading vanzelf bij het scrollen. */
  let opnieuw = false;
  const more = h('button', { class: 'btn ghost', type: 'button', hidden: true, onclick: () => load(opnieuw) }, 'Opnieuw proberen');
  const bezig = h('p', { class: 'muted', hidden: true }, 'Laden…');
  const onder = h('div', null, bezig, more);
  const end = h('span', { class: 'end' });
  const nearEnd = new IntersectionObserver((es) => { if (es.some((e) => e.isIntersecting)) load(false); },
    all ? { rootMargin: '0px 0px 1500px' } : { root: body, rootMargin: '0px 600px' }); // ruim voordat het einde in beeld is

  const chips = h('div', { class: 'chips filter', role: 'group', 'aria-label': 'Filter op medium' });
  async function drawChips() {
    const opts = [['', 'Alles'], ['LP', 'LP'], ['CD', 'CD'], ['Digital', 'MP3'], ['Overig', 'Overig']];
    try {
      const n = await Promise.all(opts.map(([v]) => api('/releases?' + new URLSearchParams({ medium: v, limit: 1 })).then((d) => d.total)));
      chips.replaceChildren(...opts.map(([v, l], i) => v === 'Overig' && !n[i] ? '' :
        h('button', { class: 'chip', type: 'button', 'aria-pressed': String(v === st.medium), onclick: (ev) => {
          st.medium = v;
          chips.querySelectorAll('.chip').forEach((c) => c.setAttribute('aria-pressed', String(c === ev.currentTarget)));
          load(true);
          bewaar();
        } }, l + ' ', h('span', null, n[i]))));
    } catch (e) { fail(e); }
  }

  const views = all && h('div', { class: 'switch', role: 'group', 'aria-label': 'Weergave' },
    [[false, 'Hoezen'], [true, 'Ruggen']].map(([v, l]) =>
      h('button', { type: 'button', 'aria-pressed': String(v === ruggen), onclick: (ev) => {
        ruggen = v;
        store.set('weergave', v ? 'ruggen' : 'hoezen');
        views.querySelectorAll('button').forEach((b) => b.setAttribute('aria-pressed', String(b === ev.currentTarget)));
        body.replaceChildren();
        draw(st.items);
        formaat.bij();
      } }, l)));

  const formaat = all && hoesformaat(body, () => !ruggen);

  const sorteer = all && h('label', { class: 'sort' }, 'Sorteer op',
    h('select', { onchange: (ev) => { st.sort = ev.currentTarget.value; load(true); bewaar(); } },
      SORT.map(([v, l]) => h('option', { value: v, selected: v === st.sort }, l))));

  /* Zoekopdracht in het adres, de plek op de pagina in de geschiedenis. */
  function bewaar() {
    if (!klaar || !wrap.isConnected || location.hash !== hier) return; // je bent al ergens anders
    const p = new URLSearchParams(Object.entries({ q: st.q, medium: st.medium, sort: st.sort }).filter(([, v]) => v)).toString();
    if (all) hier = '#/collectie' + (p ? '?' + p : '');
    onthoud({ lijst: { vraag: p, n: st.items.length, y: scrollY, x: body.scrollLeft } }, hier || undefined);
  }

  function draw(items) {
    body.className = all ? (ruggen ? 'shelves' : 'grid') : 'shelf';
    if (all) body.append(...items.map((r) => (ruggen ? spine(r) : card(r))));
    else {
      end.remove();
      body.append(...items.map((r) => spine(r, () => pick(r))), end);
      mark();
    }
  }
  function mark() {
    body.querySelectorAll('.spine').forEach((e) => e.setAttribute('aria-pressed', String(e.release.id === current())));
  }

  async function load(reset, aantal = PAGE) {
    if (!reset && (st.busy || st.items.length >= st.total)) return;
    const mine = reset ? ++st.turn : st.turn;
    st.busy = true;
    more.hidden = true;
    bezig.hidden = reset;
    nearEnd.disconnect();
    try {
      const d = await api('/releases?' + new URLSearchParams({ q: st.q, medium: st.medium, sort: st.sort, limit: aantal, offset: reset ? 0 : st.items.length }));
      if (mine !== st.turn) return; // er is intussen een nieuwe zoekopdracht gestart
      if (reset) { st.items = []; body.replaceChildren(); body.scrollLeft = 0; }
      st.items.push(...d.items);
      st.total = d.total;
      draw(d.items);
      info.textContent = st.total ? (all || st.q ? uitgaven(st.total) : '')
        : st.q || st.medium ? 'Niets gevonden. Pas je zoekwoord of filter aan.' : 'Nog niets in je collectie.';
      // Opnieuw waarnemen: is het einde nog steeds dichtbij, dan komt de volgende lading er meteen bij.
      if (st.items.length < st.total) nearEnd.observe(all ? onder : end);
    } catch (e) {
      // Niet vanzelf opnieuw proberen, anders blijft de pagina het bij een storing eindeloos doen.
      if (mine === st.turn) { fail(e); opnieuw = reset; more.hidden = false; }
    } finally {
      if (mine === st.turn) { st.busy = false; bezig.hidden = true; }
    }
  }
  let t;
  input.addEventListener('input', () => {
    clearTimeout(t);
    t = setTimeout(() => { if (wrap.isConnected) { st.q = input.value.trim(); load(true); bewaar(); } }, 250);
  });
  const wrap = h('section', { class: 'page', 'aria-label': all ? null : 'In de kast' },
    all ? h('div', { class: 'title' }, h('h1', null, 'Collectie')) : null,
    h('div', { class: 'tools' },
      h('label', { class: 'searchbox' }, svg('', '0 0 24 24', '<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5L21 21"/>'), input),
      chips, sorteer, views, formaat),
    info, body, onder);
  wrap.mark = mark;
  const chipsKlaar = drawChips();
  (async () => {
    await load(true, Math.min(Math.max(was.n || 0, PAGE), 200));
    while (wrap.isConnected && st.items.length < Math.min(was.n || 0, st.total)) {
      const n = st.items.length;
      await load(false, 200);
      if (st.items.length === n) break;
    }
    await chipsKlaar; // de filterknoppen schuiven de lijst omlaag
    // Op de startpagina bepaalt de uitgelichte plaat de hoogte; wacht tot die er staat.
    if (!all && was.y) await wrap.boven;
    if (!wrap.isConnected || location.hash !== hier) return;
    if (was.x) body.scrollLeft = was.x;
    if (was.y) scrollTo(0, was.y);
    klaar = true;
    let s;
    const later = () => { clearTimeout(s); s = setTimeout(bewaar, 150); };
    const opScroll = () => (wrap.isConnected ? later() : removeEventListener('scroll', opScroll));
    addEventListener('scroll', opScroll, { passive: true });
    body.addEventListener('scroll', later, { passive: true });
    wrap.addEventListener('click', bewaar, true);
    bewaar();
  })();
  return wrap;
}

function viewCollection() {
  app.replaceChildren(listView(true));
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
    if (sel.length) link.setAttribute('href', API + '/export?media=' + sel.join(','));
    else link.removeAttribute('href');
    link.setAttribute('aria-disabled', String(!sel.length));
  }
  async function counts() {
    try {
      await Promise.all(boxes.map(async (b) => {
        const { total } = await api('/releases?' + new URLSearchParams({ medium: b.v, limit: 1 }));
        b.n.textContent = total;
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
  const pick = h('button', { class: 'btn ghost', type: 'button', onclick: () => file.click() }, 'Kies exportbestand');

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

  /* automatische back-ups */
  const kopie = h('section', { class: 'backups' });
  api('/backups').then((b) => {
    const dag = (d) => new Date(d + 'T12:00').toLocaleDateString('nl-NL', { day: 'numeric', month: 'long', year: 'numeric' });
    const mb = (n) => (n / 1e6).toLocaleString('nl-NL', { maximumFractionDigits: 1, minimumFractionDigits: 1 }) + ' MB';
    kopie.replaceChildren(...[h('h2', null, 'Automatische back-ups'),
      h('p', { class: 'muted' }, b.aan
        ? 'Elke nacht, als er iets is gewijzigd. De laatste ' + b.bewaar + ' blijven bewaard. Terugzetten doe je met Importeren.'
        : 'Automatische back-ups staan uit op de server.'),
      b.fout && h('p', { class: 'error' }, 'De laatste back-up is mislukt: ' + b.fout),
      b.bestanden.length ? h('ul', null, b.bestanden.map((f) => h('li', null,
        h('a', { href: API + '/backups/' + f.naam, download: true }, dag(f.datum)), h('span', { class: 'muted' }, mb(f.bytes)))))
        : b.aan && !b.fout && h('p', null, 'Er is nog geen back-up gemaakt.')].filter(Boolean));
  }).catch(fail);

  app.replaceChildren(h('div', { class: 'page' },
    h('div', { class: 'title' }, h('h1', null, 'Export en import')),
    h('div', { class: 'cols' },
      h('section', null,
        h('h2', null, 'Exporteren'),
        h('p', { class: 'muted' }, 'Je krijgt één zip-bestand met alle gegevens, notities, nummers en hoezen.'),
        h('div', { class: 'checks', role: 'group', 'aria-label': 'Wat wil je exporteren?' }, boxes.map((b) => b.el)),
        link),
      h('section', null,
        h('h2', null, 'Importeren'),
        h('p', { class: 'muted uitleg' }, 'Kies een eerder gemaakte export. Je ziet eerst wat erin staat; daarna bevestig je.'),
        pick, file, out)),
    kopie));
  update();
  counts();
}

/* ---------- automatisch opslaan ---------- */
/* Elke wijziging staat ook in de browser tot de server hem heeft bevestigd; mislukt het opslaan,
   dan staat je tekst er de volgende keer nog. */
function autoOpslaan(r, sel, notes, status, naMedium) {
  const key = 'concept-' + r.id, pad = '/releases/' + r.id;
  let bewaard = { medium: r.medium, notes: r.notes };
  let timer, bezig = null, dicht = false;
  const nu = () => ({ medium: sel.value, notes: notes.value });
  const gelijk = (a, b) => a.medium === b.medium && a.notes === b.notes;
  const wis = () => { try { localStorage.removeItem(key); } catch { /* opslag uit */ } };
  const body = (w) => ({ method: 'PATCH', body: JSON.stringify(w) });

  async function sla() {
    clearTimeout(timer);
    if (bezig) return bezig; // de lopende ronde neemt latere wijzigingen zelf mee
    bezig = (async () => {
      try {
        while (!dicht && !gelijk(nu(), bewaard)) {
          const w = nu();
          status.textContent = 'Opslaan…';
          await api(pad, body(w));
          bewaard = w;
          if (gelijk(nu(), w)) wis();
          status.textContent = 'Opgeslagen';
        }
      } catch (e) {
        status.textContent = 'Nog niet opgeslagen. Je tekst blijft in deze browser bewaard.';
        fail(e);
      }
      bezig = null;
    })();
    return bezig;
  }
  function gewijzigd(wacht) {
    store.set(key, JSON.stringify({ ...nu(), basis: bewaard }));
    clearTimeout(timer);
    timer = setTimeout(sla, wacht);
  }
  const verlaat = () => {
    if (dicht || gelijk(nu(), bewaard)) return;
    // De pagina kan zo verdwijnen: keepalive laat het verzoek toch aankomen.
    fetch(API + pad, { ...body(nu()), headers: JSON_KOP, keepalive: true }).catch(() => {});
  };
  const verborgen = () => { if (document.hidden) verlaat(); };
  const ander = () => {
    sla();
    removeEventListener('pagehide', verlaat);
    document.removeEventListener('visibilitychange', verborgen);
  };
  return {
    start() {
      notes.addEventListener('input', () => gewijzigd(800));
      notes.addEventListener('change', () => gewijzigd(0));
      sel.addEventListener('change', () => { naMedium(); gewijzigd(0); });
      addEventListener('pagehide', verlaat);
      document.addEventListener('visibilitychange', verborgen);
      addEventListener('hashchange', ander, { once: true });
      let c = null;
      try { c = JSON.parse(store.get(key)); } catch { /* onleesbaar */ }
      if (!c || gelijk(c, bewaard)) return wis();
      // Is de notitie intussen elders gewijzigd, dan blijven beide teksten staan.
      notes.value = c.basis?.notes === r.notes || c.notes === r.notes ? c.notes : r.notes + '\n\n' + c.notes;
      if (c.basis?.medium === r.medium && c.medium !== r.medium) { sel.value = c.medium; naMedium(); }
      gewijzigd(0);
    },
    async stop() { clearTimeout(timer); await bezig; },
    weg() { dicht = true; clearTimeout(timer); wis(); },
  };
}

/* ---------- detail ---------- */
async function viewRelease(id) {
  const here = location.hash;
  try {
    const r = await api('/releases/' + id);
    r.tracks ||= []; // de server laat een lege lijst weg
    const sel = h('select', { id: 'medium' },
      MEDIA.map(([v, l]) => h('option', { value: v, selected: v === r.medium }, l)));
    const status = h('p', { class: 'muted', role: 'status' });
    const notes = h('textarea', { id: 'notes', placeholder: 'Bijvoorbeeld staat, herkomst of plek in de kast' }, r.notes);
    const opslag = autoOpslaan(r, sel, notes, status, () => { r.medium = sel.value; tekenKop(); });
    const del = h('button', { class: 'btn danger', type: 'button', onclick: async () => {
      if (!confirm('“' + r.title + '” uit je collectie verwijderen?')) return;
      try { await opslag.stop(); await api('/releases/' + id, { method: 'DELETE' }); opslag.weg(); toast('Verwijderd'); location.hash = '#/collectie'; }
      catch (e) { fail(e); }
    } }, 'Verwijderen');
    const hoes = r.discogs_id && h('button', { class: 'btn ghost', type: 'button', onclick: async () => {
      hoes.disabled = true;
      try {
        r.cover = (await api('/releases/' + id + '/cover', { method: 'POST' })).cover;
        const c = await colorOf(r);
        if (location.hash === here) { setBand(c); tekenKop(); }
        hoes.textContent = 'Hoes opnieuw ophalen';
        toast('Hoes opgehaald');
      } catch (e) { fail(e); }
      hoes.disabled = false;
    } }, r.cover ? 'Hoes opnieuw ophalen' : 'Hoes ophalen');
    const kop = h('div', { class: 'featured detail' });
    const tekenKop = () => kop.replaceChildren(sleeve(r), h('div', { class: 'info' }, heading(r)));
    tekenKop();
    const c = await colorOf(r);
    if (location.hash !== here) return;
    setBand(c);
    const genres = [r.genres, r.styles].filter(Boolean).join(', ');
    app.replaceChildren(
      h('section', { class: 'band' }, kop),
      h('div', { class: 'page onder-band' }, h('div', { class: 'cols' },
        nummerDeel(r),
        h('section', { class: 'side stack' },
          h('h2', null, 'Jouw exemplaar'),
          h('div', { class: 'field full' }, h('label', { for: 'medium' }, 'Medium'), sel),
          h('div', { class: 'field full' }, h('label', { for: 'notes' }, 'Notities'), notes),
          status,
          h('div', { class: 'row' }, hoes, del),
          h('div', { class: 'muted' },
            genres ? h('p', null, 'Genre: ' + genres) : null,
            r.barcode ? h('p', null, 'Barcode: ' + r.barcode) : null),
          r.discogs_id ? h('a', { href: 'https://www.discogs.com/release/' + r.discogs_id, target: '_blank', rel: 'noopener' }, 'Bekijk op Discogs') : null))));
    opslag.start();
  } catch (e) {
    if (location.hash !== here) return;
    app.replaceChildren(h('div', { class: 'page' }, h('p', null, e.message), h('a', { href: '#/collectie' }, 'Terug naar de collectie')));
  }
}

async function viewArtiest(id) {
  const here = location.hash;
  try {
    const a = await api('/artiesten/' + encodeURIComponent(id));
    if (location.hash !== here) return;
    const w = a.wikipedia;
    const extern = (href, tekst) => h('a', { href, target: '_blank', rel: 'noopener' }, tekst);
    app.replaceChildren(h('section', { class: 'page' },
      h('div', { class: 'title' }, h('h1', null, a.naam)),
      w && h('div', { class: 'wiki' },
        h('p', { lang: w.taal }, w.tekst),
        h('p', { class: 'muted' }, 'Uit ', extern(w.url, w.taal === 'nl' ? 'Wikipedia' : 'de Engelstalige Wikipedia'),
          ', onder de licentie ', extern('https://creativecommons.org/licenses/by-sa/4.0/deed.nl', 'CC BY-SA 4.0'), '.')),
      a.albums.length
        ? [h('p', { class: 'muted' }, uitgaven(a.albums.length) + ' in je collectie'), h('div', { class: 'grid' }, a.albums.map(card))]
        : h('p', null, 'Er staan geen albums meer van deze artiest in je collectie.'),
      h('p', null, extern('https://www.discogs.com/artist/' + a.id, 'Bekijk op Discogs'))));
  } catch (e) {
    if (location.hash !== here) return;
    app.replaceChildren(h('div', { class: 'page' }, h('p', null, e.message), h('a', { href: '#/collectie' }, 'Terug naar de collectie')));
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

/* `kop`: tekst boven het beeld. `negeer`: code van de vorige plaat, die vaak nog voor de camera ligt. */
async function scanWithCamera(kop, negeer) {
  if (!window.isSecureContext || !navigator.mediaDevices) {
    throw new Error('De camera werkt alleen via HTTPS. Gebruik “Foto van barcode” of open de app via een https-adres.');
  }
  return new Promise(async (resolve, reject) => {
    const video = h('video', { playsinline: true, muted: true, autoplay: true });
    let stop = () => {}, dicht = false;
    const weg = () => done(null);
    const done = (val, err) => {
      if (dicht) return;
      dicht = true;
      stop(); overlay.remove(); removeEventListener('hashchange', weg);
      err ? reject(err) : resolve(val);
    };
    addEventListener('hashchange', weg);
    const overlay = h('div', { class: 'scanner' },
      h('p', { role: 'status' }, kop || 'Houd de barcode in beeld'), video,
      h('button', { class: 'btn ghost', type: 'button', onclick: weg }, kop ? 'Klaar' : 'Annuleren'));
    document.body.append(overlay);
    try {
      if ('BarcodeDetector' in window) {
        const stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: 'environment' } } });
        stop = () => stream.getTracks().forEach((t) => t.stop());
        if (dicht) return stop(); // geannuleerd terwijl de camera nog startte
        video.srcObject = stream;
        await video.play();
        const det = new BarcodeDetector({ formats: FORMATS });
        let on = true;
        stop = () => { on = false; stream.getTracks().forEach((t) => t.stop()); };
        const tick = async () => {
          if (!on) return;
          try { const f = await det.detect(video); const c = f.find((x) => x.rawValue !== negeer); if (c) return done(c.rawValue); } catch { /* volgende frame */ }
          setTimeout(tick, 200);
        };
        tick();
      } else {
        const reader = await zxingReader();
        if (dicht) return;
        stop = () => reader.reset();
        await reader.decodeFromVideoDevice(undefined, video, (res) => { if (res && res.getText() !== negeer) done(res.getText()); });
        if (dicht) reader.reset();
      }
    } catch (e) { done(null, e); }
  });
}

/* ---------- toevoegen ---------- */
function viewAdd() {
  const modes = {
    barcode: { label: 'Barcode', ph: 'Cijfers onder de code', param: 'barcode' },
    catno: { label: 'Catalogusnummer', ph: 'Bijvoorbeeld SHVL 804', param: 'catno' },
    q: { label: 'Naam', ph: 'Artiest en titel', param: 'q' },
  };
  let mode = 'barcode';
  let lastBarcode = '', gescand = false;
  const door = h('input', { type: 'checkbox', checked: store.get('doorscannen') === 'ja', onchange: () => store.set('doorscannen', door.checked ? 'ja' : 'nee') });
  async function scan(kop, negeer) {
    try { const c = await scanWithCamera(kop, negeer); if (c) { useBarcode(c); gescand = true; } } catch (e) { fail(e); }
  }
  const input = h('input', { type: 'text', id: 'term', inputmode: 'search', autocomplete: 'off' });
  const term = h('label', { for: 'term' });
  const results = h('section', { class: 'wide hits', 'aria-live': 'polite' });
  const tools = h('div', { class: 'scan' });
  const tabs = h('div', { class: 'chips', role: 'group', 'aria-label': 'Zoekmethode' });

  function drawModes() {
    tabs.replaceChildren(...Object.entries(modes).map(([k, m]) =>
      h('button', { class: 'chip', type: 'button', 'aria-pressed': String(k === mode), onclick: () => { mode = k; drawModes(); input.focus(); } }, m.label)));
    term.textContent = modes[mode].label;
    input.placeholder = modes[mode].ph;
    tools.hidden = mode !== 'barcode';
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
    tools.replaceChildren(
      svg('', '0 0 220 80', '<path d="' + [[10, 4], [18, 2], [26, 7], [37, 3], [46, 2], [52, 8], [64, 3], [73, 5], [82, 2], [90, 3], [97, 7], [108, 2], [114, 4],
        [124, 8], [136, 2], [142, 3], [151, 6], [161, 2], [168, 4], [176, 8], [188, 2], [195, 3], [203, 6]].map(([x, w]) => `M${x} 8h${w}v64h-${w}z`).join('') + '"/>'),
      h('div', { class: 'row' },
        h('button', { class: 'btn', type: 'button', onclick: () => scan() }, 'Scan met camera'),
        h('button', { class: 'btn ghost', type: 'button', onclick: () => photo.click() }, 'Foto van barcode')),
      h('label', { class: 'check' }, door, 'Doorscannen na toevoegen'),
      photo);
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
    gescand = false;
    if (mode === 'barcode') lastBarcode = v;
    results.replaceChildren(h('p', { class: 'muted' }, 'Zoeken op Discogs…'));
    try {
      const hits = await api('/discogs/search?' + new URLSearchParams({ [modes[mode].param]: v }));
      results.replaceChildren(...hits.length
        ? [h('h2', null, uitgaven(hits.length) + ' gevonden'), ...hits.map(hitRow)]
        : [h('p', null, 'Niets gevonden. Probeer een ander zoekveld, bijvoorbeeld het catalogusnummer of de naam.')]);
    } catch (e) { results.replaceChildren(); fail(e); }
  }

  function hitRow(hit) {
    const guess = /\bCD\b/.test(hit.formats) ? 'CD' : /Vinyl|LP/.test(hit.formats) ? 'LP' : /File|MP3/.test(hit.formats) ? 'Digital' : '';
    const acts = h('div', { class: 'acts' });
    const addBtn = (m, label) => h('button', { class: 'btn small' + (guess === m ? '' : ' ghost'), type: 'button', 'aria-label': hit.title + ' toevoegen als ' + label, onclick: async () => {
      acts.querySelectorAll('button').forEach((b) => (b.disabled = true));
      try {
        const r = await api('/releases', { method: 'POST', body: JSON.stringify({ discogs_id: hit.id, medium: m, barcode: mode === 'barcode' ? lastBarcode : '' }) });
        toast(r.hoes_mislukt ? r.title + ' is toegevoegd, maar de hoes kon niet worden opgehaald. Probeer het later opnieuw op de albumpagina.'
          : 'Toegevoegd: ' + r.title, r.hoes_mislukt);
        acts.replaceChildren(h('a', { class: 'btn small ghost', href: '#/release/' + r.id }, 'Bekijk in collectie'),
          gescand && !door.checked ? h('button', { class: 'btn small', type: 'button', onclick: () => scan(null, lastBarcode) }, 'Volgende scannen') : '');
        if (gescand && door.checked && acts.isConnected) scan('Toegevoegd: ' + r.title + '. Houd de volgende barcode in beeld.', lastBarcode);
      } catch (e) {
        fail(e);
        acts.querySelectorAll('button').forEach((b) => (b.disabled = false));
      }
    } }, label);
    const zelfde = hit.in_kast.find((k) => k.zelfde), ander = hit.in_kast.filter((k) => !k.zelfde);
    if (zelfde) acts.append(h('a', { class: 'btn small ghost', href: '#/release/' + zelfde.id }, 'Bekijk in collectie'));
    else acts.append(addBtn('LP', 'LP'), addBtn('CD', 'CD'), addBtn('Digital', 'MP3'));
    const soort = (k) => SHORT[k.medium] || k.medium;
    const heb = zelfde ? h('span', { class: 'heb' }, 'In je kast (' + soort(zelfde) + ')')
      : ander.length ? h('a', { class: 'heb', href: '#/release/' + ander[0].id }, 'Andere uitgave in je kast (' + [...new Set(ander.map(soort))].join(', ') + ')') : null;
    const thumb = hit.thumb
      ? h('img', { src: API + '/discogs/img?url=' + encodeURIComponent(hit.thumb), alt: '', loading: 'lazy', class: 'cover' })
      : h('div', { class: 'cover nocover' });
    return h('div', { class: 'hit' }, thumb,
      h('div', { class: 'what' }, h('b', null, hit.title),
        h('small', null, [hit.formats, hit.year, hit.country].filter(Boolean).join(', ')),
        h('small', null, [hit.label, hit.catno].filter(Boolean).join(', ')), heb),
      acts);
  }

  app.replaceChildren(h('div', { class: 'page' },
    h('div', { class: 'title' },
      h('h1', null, 'Toevoegen'),
      h('p', { class: 'muted' }, 'Zoek de uitgave op Discogs en kies het medium dat je bezit.')),
    h('div', { class: 'cols' },
      h('section', { class: 'side stack' }, tabs,
        h('div', { class: 'full' }, tools),
        h('form', { class: 'ask full', onsubmit: search },
          h('div', { class: 'field' }, term, input),
          h('button', { class: 'btn', type: 'submit' }, 'Zoeken'))),
      results)));
  drawModes();
  // Op een telefoon zou het toetsenbord meteen over de scanknoppen schuiven.
  if (matchMedia('(pointer: fine)').matches) input.focus();
}

/* ---------- login en beveiliging ---------- */
const MIN_TEKENS = 10;
const geheim = (id, label, autocomplete) => {
  const input = h('input', { type: 'password', id, autocomplete, required: true });
  return { input, el: h('div', { class: 'field full' }, h('label', { for: id }, label), input) };
};
/* Wachtwoordmanagers bewaren alleen iets bij een gebruikersnaam. */
const naamveld = () => h('input', { type: 'text', name: 'username', autocomplete: 'username', value: 'platenkast', hidden: true });

/* Formulier met een knop en een foutregel; `doe` gooit een fout met een leesbare melding. */
function formulier(knop, velden, doe) {
  const fout = h('p', { class: 'error', role: 'alert' });
  const go = h('button', { class: 'btn', type: 'submit' }, knop);
  return h('form', { class: 'stack slot', onsubmit: async (ev) => {
    ev.preventDefault();
    fout.textContent = '';
    go.disabled = true;
    try { await doe(); } catch (e) { fout.textContent = e.message; }
    go.disabled = false;
  } }, naamveld(), velden.map((v) => v.el), fout, go);
}
function gelijk(a, b) {
  if ([...a].length < MIN_TEKENS) throw new Error('Kies een wachtwoord van minstens ' + MIN_TEKENS + ' tekens.');
  if (a !== b) throw new Error('De twee wachtwoorden zijn niet gelijk.');
}

/* Zolang `gesloten` aan staat, verandert de router niets. Na het inloggen laadt de pagina opnieuw, op dezelfde plek. */
let gesloten = false;
function sluit(titel, uitleg, form) {
  gesloten = true;
  document.body.classList.add('gesloten');
  document.querySelector('.scanner')?.remove();
  sluitSpeler();
  setBand(null);
  app.replaceChildren(h('div', { class: 'page' },
    h('div', { class: 'title' }, h('h1', null, titel), h('p', { class: 'muted' }, uitleg)), form));
  scrollTo(0, 0);
  form.querySelector('input:not([hidden])').focus();
}
function viewLogin(verlopen) {
  if (gesloten) return;
  const w = geheim('wachtwoord', 'Wachtwoord', 'current-password');
  sluit('Inloggen', verlopen ? 'Je bent uitgelogd. Log opnieuw in om verder te gaan.' : 'Vul het wachtwoord van je platenkast in.',
    formulier('Inloggen', [w], async () => {
      await api('/login', { method: 'POST', body: JSON.stringify({ wachtwoord: w.input.value }) });
      location.reload();
    }));
}
function viewInstellen() {
  const a = geheim('nieuw', 'Wachtwoord', 'new-password'), b = geheim('nogmaals', 'Nog een keer', 'new-password');
  sluit('Kies een wachtwoord', 'Hiermee scherm je je collectie af. Je hebt het op elk apparaat één keer nodig. Gebruik minstens ' + MIN_TEKENS + ' tekens.',
    formulier('Wachtwoord instellen', [a, b], async () => {
      gelijk(a.input.value, b.input.value);
      await api('/wachtwoord', { method: 'POST', body: JSON.stringify({ wachtwoord: a.input.value }) });
      location.reload();
    }));
}
function viewBeveiliging() {
  const oud = geheim('huidig', 'Huidig wachtwoord', 'current-password');
  const a = geheim('nieuw', 'Nieuw wachtwoord', 'new-password'), b = geheim('nogmaals', 'Nog een keer', 'new-password');
  const form = formulier('Wachtwoord wijzigen', [oud, a, b], async () => {
    gelijk(a.input.value, b.input.value);
    await api('/wachtwoord', { method: 'PUT', body: JSON.stringify({ huidig: oud.input.value, nieuw: a.input.value }) });
    form.reset();
    toast('Wachtwoord gewijzigd');
  });
  app.replaceChildren(h('div', { class: 'page' },
    h('div', { class: 'title' }, h('h1', null, 'Beveiliging')),
    h('div', { class: 'cols' },
      h('section', { class: 'stack' },
        h('h2', null, 'Wachtwoord wijzigen'),
        h('p', { class: 'muted' }, 'Minstens ' + MIN_TEKENS + ' tekens. Andere apparaten worden uitgelogd.'), form),
      h('section', { class: 'stack' },
        h('h2', null, 'Dit apparaat'),
        h('p', { class: 'muted' }, 'Je blijft ingelogd tot 90 dagen na je laatste bezoek.'),
        h('button', { class: 'btn ghost', type: 'button', onclick: async () => {
          try { await api('/login', { method: 'DELETE' }); location.reload(); } catch (e) { fail(e); }
        } }, 'Uitloggen')))));
}

/* ---------- menu ---------- */
{
  const knop = document.querySelector('.menu');
  const nav = document.getElementById('nav');
  const zet = (open) => knop.setAttribute('aria-expanded', String(open));
  const isOpen = () => knop.getAttribute('aria-expanded') === 'true';
  knop.addEventListener('click', () => zet(!isOpen()));
  nav.addEventListener('click', (e) => { if (e.target.closest('a')) zet(false); });
  document.addEventListener('pointerdown', (e) => { if (!knop.contains(e.target) && !nav.contains(e.target)) zet(false); });
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && isOpen()) { zet(false); knop.focus(); } });
  nav.addEventListener('focusout', (e) => { if (e.relatedTarget && e.relatedTarget !== knop && !nav.contains(e.relatedTarget)) zet(false); });
}

/* ---------- router ---------- */
function route() {
  if (gesloten) return;
  const path = location.hash.replace(/^#\/?/, '').split('?')[0];
  const [first, arg] = path.split('/');
  const key = first === 'release' || first === 'artiest' ? 'collectie' : first || 'home';
  document.querySelectorAll('nav a').forEach((a) => a.dataset.r === key ? a.setAttribute('aria-current', 'page') : a.removeAttribute('aria-current'));
  window.scrollTo(0, 0);
  if (first && first !== 'release') setBand(null);
  if (first === 'collectie') viewCollection();
  else if (first === 'toevoegen') viewAdd();
  else if (first === 'export') viewExport();
  else if (first === 'apple') viewApple();
  else if (first === 'beveiliging') viewBeveiliging();
  else if (first === 'release' && arg) viewRelease(arg);
  else if (first === 'artiest' && arg) viewArtiest(arg);
  else viewHome();
}
addEventListener('hashchange', route);
// Opnieuw laden van de startpagina geeft weer een willekeurige plaat.
if (/^#?\/?$/.test(location.hash)) onthoud({ plaat: null, lijst: null });
controleer();
async function begin() {
  try {
    const s = await api('/login');
    if (!s.ingesteld) viewInstellen();
    else if (!s.ingelogd) viewLogin();
    else route();
  } catch (e) {
    app.replaceChildren(h('div', { class: 'page' }, h('p', null, e.message),
      h('button', { class: 'btn ghost', type: 'button', onclick: begin }, 'Opnieuw proberen')));
  }
}
begin();
