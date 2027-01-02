import { expect, test } from '@playwright/test'
import type { Locator, Page, Request, Response } from '@playwright/test'

export async function waitForCoreOperation(page: Page, operation: string) {
  const response = await page.waitForResponse(response => response.url().endsWith('/api/core')
    && response.request().method() === 'POST' && response.request().postDataJSON().op === operation)
  expect(response.ok(), response.ok() ? operation : await response.text()).toBe(true)
  expect(await response.finished()).toBeNull()
}

/** The labels of the buttons that have a frame of their own in high contrast, where the browser drops shadows and gives all buttons the same colors. */
export async function framedInHighContrast(page: Page, buttons: Locator) {
  await page.emulateMedia({ forcedColors: 'active' })
  const labels = await buttons.evaluateAll((nodes) => nodes.filter((node) => {
    const frame = getComputedStyle(node, '::after')
    return frame.content !== 'none' && frame.position === 'absolute' && frame.borderTopStyle === 'solid' && parseFloat(frame.borderTopWidth) >= 3
  }).map((node) => node.getAttribute('aria-label')))
  await page.emulateMedia({ forcedColors: null })
  return labels
}

/** What the picture of a chart with the designed look shows. The core draws such a chart as one SVG, so the page itself has no bars or lines to count. */
export async function chartPicture(page: Page, scope = '.slide-stage') {
  const preview = page.locator(`${scope} [data-core-preview]`)
  await expect(preview).toHaveAttribute('data-core-preview', 'ready', { timeout: 20_000 })
  return preview.locator('img').evaluate((image: HTMLImageElement) => {
    const svg = new DOMParser().parseFromString(decodeURIComponent(image.src.slice(image.src.indexOf(',') + 1)), 'image/svg+xml')
    // Text stands in clipped groups; axis lines and gridlines are transparent strokes between two points. What is left are the marks of the data.
    const curve = (node: Element) => node.getAttribute('fill') === 'none' && (node.getAttribute('d') ?? '').split('L').length > 2
    const marks = [...svg.querySelectorAll('path')].filter((node) => !node.closest('[clip-path], clipPath') && (curve(node) || !node.hasAttribute('stroke-opacity')))
    return {
      labels: [...svg.querySelectorAll('title')].map((node) => node.textContent ?? ''),
      marks: marks.length,
      lines: marks.filter(curve).length,
      bars: marks.flatMap((node) => {
        const corners = /^M([-\d.]+) ([-\d.]+)H([-\d.]+)V([-\d.]+)H[-\d.]+Z$/.exec(node.getAttribute('d') ?? '')?.slice(1).map(Number)
        return corners ? [{ width: Math.abs(corners[2] - corners[0]), height: Math.abs(corners[3] - corners[1]), fill: node.getAttribute('fill'), opacity: Number(node.getAttribute('fill-opacity') ?? 1) }] : []
      }),
    }
  })
}

/** Opens a file of a version in which a report could be without a design. */
export async function openWithoutDesign(page: Page) {
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled({ timeout: 30_000 })
  await page.getByLabel('Open PPTX file', { exact: true }).setInputFiles('crates/aislide-core/tests/fixtures/report-without-design.pptx')
  await expect(page.locator('.document-name')).toContainText('report-without-design.pptx')
}

/**
 * Opens and saves the sample deck. The page sends its core requests one after the other and stops at the first that fails. A time-out looks the same
 * wherever it stopped, so the error lists the requests with their answers, and a refused one ends the wait at once. One without an answer ends it at the
 * `limit` in milliseconds, which is before the test itself runs out of time: that would leave no error to list anything in.
 */
export async function openSample(page: Page, limit = (test.info().timeout || 30_000) - 5_000) {
  const requests = new Map<Request, string>()
  const operation = (request: Request) => String(request.postDataJSON().op)
  let refuse: (reason: Error) => void = () => {}
  const refused = new Promise<never>((_, reject) => { refuse = reject })
  const sent = (request: Request) => { if (request.url().endsWith('/api/core') && request.method() === 'POST') requests.set(request, 'no answer') }
  const answered = async (response: Response) => {
    const request = response.request()
    if (!requests.has(request)) return
    requests.set(request, String(response.status()))
    if (!response.ok() && ['create_presentation', 'sample', 'compile', 'export_presentation'].includes(operation(request))) refuse(new Error(await response.text().catch(() => 'no text')))
  }
  const lost = (request: Request) => { if (requests.has(request)) requests.set(request, request.failure()?.errorText ?? 'failed') }
  const open = async () => {
    await page.goto('/', { waitUntil: 'domcontentloaded' })
    await Promise.all([
      waitForCoreOperation(page, 'compile'),
      page.getByRole('button', { name: 'New report', exact: true }).click(),
    ])
    await expect(page.locator('.thumbnail')).toHaveCount(12)
    await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: 'Save PPTX', exact: true }).click(),
    ])
    await expect(page.locator('.dirty-indicator')).toHaveCount(0)
  }
  let timer: ReturnType<typeof setTimeout> | undefined
  const late = new Promise<never>((_, reject) => { timer = setTimeout(() => reject(new Error(`It took more than ${limit / 1000} seconds`)), limit) })
  page.on('request', sent).on('response', answered).on('requestfailed', lost)
  try {
    await Promise.race([refused, late, open()])
  } catch (error) {
    const steps = [...requests].map(([request, state]) => `${operation(request)}: ${state}`).join(', ') || 'none'
    throw new Error(`The sample did not open. Core requests: ${steps}\n${error instanceof Error ? error.message : error}`, { cause: error })
  } finally {
    clearTimeout(timer)
    page.off('request', sent).off('response', answered).off('requestfailed', lost)
  }
}