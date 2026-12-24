import type { Element } from './types'

/** How far a copy is set off from its source: 24px, or as much as is left where the page ends before that. The core refuses a copy that leaves the page. */
export function copyOffset(elements: Element[], page: { width: number; height: number }) {
  const room = (length: number, ends: number[]) => Math.max(0, Math.min(24, length - Math.max(...ends)))
  return { dx: room(page.width, elements.map((element) => element.x + element.width)), dy: room(page.height, elements.map((element) => element.y + element.height)) }
}
