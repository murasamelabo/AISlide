import type { Element } from './types'

type Size = { width: number; height: number }
type Box = Size & { x: number; y: number }
/** How wide and how high what counts of a frame is: a part of its width and a part of its height, for each of the two. */
type Shares = { across: [number, number]; down: [number, number] }

const upright: Shares = { across: [1, 0], down: [0, 1] }
const covered = ({ x, y, width, height }: Box, { across, down }: Shares): Box => {
  const [wide, high] = [width * across[0] + height * across[1], width * down[0] + height * down[1]]
  return { x: x + (width - wide) / 2, y: y + (height - high) / 2, width: wide, height: high }
}

const degreesOf = (element: Element) => (element.type === 'shape' ? element.rotation : 'visual' in element ? element.visual?.rotation : 0) ?? 0
const onItsSide = (degrees: number) => { const turned = (degrees % 180 + 180) % 180; return turned >= 45 && turned < 135 }

/**
 * The frame of an element in a selection that is stretched by `across` and `down`, measured from the corner of the selection as `x` and `y` are. One of
 * `several` that stands on its side has its width along the height of the selection, as in a group. The core has the same rule (`placed`).
 */
export function stretched(element: Element, { x, y }: { x: number; y: number }, across: number, down: number, several: boolean): Box {
  const { width, height } = element
  if (!several || !onItsSide(degreesOf(element))) return { x: x * across, y: y * down, width: width * across, height: height * down }
  const [wide, high] = [width * down, height * across]
  return { x: (x + width / 2) * across - wide / 2, y: (y + height / 2) * down - high / 2, width: wide, height: high }
}

/**
 * What of an element has to stay on the page: the upright box around it as it is turned, or, where that box reaches over the edge, the frame with exchanged
 * sides of one that stands on its side. Where neither lies on the page, it is the frame. The core takes an element by the same three (`lies_on`).
 */
function shares(element: Element, page: Size): Shares {
  const degrees = degreesOf(element)
  if (!degrees) return upright
  const sine = Math.abs(Math.sin(degrees * Math.PI / 180)), cosine = Math.abs(Math.cos(degrees * Math.PI / 180))
  const kinds: Shares[] = [{ across: [cosine, sine], down: [sine, cosine] }]
  if (onItsSide(degrees)) kinds.push({ across: [0, 1], down: [1, 0] })
  return kinds.find((kind) => {
    const box = covered(element, kind)
    return box.x >= -0.01 && box.y >= -0.01 && box.x + box.width <= page.width + 0.01 && box.y + box.height <= page.height + 0.01
  }) ?? upright
}

/**
 * How far a selection can be moved on its page: `left` and `top` are zero or below, `right` and `bottom` zero or above. The frame of a turned object stands
 * upright. For a date that PowerPoint has turned at the side of a page it begins beyond the edge, so what is drawn sets the limits.
 */
export function moveLimits(elements: Element[], page: Size) {
  const boxes = elements.map((element) => covered(element, shares(element, page)))
  return {
    left: -Math.min(...boxes.map((box) => box.x)), right: page.width - Math.max(...boxes.map((box) => box.x + box.width)),
    top: -Math.min(...boxes.map((box) => box.y)), bottom: page.height - Math.max(...boxes.map((box) => box.y + box.height)),
  }
}

/**
 * The size that a selection gets when its frame is drawn to `wanted`: as much of the change as its page has room for. Its upper left corner stays, and every
 * element in it takes its share. What is drawn of a turned one can have room where its upright frame has none, and its width and its height can both take
 * it to the same edge, so each limit is one for both together. The change goes straight on up to the first limit, and from there each side for itself.
 */
export function sizeWithin(elements: Element[], page: Size, wanted: Size): Size {
  const x = Math.min(...elements.map((element) => element.x)), y = Math.min(...elements.map((element) => element.y))
  const frame = { x, y, width: Math.max(...elements.map((element) => element.x + element.width)) - x, height: Math.max(...elements.map((element) => element.y + element.height)) - y }
  const goal = { width: Math.max(1, wanted.width), height: Math.max(1, wanted.height) }
  // Each limit: width * of the width + height * of the height may be `most`.
  const limits = elements.flatMap((element) => {
    const { across, down } = shares(element, page)
    const part = (start: number, length: number, whole: number) => (whole > 0 ? [start / whole, length / whole] : [0, 1])
    const [left, wide] = part(element.x - x, element.width, frame.width), [top, high] = part(element.y - y, element.height, frame.height)
    // The width and the height of the element, and half of what counts of it, each as a part of the width and a part of the height of the selection (`stretched`).
    const [ownWidth, ownHeight] = elements.length > 1 && onItsSide(degreesOf(element)) ? [[0, element.width / (frame.height || 1)], [element.height / (frame.width || 1), 0]] : [[wide, 0], [0, high]]
    const half = ([width, height]: [number, number]) => [0, 1].map((side) => (ownWidth[side] * width + ownHeight[side] * height) / 2)
    const middle = [left + wide / 2, top + high / 2], halfAcross = half(across), halfDown = half(down)
    return [
      { width: halfAcross[0] - middle[0], height: halfAcross[1], most: x }, { width: middle[0] + halfAcross[0], height: halfAcross[1], most: page.width - x },
      { width: halfDown[0], height: halfDown[1] - middle[1], most: y }, { width: halfDown[0], height: middle[1] + halfDown[1], most: page.height - y },
    ]
  })
  const taken = (limit: Size, size: Size) => limit.width * size.width + limit.height * size.height
  // An element that lies beyond the page already comes back to it by its frame.
  if (limits.some((limit) => taken(limit, frame) > limit.most + 0.01)) return { width: Math.max(1, Math.min(page.width - x, goal.width)), height: Math.max(1, Math.min(page.height - y, goal.height)) }
  const toward = (from: Size, to: Size): Size => {
    const change = { width: to.width - from.width, height: to.height - from.height }
    const share = Math.min(1, ...limits.filter((limit) => taken(limit, change) > 1e-9).map((limit) => Math.max(0, (limit.most - taken(limit, from)) / taken(limit, change))))
    if (share === 1) return to
    const along = (start: number, way: number) => (way * share ? Math.round((start + way * share) * 10000) / 10000 : start)
    return { width: along(from.width, change.width), height: along(from.height, change.height) }
  }
  let size = toward(frame, goal)
  // A side can make room for the other one, so each has a second turn.
  for (const side of ['width', 'height', 'width', 'height'] as const) size = toward(size, { ...size, [side]: goal[side] })
  return size
}
