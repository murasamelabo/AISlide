import type { Element } from './types'

/**
 * What the buttons of the toolbar add is made for a page of 1280 x 720 px. A smaller page has it at the same share of its sides, and on a larger one all of it is
 * larger, as an object is that the core creates for the page (`create_object` with `page`).
 */
export function placeOnPage<T extends Element>(element: T, page: { width: number; height: number }): T {
  const even = Math.min(page.width / 1280, page.height / 720)
  const across = even > 1 ? even : Math.min(page.width / 1280, 1), down = even > 1 ? even : Math.min(page.height / 720, 1)
  const placed = { ...element, x: element.x * across, y: element.y * down, width: element.width * across, height: Math.max(1, element.height * down) }
  if (even > 1 && 'font_size' in placed) placed.font_size = Math.min(placed.font_size * even, 120)
  if (even > 1 && placed.type === 'chart' && placed.options?.style?.text_size) placed.options = { ...placed.options, style: { ...placed.options.style, text_size: Math.min(placed.options.style.text_size * even, 40) } }
  return placed
}
