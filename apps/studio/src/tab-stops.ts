import type { RichParagraph } from './types'

/** The distance between PowerPoint's default tab stops: one inch. */
const INCH = 96
/** Text that ends this close to a stop has reached it, and the next tab goes on to the stop behind. */
const SAME_PLACE = 0.05

/** A place in the text area, in pixels from its edge, for the text behind a tab. */
export type TabStop = { place: number; alignment: 'left' | 'center' | 'right' | 'decimal' }

/** The stops of a paragraph in their order: its own, and its margin when the first line hangs out of it, as in a list whose numbers were typed by hand. */
export function tabStops(paragraph: RichParagraph, margin: number, indent: number): TabStop[] {
  const stops = (paragraph.tabs ?? []).map((tab): TabStop => ({ place: tab.position / 9525, alignment: tab.alignment ?? 'left' }))
  if (indent < 0) stops.push({ place: margin, alignment: 'left' })
  return stops.sort((one, other) => one.place - other.place)
}

let ruler: CanvasRenderingContext2D | null = null

/** How wide a text is in the font of an element. The browser gives every piece of a line whole 64ths of a pixel. */
function widthOf(text: string, element: HTMLElement): number {
  ruler ??= document.createElement('canvas').getContext('2d')
  if (!ruler) return 0
  ruler.font = getComputedStyle(element).font
  return Math.ceil(ruler.measureText(text).width * 64) / 64
}

/** How wide the text behind a tab is, up to the next tab or, for a decimal stop, up to the point. */
function widthBehind(runs: HTMLElement, tab: HTMLElement, decimal: boolean): number {
  const texts = document.createTreeWalker(runs, NodeFilter.SHOW_TEXT)
  texts.currentNode = tab.firstChild ?? tab
  let width = 0
  while (texts.nextNode()) {
    const run = texts.currentNode.parentElement
    if (!run || run.classList.contains('document-tab')) break
    const [before, ...rest] = decimal ? (texts.currentNode.nodeValue ?? '').split('.') : [texts.currentNode.nodeValue ?? '']
    width += widthOf(before, run)
    if (rest.length) break
  }
  return width
}

/**
 * How far along its lines a place in an element lies from another one, which is so far to the right and so far down on the screen. Slides are scaled, shapes may be
 * turned, and a group may be stretched more in one direction, so that its turned shapes lean. It is nothing where the element does not show.
 */
function alongLine(element: HTMLElement): ((right: number, down: number) => number) | null {
  let matrix = new DOMMatrix()
  for (let node: HTMLElement | null = element; node; node = node.parentElement) matrix = new DOMMatrix(getComputedStyle(node).transform).multiply(matrix)
  const { a, b, c, d } = matrix, area = a * d - b * c
  return area ? (right, down) => (d * right - c * down) / area : null
}

function middle(element: HTMLElement): [number, number] {
  const box = element.getBoundingClientRect()
  return [box.left + box.width / 2, box.top + box.height / 2]
}

/**
 * Moves the text behind each tab of a paragraph to its stop, as the core does (`tabs.rs`). A tab is a space whose letter spacing ends there, so that wrapping
 * and alignment stay the browser's. Where a tab starts hangs on all the words in front of it, so one is placed after the other. The answer is the width of
 * the paragraph, or 0 as long as it does not show.
 */
export function placeTabs(runs: HTMLElement, stops: TabStop[], margin: number): number {
  const paragraph = runs.closest<HTMLElement>('.document-paragraph')
  if (!paragraph) return 0
  const width = parseFloat(getComputedStyle(paragraph).width) || 0
  const along = alongLine(paragraph)
  if (!width || !along) return 0
  const tabs = [...runs.querySelectorAll<HTMLElement>('.document-tab')].map((tab) => ({ tab, space: widthOf(' ', tab) }))
  const alignment = paragraph.style.textAlign
  // Stops are places in a left-aligned line; the line is moved as a whole afterwards.
  paragraph.style.textAlign = 'left'
  for (const { tab, space } of tabs) tab.style.letterSpacing = `${-space}px`
  for (const { tab, space } of tabs) {
    // The middle of a box stays its middle when the box is turned, and this one has no width yet.
    const [x, y] = middle(tab), [centerX, centerY] = middle(paragraph)
    const start = width / 2 + along(x - centerX, y - centerY)
    const reached = margin + start + SAME_PLACE
    const stop = stops.find(({ place }) => place > reached) ?? { place: (Math.floor(reached / INCH) + 1) * INCH, alignment: 'left' }
    const before = stop.alignment === 'left' ? 0 : SAME_PLACE + widthBehind(runs, tab, stop.alignment === 'decimal') / (stop.alignment === 'center' ? 2 : 1)
    // What has a stop beyond the frame goes on in the next line.
    const room = Math.min(Math.max(0, stop.place - margin - start - before), Math.max(0, width - start))
    tab.style.letterSpacing = `${room - space}px`
  }
  paragraph.style.textAlign = alignment
  return width
}
