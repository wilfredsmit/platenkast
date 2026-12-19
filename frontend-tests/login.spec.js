import { test, expect, WACHTWOORD } from './hulp/kast.js';

test.describe('eerste bezoek', () => {
  test.use({ albums: null });

  test('wachtwoord kiezen', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByRole('heading', { name: 'Kies een wachtwoord' })).toBeVisible();
    await expect(page.getByRole('link', { name: 'Export en import' })).toBeHidden();
    await expect.poll(() => page.locator('.brand img').evaluate((i) => i.naturalWidth), 'logo zonder login').toBeGreaterThan(0);
    const knop = page.getByRole('button', { name: 'Wachtwoord instellen' });
    const vul = async (a, b) => {
      await page.getByLabel('Wachtwoord', { exact: true }).fill(a);
      await page.getByLabel('Nog een keer').fill(b);
      await knop.click();
    };
    await vul('kort', 'kort');
    await expect(page.getByRole('alert')).toHaveText(/minstens 10 tekens/);
    await vul(WACHTWOORD, WACHTWOORD + '!');
    await expect(page.getByRole('alert')).toHaveText(/niet gelijk/);
    await vul(WACHTWOORD, WACHTWOORD);
    await expect(page.getByRole('heading', { name: 'Je collectie is nog leeg' })).toBeVisible();
  });
});

test('inloggen brengt je naar de pagina die je opende', async ({ page }) => {
  await page.context().clearCookies();
  await page.goto('/#/collectie');
  await page.getByLabel('Wachtwoord').fill('helemaal verkeerd');
  await page.getByRole('button', { name: 'Inloggen' }).click();
  await expect(page.getByRole('alert')).toHaveText('Dit wachtwoord klopt niet');
  await page.getByLabel('Wachtwoord').fill(WACHTWOORD);
  await page.keyboard.press('Enter');
  await expect(page.locator('.card')).toHaveCount(3);
});

test('wachtwoord wijzigen logt andere apparaten uit', async ({ page, browser, kast }) => {
  const ander = await (await browser.newContext()).newPage();
  await kast.logIn(ander);
  await ander.goto(kast.url + '/#/collectie');
  await expect(ander.locator('.card')).toHaveCount(3);

  // De eerste pagina heeft een eigen login nodig, anders delen ze er een.
  await page.context().clearCookies();
  await page.goto('/#/beveiliging');
  await page.getByLabel('Wachtwoord').fill(WACHTWOORD);
  await page.getByRole('button', { name: 'Inloggen' }).click();
  await page.getByLabel('Huidig wachtwoord').fill(WACHTWOORD);
  await page.getByLabel('Nieuw wachtwoord').fill('iets heel anders');
  await page.getByLabel('Nog een keer').fill('iets heel anders');
  await page.getByRole('button', { name: 'Wachtwoord wijzigen' }).click();
  await expect(page.locator('#toast')).toHaveText('Wachtwoord gewijzigd');
  await page.goto('/#/collectie');
  await expect(page.locator('.card')).toHaveCount(3);

  await ander.reload();
  await expect(ander.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
  await ander.context().close();
});

test('uitloggen', async ({ page }) => {
  await page.goto('/#/beveiliging');
  await page.getByRole('button', { name: 'Uitloggen' }).click();
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
  await page.goto('/#/collectie');
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
});

test('een notitie overleeft een verlopen login', async ({ page, kast }) => {
  const { items: [album] } = await kast.api('GET', '/releases?q=homogenic');
  await page.goto('/#/release/' + album.id);
  await expect(page.getByLabel('Notities')).toBeVisible();
  await kast.api('PUT', '/wachtwoord', { huidig: WACHTWOORD, nieuw: WACHTWOORD }); // alle andere sessies vervallen
  await page.getByLabel('Notities').fill('Getypt terwijl de login verliep');
  await expect(page.getByText('Je bent uitgelogd')).toBeVisible();
  await page.getByLabel('Wachtwoord').fill(WACHTWOORD);
  await page.getByRole('button', { name: 'Inloggen' }).click();
  await expect(page.getByLabel('Notities')).toHaveValue('Getypt terwijl de login verliep');
  await expect.poll(async () => (await kast.api('GET', '/releases/' + album.id)).notes).toBe('Getypt terwijl de login verliep');
});
