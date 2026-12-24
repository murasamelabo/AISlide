import type { Element } from './types'
import { moveLimits } from './move-limits.ts'

/** How far a copy is set off from its source: 24px, or as much as is left where the page ends before that. The core refuses a copy that leaves the page. */
export function copyOffset(elements: Element[], page: { width: number; height: number }) {
  const { right, bottom } = moveLimits(elements, page)
  const room = (left: number) => Math.max(0, Math.min(24, left))
  return { dx: room(right), dy: room(bottom) }
}
