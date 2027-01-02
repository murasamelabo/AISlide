import { expect, test } from '@playwright/test'
import type { Page } from '@playwright/test'
import AxeBuilder from '@axe-core/playwright'
import sharp from 'sharp'
import type { AislideDocument, Element, Slide } from '../../packages/client/types'
import { readFile } from 'node:fs/promises'
import { openWithoutDesign, waitForCoreOperation } from './fixtures'

test.setTimeout(90_000)

type Picture = Extract<Element, { type: 'picture' }>
const color = async (width: number, height: number, background: string) => sharp({ create: { width, height, channels: 3, background } }).png().toBuffer()
const pixels = { harbor: () => color(1200, 800, '#5a7896'), tower: () => color(900, 1200, '#285a3c') }
const cover = { title: '問い合わせ窓口の見直し', layout: 'cover' }

/** Follows the document that Studio has, from the answers of the core. */
function follow(page: Page) {
  const state: { document?: AislideDocument; sent: string[] } = { sent: [] }
  page.on('response', async (response) => {
    if (!response.url().endsWith('/api/core')) return
    const { op } = response.request().postDataJSON()
    state.sent.push(op)
    // An exchanged picture is prepared on a copy first.
    if (op !== 'apply_image_edit' && response.ok()) { const answer = await response.json().catch(() => null); if (answer?.document) state.document = answer.document }
  })
  return state
}

