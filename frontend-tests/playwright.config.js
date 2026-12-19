import { defineConfig, devices } from '@playwright/test';
import { cameraBeeld } from './hulp/beeld.js';

const CI = !!process.env.CI;

export default defineConfig({
  testDir: '.',
  fullyParallel: true,
  forbidOnly: CI,
  retries: CI ? 1 : 0,
  timeout: 45_000,
  expect: { timeout: 10_000 },
  reporter: CI ? [['list'], ['github'], ['html', { open: 'never' }]] : 'list',
  use: { locale: 'nl-NL', trace: 'retain-on-failure', screenshot: 'only-on-failure' },
  projects: [
    {
      name: 'chromium',
      use: {
        ...devices['Desktop Chrome'],
        permissions: ['camera'],
        launchOptions: {
          // Met CHROME_PAD gebruik je een Chrome die er al staat, in plaats van die van Playwright.
          executablePath: process.env.CHROME_PAD || undefined,
          args: ['--use-fake-ui-for-media-stream', '--use-fake-device-for-media-stream', `--use-file-for-fake-video-capture=${cameraBeeld()}`],
        },
      },
    },
    // De motor van Safari, op het formaat van een iPhone.
    { name: 'webkit', use: { ...devices['iPhone 15'] } },
  ],
});
