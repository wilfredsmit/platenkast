import { test, expect } from './hulp/kast.js';

const open = async (page, kast, q) => {
  const { items: [album] } = await kast.api('GET', '/releases?q=' + q);
  await expect.poll(async () => (await kast.api('GET', '/releases/' + album.id)).apple?.stand).toBeTruthy();
  await page.goto('/#/release/' + album.id);
  return album;
};
const kader = (page) => page.locator('#speler iframe');

test('nummer afspelen en doorspelen tijdens het bladeren', async ({ page, kast }) => {
  await open(page, kast, 'homogenic');
  const knop = page.getByRole('button', { name: 'Eerste nummer van Homogenic afspelen' });
  await knop.click();
  await expect(kader(page)).toHaveAttribute('src', 'https://embed.music.apple.com/nl/album/10?i=101&theme=light');
  await expect(page.frameLocator('#speler iframe').getByText('Speler van Apple')).toBeVisible(); // de CSP laat hem door
  await expect(knop).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('link', { name: 'Open in Apple Music' })).toHaveAttribute('href', 'https://music.apple.com/nl/album/10?i=101');

  await page.evaluate(() => { document.querySelector('#speler iframe').zelfde = true; location.hash = '#/collectie'; });
  await expect(page.getByRole('heading', { name: 'Collectie', level: 1 })).toBeVisible();
  expect(await kader(page).evaluate((e) => e.zelfde), 'het kader is niet opnieuw geladen').toBe(true);
  await page.goBack(); // de speler mag de terugknop niet in de weg zitten
  await expect(page.getByRole('button', { name: 'Eerste nummer van Homogenic afspelen' })).toHaveAttribute('aria-pressed', 'true');

  await page.getByRole('button', { name: 'Speel album' }).click();
  await expect(kader(page)).toHaveAttribute('src', 'https://embed.music.apple.com/nl/album/10?theme=light');
  await page.locator('#speler').getByRole('button', { name: 'Sluiten' }).click();
  await expect(kader(page)).toHaveCount(0);
});

test('een voorstel nakijken, bevestigen en weer loskoppelen', async ({ page, kast }) => {
  await open(page, kast, 'abbey');
  await page.goto('/#/apple');
  await expect(page.getByRole('heading', { name: 'Controleren (1)' })).toBeVisible();
  await page.getByRole('link', { name: 'Abbey Road' }).click();
  await expect(page.getByText('<b>Het beste</b>')).toBeVisible(); // als tekst, niet als HTML
  await expect(page.getByText('1 van de 2 nummers')).toBeVisible();
  await page.getByRole('button', { name: 'Ja, klopt' }).click();
  await page.getByRole('button', { name: 'Koppeling wijzigen' }).click();
  await expect(page.getByRole('button', { name: 'Kies' })).toBeVisible();
  await page.getByRole('button', { name: 'Niet koppelen' }).click();
  await expect(page.getByText('Niet gevonden op Apple Music.')).toBeVisible();
  await expect(page.locator('button.speel')).toHaveCount(0);
});

test('zelf een album kiezen met een link', async ({ page, kast }) => {
  const album = await open(page, kast, 'back');
  await page.getByRole('button', { name: 'Zelf zoeken' }).click();
  await expect(page.getByText('Niets gevonden. Probeer')).toBeVisible();
  await page.getByLabel('Album op Apple Music').fill('https://music.apple.com/nl/album/homogenic/10');
  await page.getByRole('button', { name: 'Zoeken', exact: true }).click();
  await page.getByRole('button', { name: 'Kies' }).click();
  await expect(page.getByRole('button', { name: 'Tweede nummer afspelen' })).toBeVisible();
  expect((await kast.api('GET', '/releases/' + album.id)).apple.handmatig).toBe(true);
});

for (const [naam, width] of [['telefoon', 360], ['computer', 1440]]) {
  test(`de speler past op een ${naam}`, async ({ page, kast }) => {
    await page.setViewportSize({ width, height: 800 });
    await open(page, kast, 'homogenic');
    await page.getByRole('button', { name: 'Tweede nummer afspelen' }).click();
    await expect(kader(page)).toBeInViewport({ ratio: 1 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
    // Ook de laatste regel van de voettekst is niet bedekt.
    await page.evaluate(() => scrollTo(0, document.body.scrollHeight));
    const onder = await page.locator('#thema').evaluate((e) => e.getBoundingClientRect().bottom);
    expect(onder).toBeLessThanOrEqual(await page.locator('#speler').evaluate((e) => e.getBoundingClientRect().top));
  });
}