/** Opens a deck in the design `pop`, whose pictures have round corners, with these sections and, on its first slide, these elements. */
async function open(page: Page, sections: object[], elements: object[] = []) {
  const state = follow(page)
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Save PPTX', exact: true })).toBeEnabled({ timeout: 30_000 })
  const base64 = await page.evaluate(async ({ sections, elements }) => {
    const apiUrl = '/src/api.ts'
    const { core } = await import(apiUrl)
    const report = { title: '見本の計画', subtitle: '', period: '2026年12月', source: '架空の資料', sections }
    const compiled = await core({ op: 'compile', report, options: { design_preset: 'pop' } })
    compiled.deck.slides[0].elements.push(...elements)
    const document = await core({ op: 'new_document', id: 'pictures', deck: compiled.deck, report: compiled.report, parts: compiled.parts ?? [] })
    return (await core({ op: 'export_presentation', document })).base64 as string
  }, { sections, elements })
  await page.getByLabel('Open PPTX file', { exact: true }).setInputFiles({ name: 'pictures.pptx', mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation', buffer: Buffer.from(base64, 'base64') })
  await expect(page.locator('.document-name')).toContainText('pictures.pptx')
  await expect.poll(() => state.document?.deck.slides.length).toBe(sections.length)
  return state
}

const image = async (arrangement: string) => ({ base64: (await pixels.harbor()).toString('base64'), mime_type: 'image/png', alt: 'A quiet harbor', arrangement })
const pictureOf = (slide: Slide, id: string) => slide.elements.find((element): element is Picture => element.type === 'picture' && element.id === id)!
const frame = ({ x, y, width, height }: Picture) => ({ x, y, width, height })
/** What a picture of `size` pixels has from its place, how much its shown part is stretched one way there, and its alternative text. */
function place(picture: Picture, [wide, tall]: readonly [number, number]) {
  const { left = 0, right = 0, top = 0, bottom = 0 } = picture.crop ?? {}
  return { frame: frame(picture), look: picture.visual, stretched: (wide * (1 - left - right) / (tall * (1 - top - bottom)) / (picture.width / picture.height)).toFixed(2), alt: picture.alt }
}

const panel = (page: Page) => page.getByRole('dialog', { name: /^(Add|Replace) picture$/ })
async function replaceWith(page: Page, id: string, choose: (dialog: ReturnType<typeof panel>) => Promise<void>) {
  await page.getByRole('button', { name: `Select ${id}`, exact: true }).click()
  await page.getByRole('button', { name: 'Replace picture', exact: true }).click()
  await Promise.all([waitForCoreOperation(page, 'transaction'), choose(panel(page))])
  await expect(panel(page)).toHaveCount(0)
}
const fromDisk = (page: Page) => async () => { await page.getByLabel('Open image file', { exact: true }).setInputFiles({ name: 'IMG_0042.png', mimeType: 'image/png', buffer: await pixels.tower() }) }
const presetPhoto = (subject: string) => async (dialog: ReturnType<typeof panel>) => {
  await dialog.getByRole('button', { name: subject, exact: true }).click()
  await dialog.locator('.asset-actions .primary').click()
}

for (const arrangement of ['full', 'half']) {
  test(`another picture on a cover keeps the frame, the corners and the veil (${arrangement})`, async ({ page }) => {
    const state = await open(page, [{ ...cover, image: await image(arrangement) }])
    const before = state.document!.deck.slides[0]
    const id = before.elements.find((element) => element.id.endsWith('-picture'))!.id
    const was = pictureOf(before, id)
    expect(place(was, [1200, 800])).toMatchObject({ stretched: '1.00', alt: 'A quiet harbor' })
    for (const [choose, size] of [[fromDisk(page), [900, 1200]], [presetPhoto('Writing and planning'), [1920, 1280]]] as const) {
      await replaceWith(page, id, choose)
      await expect.poll(() => pictureOf(state.document!.deck.slides[0], id).base64 === was.base64).toBe(false)
      const slide = state.document!.deck.slides[0]
      expect(place(pictureOf(slide, id), size)).toEqual({ ...place(was, [1200, 800]), alt: '' })
      expect(slide.elements.filter((element) => element.id !== id)).toEqual(before.elements.filter((element) => element.id !== id))
      await expect(page.locator(`.slide-stage [data-element-id="${id}"] img`)).toHaveAttribute('alt', '')
      await page.getByRole('button', { name: 'Undo', exact: true }).click()
      await expect.poll(() => state.document!.deck.slides[0]).toEqual(before)
    }
    await expect(page.getByRole('alert')).toHaveCount(0)
  })
}

test('another picture on a content slide keeps the frame and the corners and loses the words about the old one', async ({ page }) => {
  const state = await open(page, [{ title: '窓口を一つにする', layout: 'statement', body: ['答えを自分で探せる'] }], [{ type: 'picture', id: 'harbor', x: 700, y: 160, width: 400, height: 400, base64: (await pixels.harbor()).toString('base64'), mime_type: 'image/png', alt: 'A quiet harbor',
    crop: { left: 0, right: 1 / 3, top: 0, bottom: 0 }, visual: { picture_mask: 'round_rect', adjustments: [{ name: 'adj', value: 12000 }] } }])
  const before = state.document!.deck.slides[0]
  const was = pictureOf(before, 'harbor')
  expect(place(was, [1200, 800])).toMatchObject({ look: { picture_mask: 'round_rect' }, stretched: '1.00', alt: 'A quiet harbor' })
  await replaceWith(page, 'harbor', fromDisk(page))
  await expect.poll(() => pictureOf(state.document!.deck.slides[0], 'harbor').base64 === was.base64).toBe(false)
  const slide = state.document!.deck.slides[0]
  expect(place(pictureOf(slide, 'harbor'), [900, 1200])).toEqual({ ...place(was, [1200, 800]), alt: '' })
  expect(slide.review?.accessibility?.harbor?.description ?? '').toBe('')
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(() => state.document!.deck.slides[0]).toEqual(before)
})

test('a photo goes to the place that the cover of a report has for it, and elsewhere it is an ordinary picture', async ({ page }) => {
  const state = await open(page, [cover, { title: '進め方', layout: 'process', items: [{ label: '調べる' }, { label: '決める' }, { label: '始める' }] }])
  const before = state.document!.deck
  const add = async (subject: string, operation: string) => {
    await page.getByRole('button', { name: 'Add picture', exact: true }).click()
    await Promise.all([waitForCoreOperation(page, operation), presetPhoto(subject)(panel(page))])
    await expect(panel(page)).toHaveCount(0)
  }
  await add('Sea and change', 'update_report')
  await expect.poll(() => state.document!.deck.slides[0].elements.some((element) => element.type === 'picture' && element.id.endsWith('-picture'))).toBe(true)
  expect(state.document!.deck.slides[1]).toEqual(before.slides[1])
  await expect(page.getByLabel('Alt text', { exact: true })).toHaveValue('')
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(() => state.document!.deck).toEqual(before)
  await page.getByRole('button', { name: /^Slide 2:/ }).click()
  await add('Learning and research', 'transaction')
  const added = page.locator('.slide-stage [data-element-id^="picture-"] img')
  await expect(added).toHaveAttribute('alt', '')
  expect(await added.evaluate((image: HTMLImageElement) => [image.naturalWidth, image.naturalHeight])).toEqual([1920, 1280])
  await expect(page.getByRole('alert')).toHaveCount(0)
})

test('words about a photo on a cover are there for screen readers after it is saved and opened again', async ({ page }) => {
  const state = await open(page, [{ ...cover, image: { base64: 'photo:sea', mime_type: 'image/jpeg', alt: '' } }])
  const slide = () => state.document!.deck.slides[0]
  const id = slide().elements.find((element) => element.id.endsWith('-picture'))!.id
  const told = () => [pictureOf(slide(), id).alt, slide().review?.accessibility?.[id]?.decorative === true]
  expect(told()).toEqual(['', true])
  await page.getByRole('button', { name: `Select ${id}`, exact: true }).click()
  await page.getByLabel('Alt text', { exact: true }).fill('Waves with white foam')
  await page.getByRole('button', { name: 'Apply changes', exact: true }).click()
  await expect.poll(told).toEqual(['Waves with white foam', false])
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Save PPTX', exact: true }).click()])
  await expect(page.locator('.dirty-indicator')).toHaveCount(0)
  state.document = undefined
  await page.getByLabel('Open PPTX file', { exact: true }).setInputFiles(await download.path().then((path) => readFile(path)).then((buffer) => ({ name: 'again.pptx', mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation', buffer })))
  await expect.poll(() => state.document && told()).toEqual(['Waves with white foam', false])
})

test('the status line says why a photo is not in the place of the cover', async ({ page }) => {
  await openWithoutDesign(page)
  await page.getByRole('button', { name: 'Add picture', exact: true }).click()
  await Promise.all([waitForCoreOperation(page, 'transaction'), presetPhoto('Sea and change')(panel(page))])
  await expect(panel(page)).toHaveCount(0)
  await expect(page.locator('.slide-stage [data-element-id^="picture-"]')).toHaveCount(1)
  await expect(page.locator('.status-bar')).toContainText('Added as an ordinary picture, not in the place of the slide for one: the slides were made without a design')
  await expect(page.getByRole('alert')).toHaveCount(0)
})

test('the preset photos are found by their words in both languages, chosen with the keyboard and shown in small copies', async ({ page }, testInfo) => {
  const state = follow(page)
  await page.goto('/')
  await page.getByRole('button', { name: 'Add picture', exact: true }).click()
  const dialog = panel(page)
  const photos = dialog.locator('.photo-grid button')
  await expect(photos).toHaveCount(24)
  await expect(dialog.getByRole('group', { name: 'Business', exact: true }).getByRole('button')).toHaveCount(14)
  await expect(dialog.getByRole('group', { name: 'General', exact: true }).getByRole('button')).toHaveCount(10)
  await expect(dialog.getByText('Wikimedia Commons (CC0)', { exact: true })).toBeVisible()
  await expect.poll(() => photos.locator('img').evaluateAll((images: HTMLImageElement[]) => images.filter((image) => image.complete && image.naturalWidth === 300 && image.naturalHeight === 200).length)).toBe(24)
  expect(state.sent.filter((operation) => operation !== 'create_presentation')).toEqual(['preset_photos'])
  for (const [width, height] of [[1440, 960], [390, 844]]) {
    await page.setViewportSize({ width, height })
    const results = await new AxeBuilder({ page }).include('.asset-panel').withTags(['wcag2a', 'wcag2aa', 'wcag21aa']).analyze()
    expect(results.violations).toEqual([])
    expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true)
    await dialog.screenshot({ path: testInfo.outputPath(`photos-${width}.png`) })
  }
  const search = dialog.getByLabel('Search photos', { exact: true })
  for (const [words, subject] of [['pencil notebook', 'Writing and planning'], ['風車', 'Energy and climate']]) {
    await search.fill(words)
    await expect(photos).toHaveCount(1)
    await expect(photos).toHaveAccessibleName(subject)
  }
  await search.fill('no such photo')
  await expect(dialog.getByText('No matching photos', { exact: true })).toBeVisible()
  await expect(dialog.getByRole('button', { name: 'Add picture', exact: true })).toBeDisabled()
  await search.fill('風車')
  await search.press('Tab')
  await page.keyboard.press('Tab')
  await expect(photos).toBeFocused()
  await expect(photos).toHaveAccessibleDescription('Wind turbines on a field at sunrise')
  await page.keyboard.press('Space')
  await expect(photos).toHaveAttribute('aria-pressed', 'true')
  await expect(dialog.getByRole('status')).toHaveText('Wind turbines on a field at sunrise')
  await page.keyboard.press('Tab')
  await page.keyboard.press('Enter')
  await expect(dialog).toHaveCount(0)
  await expect(page.locator('.slide-stage [data-element-id^="picture-"]')).toHaveCount(1)
})
