// Start voor elke test een eigen Platenkast met een lege map, en een nagemaakte Discogs.
import { test as basis, expect } from '@playwright/test';
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as tcp } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { exportBestand } from './export.js';
import { BARCODE } from './beeld.js';

const PROGRAMMA = resolve(process.env.PLATENKAST || join(process.env.CARGO_TARGET_DIR || join(import.meta.dirname, '../../target'), 'debug/platenkast'));
export const WACHTWOORD = 'mijn testwachtwoord';
export { expect };

const UITGAVEN = {
  77: { title: 'Gescand Album', artists: [{ id: 500, name: 'Testband (2)' }], formats: [{ name: 'CD' }], year: 1988,
    tracklist: [{ position: '1', title: 'Openingsnummer', duration: '3:00', type_: 'track' }] },
  // Wat van Discogs komt mag nooit als HTML op de pagina belanden.
  78: { title: '<img src=x onerror=alert(1)>', artists: [{ name: '<b>Vet</b>' }], formats: [{ name: 'Vinyl' }], tracklist: [] },
};

/* Apple Music: Homogenic staat er gewoon op, van Abbey Road alleen iets dat erop lijkt. */
const lied = (album, id, trackName, s) => ({ wrapperType: 'track', kind: 'song', collectionId: album, trackId: id, trackName, artistName: album === 10 ? 'Björk' : 'The Beatles', trackTimeMillis: s * 1000, isStreamable: true });
const APPLE = {
  10: [{ wrapperType: 'collection', collectionId: 10, collectionName: 'Homogenic', artistName: 'Björk', trackCount: 2, releaseDate: '1997-09-22T07:00:00Z' },
    lied(10, 101, 'Eerste nummer van Homogenic (Remastered)', 201), lied(10, 102, 'Tweede nummer', 240)],
  20: [{ wrapperType: 'collection', collectionId: 20, collectionName: '<b>Het beste</b>', artistName: 'The Beatles', trackCount: 1, releaseDate: '2000-01-01T07:00:00Z' },
    lied(20, 201, 'Eerste nummer van Abbey Road', 201)],
};
function apple(u) {
  const p = u.searchParams, term = (p.get('term') || '').toLowerCase();
  const results = u.pathname === '/lookup' ? (p.get('id') || '').split(',').flatMap((i) => APPLE[i] ?? [])
    : p.get('entity') !== 'album' ? [] : /homogenic/.test(term) ? [APPLE[10][0]] : /beatles/.test(term) ? [APPLE[20][0]] : [];
  return { resultCount: results.length, results };
}

/* Wikidata en Wikipedia: alleen Testband (Discogs-artiest 500) heeft een artikel. Wat van Wikipedia komt is ook geen HTML. */
function wiki(u) {
  const zoek = u.searchParams;
  if (zoek.get('list') === 'search') return { query: { search: zoek.get('srsearch') === 'haswbstatement:P1953=500' ? [{ title: 'Q500' }] : [] } };
  if (zoek.get('action') === 'wbgetentities') return { entities: { [zoek.get('ids')]: { sitelinks: zoek.get('ids') === 'Q500' ? { nlwiki: { title: 'Testband (band)' } } : {} } } };
  if (decodeURIComponent(u.pathname) === '/nl/api/rest_v1/page/summary/Testband (band)') {
    return { type: 'standard', wikibase_item: 'Q500', extract: 'Testband is een <b>nagemaakte</b> band.' };
  }
}

function discogs() {
  return createServer((req, res) => {
    const u = new URL(req.url, 'http://x'), id = u.pathname.match(/^\/releases\/(\d+)$/)?.[1];
    if (u.pathname === '/w/api.php' || u.pathname.includes('/api/rest_v1/')) {
      const w = wiki(u);
      return res.writeHead(w ? 200 : 404, { 'content-type': 'application/json' }).end(JSON.stringify(w ?? {}));
    }
    const treffer = (n) => ({ id: n, title: `${UITGAVEN[n].artists[0].name} - ${UITGAVEN[n].title}`, year: '1988', thumb: '', format: ['CD', 'Album'], label: ['Testlabel'], country: 'NL', catno: 'TL 1' });
    const zoek = u.searchParams;
    const results = zoek.get('barcode') === BARCODE || zoek.get('q') === 'gescand' ? [treffer(77)] : zoek.get('q') === 'html' ? [treffer(78)] : [];
    const antwoord = ['/lookup', '/search'].includes(u.pathname) ? apple(u) : id ? UITGAVEN[id] : { results };
    res.writeHead(antwoord ? 200 : 404, { 'content-type': 'application/json' }).end(JSON.stringify(antwoord ?? {}));
  });
}
const luister = (s) => new Promise((ok) => s.listen(0, '127.0.0.1', () => ok(s.address().port)));
async function vrijePoort() {
  const s = tcp(), poort = await luister(s);
  await new Promise((ok) => s.close(ok));
  return poort;
}

