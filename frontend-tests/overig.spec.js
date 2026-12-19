import { test, expect } from './hulp/kast.js';
import { readFileSync } from 'node:fs';

test('export downloaden en weer importeren', async ({ page, kast }) => {
  await page.goto('/#/export');
  const knop = page.getByRole('link', { name: 'Exporteren' });
  await expect(knop).toHaveAttribute('href', /media=CD,LP/);
  const [download] = await Promise.all([page.waitForEvent('download'), knop.click()]);
  const zip = readFileSync(await download.path());
  const { items } = await kast.api('GET', '/releases');
  await kast.api('DELETE', '/releases/' + items[0].id);

  await page.locator('input[type=file]').setInputFiles({ name: 'export.zip', mimeType: 'application/zip', buffer: zip });
  await expect(page.getByText('1 nieuw, 2 al in je collectie, 3 met hoes.')).toBeVisible();
  expect((await kast.api('GET', '/releases')).total, 'nog niets gewijzigd').toBe(2);
  await page.getByRole('button', { name: '1 album importeren' }).click();
  await expect(page.getByText('1 album toegevoegd, 2 overgeslagen, 1 hoes ingelezen.')).toBeVisible();
  expect((await kast.api('GET', '/releases')).total).toBe(3);
});

test('een verkeerd bestand geeft een duidelijke melding', async ({ page }) => {
  await page.goto('/#/export');
  await page.locator('input[type=file]').setInputFiles({ name: 'x.zip', mimeType: 'application/zip', buffer: Buffer.from('geen zip') });
  await expect(page.getByText('Dit is geen geldig of een beschadigd zip-bestand')).toBeVisible();
});

test('thema kiezen blijft bewaard', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await page.goto('/#/collectie');
  const thema = () => page.evaluate(() => document.documentElement.dataset.theme);
  expect(await thema()).toBe('light');
  await page.getByRole('button', { name: 'Donker' }).click();
  await page.reload();
  expect(await thema()).toBe('dark');
  await page.getByRole('button', { name: 'Automatisch' }).click();
  expect(await thema()).toBe('light');
  await page.emulateMedia({ colorScheme: 'dark' });
  await expect.poll(thema).toBe('dark');
});

test('storing is zichtbaar en verdwijnt weer', async ({ page, kast }) => {
  await page.goto('/#/collectie');
  await expect(page.locator('.card')).toHaveCount(3);
  await expect(page.locator('#storing')).toBeHidden();
  await kast.stop();
  await page.getByLabel('Sorteer op').selectOption('titel');
  await expect(page.locator('#storing')).toContainText('Platenkast is niet bereikbaar');
  await kast.start();
  await page.getByRole('button', { name: 'Opnieuw proberen' }).click();
  await expect(page.locator('.card')).toHaveCount(3);
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await expect(page.locator('#storing')).toBeHidden();
});

for (const [naam, width] of [['telefoon', 360], ['tablet', 820], ['computer', 1440]]) {
  test(`past op een ${naam}`, async ({ page, kast }) => {
    await page.setViewportSize({ width, height: 800 });
    const { items: [album] } = await kast.api('GET', '/releases');
    for (const [hash, kop] of [['#/', null], ['#/collectie', 'Collectie'], ['#/toevoegen', 'Toevoegen'], ['#/export', 'Export en import'], ['#/apple', 'Apple Music'],
      ['#/beveiliging', 'Beveiliging'], ['#/release/' + album.id, album.title]]) {
      await page.goto('/' + hash);
      await expect(kop ? page.getByRole('heading', { name: kop, level: 1 }) : page.getByText('Uitgelicht')).toBeVisible();
      const teBreed = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      expect(teBreed, `${hash} schuift opzij`).toBeLessThanOrEqual(0);
    }
    // Het menu: op een telefoon onderin, anders achter de knop.
    if (width >= 760) await page.getByRole('button', { name: 'Menu' }).click();
    await page.getByRole('navigation').getByRole('link', { name: 'Collectie' }).click();
    await expect(page.getByRole('heading', { name: 'Collectie', level: 1 })).toBeVisible();
    // Apple Music, export en beveiliging: op een telefoon in de voettekst, anders in het menu. Nooit op twee plekken.
    for (const naam of ['Apple Music', 'Export en import', 'Beveiliging']) {
      if (width >= 760) await page.getByRole('button', { name: 'Menu' }).click();
      const link = page.getByRole('link', { name: naam });
      await expect(link).toHaveCount(1);
      await expect(page.getByRole(width >= 760 ? 'navigation' : 'contentinfo').getByRole('link', { name: naam })).toBeVisible();
      await link.click();
      await expect(page.getByRole('heading', { name: naam, level: 1 })).toBeVisible();
      if (width >= 760) await expect(link).toBeHidden(); // het menu sluit
    }
    // Het logo brengt je naar de startpagina; de naam blijft ernaast staan.
    const merk = page.getByRole('banner').getByRole('link', { name: 'Platenkast' });
    expect(await merk.locator('img').evaluate((i) => i.complete && i.naturalWidth)).toBeGreaterThan(0);
    await merk.click();
    await expect(page.getByText('Uitgelicht')).toBeVisible();
  });
}
