import { expect } from '@playwright/test'
import type { Page, Request, Response } from '@playwright/test'

export async function waitForCoreOperation(page: Page, operation: string) {
  const response = await page.waitForResponse(response => response.url().endsWith('/api/core')
    && response.request().method() === 'POST' && response.request().postDataJSON().op === operation)
  expect(response.ok()).toBe(true)
  expect(await response.finished()).toBeNull()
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

/**
 * Opens and saves the sample deck. The page sends its core requests one after the other and stops at the first that fails. A time-out looks the same
 * wherever it stopped, so the error lists the requests with their answers, and a refused one ends the wait at once.
 */
export async function openSample(page: Page) {
  const requests = new Map<Request, string>()
  const operation = (request: Request) => String(request.postDataJSON().op)
  let refuse: (reason: Error) => void = () => {}
  const refused = new Promise<never>((_, reject) => { refuse = reject })
  refused.catch(() => {})
  const sent = (request: Request) => { if (request.url().endsWith('/api/core') && request.method() === 'POST') requests.set(request, 'no answer') }
  const answered = async (response: Response) => {
    const request = response.request()
    if (!requests.has(request)) return
    requests.set(request, String(response.status()))
    if (!response.ok() && ['create_presentation', 'sample', 'compile', 'new_document', 'export_presentation'].includes(operation(request))) refuse(new Error(await response.text().catch(() => 'no text')))
  }
  const lost = (request: Request) => { if (requests.has(request)) requests.set(request, request.failure()?.errorText ?? 'failed') }
  page.on('request', sent).on('response', answered).on('requestfailed', lost)
  try {
    await page.goto('/', { waitUntil: 'domcontentloaded' })
    await Promise.race([refused, Promise.all([
      waitForCoreOperation(page, 'new_document'),
      page.getByRole('button', { name: 'New report', exact: true }).click(),
    ])])
    await expect(page.locator('.thumbnail')).toHaveCount(12)
    await Promise.race([refused, Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: 'Save PPTX', exact: true }).click(),
    ])])
    await expect(page.locator('.dirty-indicator')).toHaveCount(0)
  } catch (error) {
    const steps = [...requests].map(([request, state]) => `${operation(request)}: ${state}`).join(', ') || 'none'
    throw new Error(`The sample did not open. Core requests: ${steps}\n${error instanceof Error ? error.message : error}`, { cause: error })
  } finally {
    page.off('request', sent).off('response', answered).off('requestfailed', lost)
  }
}