// Mislukte verzoeken horen bij sommige tests; elke browser meldt ze anders.
const NETWERK = /Failed to load resource|Fetch API cannot load|due to access control checks|Could not connect/;

class Kast {
  constructor(map, poort, discogsPoort) {
    Object.assign(this, { map, url: `http://127.0.0.1:${poort}`, discogsPoort, cookie: '', uitvoer: '' });
    this.env = { PATH: process.env.PATH, DATA_DIR: map, BIND: `127.0.0.1:${poort}`, DISCOGS_TOKEN: 'test', BACKUP_KEEP: '0',
      DISCOGS_API_URL: `http://127.0.0.1:${discogsPoort}`, APPLE_API_URL: `http://127.0.0.1:${discogsPoort}`,
      WIKIDATA_API_URL: `http://127.0.0.1:${discogsPoort}`, WIKIPEDIA_API_URL: `http://127.0.0.1:${discogsPoort}/{taal}` };
  }
  async start() {
    this.proces = spawn(PROGRAMMA, { env: this.env });
    this.proces.on('error', (e) => (this.uitvoer += `${PROGRAMMA}: ${e.message}`));
    for (const s of [this.proces.stdout, this.proces.stderr]) s.on('data', (d) => (this.uitvoer += d));
    for (let i = 0; i < 100; i++) {
      if (await fetch(this.url + '/api/health').then((r) => r.ok, () => false)) return;
      await new Promise((ok) => setTimeout(ok, 100));
    }
    throw new Error('Platenkast start niet:\n' + this.uitvoer);
  }
  async stop() {
    if (!this.proces || this.proces.exitCode !== null || this.proces.signalCode) return;
    const weg = new Promise((ok) => this.proces.once('exit', ok));
    this.proces.kill('SIGKILL');
    await weg;
  }
  /** Rechtstreeks naar de API, buiten de browser om. */
  async api(methode, pad, body) {
    const kop = { 'x-platenkast': '1', cookie: this.cookie };
    if (body && !Buffer.isBuffer(body)) { kop['content-type'] = 'application/json'; body = JSON.stringify(body); }
    const r = await fetch(this.url + '/api/v1' + pad, { method: methode, headers: kop, body });
    if (!r.ok) throw new Error(`${methode} ${pad}: ${r.status} ${await r.text()}`);
    if (r.headers.has('set-cookie')) this.cookie = r.headers.get('set-cookie').split(';')[0];
    return r.status === 204 ? null : r.json();
  }
  async vul(aantal) {
    const { id } = await this.api('POST', '/import', exportBestand(aantal));
    await this.api('POST', '/import/' + id, {});
  }
  /** Geeft de browser een eigen, geldige login. */
  async logIn(page) {
    const [name, value] = this.cookie.split('=');
    await page.context().addCookies([{ name, value, url: this.url }]);
  }
}

export const test = basis.extend({
  /** Hoeveel albums er bij het begin in de kast staan; `null`: er is zelfs nog geen wachtwoord. */
  albums: [3, { option: true }],

  kast: async ({ albums }, use) => {
    const map = mkdtempSync(join(tmpdir(), 'platenkast-test-'));
    const nep = discogs(), kast = new Kast(map, await vrijePoort(), await luister(nep));
    await kast.start();
    if (albums !== null) {
      await kast.api('POST', '/wachtwoord', { wachtwoord: WACHTWOORD });
      if (albums) await kast.vul(albums);
    }
    await use(kast);
    await kast.stop();
    nep.closeAllConnections();
    nep.close();
    rmSync(map, { recursive: true, force: true });
  },

  /** Een ingelogde pagina. Elke test zakt ook bij een fout in een script of iets dat de CSP tegenhoudt. */
  page: async ({ page, kast, albums }, use) => {
    const fouten = [];
    page.on('pageerror', (e) => fouten.push(e.message));
    page.on('console', (m) => { if (m.type() === 'error' && !NETWERK.test(m.text())) fouten.push(m.text()); });
    // De speler van Apple zelf hoort niet bij de test; alleen of hij met het juiste adres wordt geopend.
    await page.route('https://embed.music.apple.com/**', (r) => r.fulfill({ contentType: 'text/html', body: '<p>Speler van Apple</p>' }));
    if (albums !== null) await kast.logIn(page);
    await use(page);
    expect(fouten, 'fouten in de browser').toEqual([]);
  },
  baseURL: async ({ kast }, use) => use(kast.url),
});
