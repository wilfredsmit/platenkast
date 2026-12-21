import { test, expect } from './hulp/kast.js';
import { BARCODE, barcodeFoto } from './hulp/beeld.js';

test('op naam zoeken en toevoegen', async ({ page }) => {
  await page.goto('/#/toevoegen');
  await page.getByRole('button', { name: 'Naam' }).click();
  await page.locator('#term').fill('gescand');
  await page.getByRole('button', { name: 'Zoeken', exact: true }).click();
  await page.getByRole('button', { name: /toevoegen als CD/ }).click();
  await expect(page.locator('#toast')).toHaveText('Toegevoegd: Gescand Album');
  await page.getByRole('link', { name: 'Bekijk in collectie' }).click();
  await expect(page.getByRole('heading', { name: 'Gescand Album' })).toBeVisible();
  await expect(page.locator('.artist')).toHaveText('Testband');
  await expect(page.getByText('Openingsnummer')).toBeVisible();

  // Een tweede keer zoeken laat zien dat je hem al hebt.
  await page.goto('/#/toevoegen');
  await page.getByRole('button', { name: 'Naam' }).click();
  await page.locator('#term').fill('gescand');
  await page.locator('#term').press('Enter');
  await expect(page.getByText('In je kast (CD)')).toBeVisible();
});

test('van album naar artiest en terug', async ({ page }) => {
  await page.goto('/#/toevoegen');
  await page.getByRole('button', { name: 'Naam' }).click();
  await page.locator('#term').fill('gescand');
  await page.locator('#term').press('Enter');
  await page.getByRole('button', { name: /toevoegen als CD/ }).click();
  await page.getByRole('link', { name: 'Bekijk in collectie' }).click();
  await page.locator('.artist').getByRole('link', { name: 'Testband' }).click();
  await expect(page).toHaveURL(/#\/artiest\/500$/);
  await expect(page.getByRole('heading', { name: 'Testband' })).toBeVisible();
  await expect(page.getByText('1 uitgave in je collectie')).toBeVisible();
  // De tekst wordt op de achtergrond opgehaald, kort na het toevoegen.
  await expect(async () => {
    await page.reload();
    await expect(page.getByText('Testband is een <b>nagemaakte</b> band.')).toBeVisible({ timeout: 500 });
  }).toPass({ timeout: 15_000 });
  await expect(page.getByRole('link', { name: 'Wikipedia' })).toHaveAttribute('href', 'https://nl.wikipedia.org/wiki/Testband_(band)');
  await expect(page.locator('.wiki b')).toHaveCount(0);
  await page.getByRole('link', { name: /Gescand Album/ }).click();
  await expect(page.getByRole('heading', { name: 'Gescand Album' })).toBeVisible();

  await page.goto('/#/artiest/999');
  await expect(page.getByText('Deze artiest staat niet in je collectie')).toBeVisible();
});

test('barcode uit een foto', async ({ page }) => {
  await page.goto('/#/toevoegen');
  await page.locator('input[type=file]').setInputFiles({ name: 'foto.png', mimeType: 'image/png', buffer: barcodeFoto() });
  await expect(page.locator('#term')).toHaveValue(BARCODE);
  await expect(page.getByText('1 uitgave gevonden')).toBeVisible();
});

test('barcode met de camera', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'alleen Chrome kan een camera nabootsen');
  await page.goto('/#/toevoegen');
  await page.getByRole('button', { name: 'Scan met camera' }).click();
  await expect(page.locator('#term')).toHaveValue(BARCODE, { timeout: 20_000 });
  await expect(page.locator('.scanner')).toHaveCount(0);
});

test('tekst van Discogs wordt nooit als HTML uitgevoerd', async ({ page }) => {
  await page.goto('/#/toevoegen');
  await page.getByRole('button', { name: 'Naam' }).click();
  await page.locator('#term').fill('html');
  await page.locator('#term').press('Enter');
  await page.getByRole('button', { name: /toevoegen als LP/ }).click();
  await page.getByRole('link', { name: 'Bekijk in collectie' }).click();
  await expect(page.getByRole('heading', { name: '<img src=x onerror=alert(1)>' })).toBeVisible();
  await expect(page.locator('img[src="x"]')).toHaveCount(0);
});

test('niets gevonden', async ({ page }) => {
  await page.goto('/#/toevoegen');
  await page.locator('#term').fill('123');
  await page.locator('#term').press('Enter');
  await expect(page.getByText('Niets gevonden. Probeer een ander zoekveld')).toBeVisible();
});
