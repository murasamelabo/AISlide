import { chromium, type FullConfig } from '@playwright/test'

/** Loads Studio and lets the core draw once before the first test. On a machine that just started, the modules of the page take longer than a test waits.
 * `tools/warm-core.mjs` has read the core and its fonts by then. */
export default async function warmUp({ projects: [{ use }] }: FullConfig) {
  const browser = await chromium.launch({ channel: use.channel })
  try {
    const page = await browser.newPage({ baseURL: use.baseURL, viewport: use.viewport })
    page.setDefaultTimeout(90_000)
    await page.goto('/')
    await page.locator('.thumbnail').first().waitFor()
    await page.getByRole('button', { name: 'Interactive part', exact: true }).click()
    const part = page.getByRole('dialog', { name: 'Interactive part', exact: true })
    await part.getByText('Selected: Identity', { exact: true }).or(part.getByRole('alert')).first().waitFor()
    if (await part.getByRole('alert').count()) throw new Error(`Studio could not draw: ${await part.getByRole('alert').first().innerText()}`)
  } finally { await browser.close() }
}
