import { chromium, type FullConfig } from '@playwright/test'

/** Loads Studio and lets the core draw once before the first test. On a machine that just started, the modules of the page, the core and its fonts take
 * longer than a test waits. */
export default async function warmUp({ projects: [{ use }] }: FullConfig) {
  const browser = await chromium.launch({ channel: use.channel })
  try {
    const page = await browser.newPage({ baseURL: use.baseURL, viewport: use.viewport })
    page.setDefaultTimeout(90_000)
    await page.goto('/')
    await page.locator('.thumbnail').first().waitFor()
    await page.getByRole('button', { name: 'Interactive part', exact: true }).click()
    await page.getByRole('dialog', { name: 'Interactive part', exact: true }).getByText('Selected: Identity', { exact: true }).waitFor()
  } finally { await browser.close() }
}
