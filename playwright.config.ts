import { defineConfig } from '@playwright/test';

const port = Number(process.env.AISLIDE_TEST_PORT ?? '4173');
if (!Number.isInteger(port) || port < 1024 || port > 65535) throw new Error('AISLIDE_TEST_PORT must be an integer from 1024 to 65535');
const baseURL = `http://127.0.0.1:${port}`;

export default defineConfig({
  testDir: './tests/e2e',
  testIgnore: ['**/generation.spec.ts', '**/office-runtime.spec.ts'],
  globalSetup: './tests/e2e/warm-up.ts',
  timeout: 30_000,
  // How long a check waits for what it expects. The machines of the CI are slow now and then.
  expect: { timeout: process.env.CI ? 15_000 : 5_000 },
  // A page now and then does not get all its modules there. A test that passes the second time is listed as flaky.
  retries: process.env.CI ? 1 : 0,
  workers: 1,
  use: {
    baseURL,
    browserName: 'chromium',
    channel: 'msedge',
    viewport: { width: 1440, height: 960 },
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
  },
  outputDir: '.artifacts/playwright',
  webServer: {
    command: `npm run dev --workspace studio -- --host 127.0.0.1 --port ${port} --strictPort`,
    url: baseURL,
    reuseExistingServer: !process.env.CI,
  },
});