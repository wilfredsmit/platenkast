import { test, expect } from './hulp/kast.js';

const zoek = (page) => page.getByRole('searchbox', { name: 'Zoeken in je collectie' });
const titels = (page) => page.locator('.card b');

test('startpagina licht een plaat uit en kleurt mee', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Uitgelicht')).toBeVisible();
  const band = () => page.evaluate(() => document.documentElement.style.getPropertyValue('--band'));
  await expect.poll(band).toMatch(/^rgb/);
  await page.locator('.spine[aria-label^="The Beatles"]').click();
  await expect(page.getByRole('heading', { name: 'Abbey Road' })).toBeVisible();
  await page.getByRole('link', { name: 'Bekijk album' }).click();
  await expect(page.getByRole('heading', { name: 'Jouw exemplaar' })).toBeVisible();
});

test('zoeken let niet op accenten, hoofdletters en leestekens', async ({ page }) => {
  await page.goto('/#/collectie');
  await expect(titels(page)).toHaveCount(3);
  for (const [vraag, titel] of [['bjork', 'Homogenic'], ['ABBEY beatles', 'Abbey Road'], ['ac dc', 'Back in Black'], ['nummer van homogenic', 'Homogenic']]) {
    await zoek(page).fill(vraag);
    await expect(titels(page)).toHaveText([titel]);
  }
  await zoek(page).fill('bestaat niet');
  await expect(page.getByText('Niets gevonden')).toBeVisible();
});

test('filteren, sorteren en terug uit een album', async ({ page }) => {
  await page.goto('/#/collectie');
  await page.getByRole('button', { name: /^LP 2$/ }).click();
  await page.getByLabel('Sorteer op').selectOption('jaar-af');
  await expect(titels(page)).toHaveText(['Back in Black', 'Abbey Road']);
  await page.locator('.card').first().click();
  await expect(page.getByRole('heading', { name: 'Back in Black' })).toBeVisible();
  await page.goBack();
  await expect(titels(page)).toHaveText(['Back in Black', 'Abbey Road']);
  await expect(page.getByRole('button', { name: /^LP 2$/ })).toHaveAttribute('aria-pressed', 'true');
});

test('filterknoppen staan op een telefoon op één regel', async ({ page }) => {
  const aantallen = { '': 665, LP: 6, CD: 74, Digital: 585, Overig: 0 };
  await page.route(/\/releases\?medium=\w*&limit=1$/, (r) =>
    r.fulfill({ json: { items: [], total: aantallen[new URL(r.request().url()).searchParams.get('medium')] } }));
  const knoppen = page.getByRole('group', { name: 'Filter op medium' }).getByRole('button');
  for (const width of [360, 375, 393, 430]) {
    await page.setViewportSize({ width, height: 800 });
    for (const hash of ['#/', '#/collectie']) {
      await page.goto('/' + hash);
      await expect(knoppen).toHaveText(['Alles 665', 'LP 6', 'CD 74', 'MP3 585']);
      await page.evaluate(() => document.fonts.ready);
      const regels = await knoppen.evaluateAll((es) => new Set(es.map((e) => Math.round(e.getBoundingClientRect().top))).size);
      expect(regels, `${hash} op ${width} pixels`).toBe(1);
    }
  }
});

test('ruggen en hoesgrootte worden onthouden', async ({ page }) => {
  await page.goto('/#/collectie');
  const breedte = () => page.locator('.card').first().evaluate((e) => e.clientWidth);
  const voor = await breedte();
  await page.getByRole('button', { name: 'Hoezen kleiner' }).click();
  expect(await breedte()).toBeLessThan(voor);
  const na = await breedte();
  await page.reload();
  await expect.poll(breedte).toBe(na);
  await page.getByRole('button', { name: 'Ruggen' }).click();
  await page.reload();
  await expect(page.locator('a.spine')).toHaveCount(3);
});

test.describe('grote collectie', () => {
  test.use({ albums: 120 });

  test('laadt vanzelf verder bij het scrollen', async ({ page }) => {
    await page.goto('/#/collectie');
    await expect(page.getByText('120 uitgaven')).toBeVisible();
    await expect(async () => {
      await page.evaluate(() => scrollTo(0, document.body.scrollHeight));
      await expect(page.locator('.card')).toHaveCount(120, { timeout: 500 });
    }).toPass();
    expect(new Set(await titels(page).allTextContents()).size).toBe(120);
  });
});

test('medium en notitie worden vanzelf opgeslagen', async ({ page, kast }) => {
  const { items: [album] } = await kast.api('GET', '/releases?q=homogenic');
  await page.goto('/#/release/' + album.id);
  await expect(page.getByText('Eerste nummer van Homogenic')).toBeVisible();
  await page.getByLabel('Medium').selectOption('LP');
  await page.getByLabel('Notities').fill('Plank boven');
  await expect.poll(async () => { const r = await kast.api('GET', '/releases/' + album.id); return [r.medium, r.notes]; }).toEqual(['LP', 'Plank boven']);
  await expect(page.getByText('Opgeslagen', { exact: true })).toBeVisible();
});

test('verwijderen vraagt eerst om bevestiging', async ({ page, kast }) => {
  const { items: [album] } = await kast.api('GET', '/releases?q=homogenic');
  await page.goto('/#/release/' + album.id);
  page.once('dialog', (d) => d.dismiss());
  await page.getByRole('button', { name: 'Verwijderen' }).click();
  expect((await kast.api('GET', '/releases')).total).toBe(3);
  page.once('dialog', (d) => d.accept());
  await page.getByRole('button', { name: 'Verwijderen' }).click();
  await expect(titels(page)).toHaveText(['Back in Black', 'Abbey Road']);
});

test('een notitie blijft bewaard als de server wegvalt', async ({ page, kast }) => {
  const { items: [album] } = await kast.api('GET', '/releases?q=homogenic');
  await page.goto('/#/release/' + album.id);
  await expect(page.getByLabel('Notities')).toBeVisible();
  await kast.stop();
  await page.getByLabel('Notities').fill('Nog niet op de server');
  await expect(page.getByText('Nog niet opgeslagen. Je tekst blijft in deze browser bewaard.')).toBeVisible();
  await page.goto('about:blank'); // tabblad weg terwijl de server nog uit staat
  await kast.start();
  await page.goto('/#/release/' + album.id);
  await expect(page.getByLabel('Notities')).toHaveValue('Nog niet op de server');
  await expect.poll(async () => (await kast.api('GET', '/releases/' + album.id)).notes).toBe('Nog niet op de server');
});
