import type { Element } from './types'

type Box = { x: number; y: number; width: number; height: number }

/**
 * What of an element has to stay on the page: the upright box around it as it is turned, or, where that box reaches over the edge, the frame with exchanged
 * sides of one that stands on its side. Where neither lies on the page, it is the frame. The core takes an element by the same three (`lies_on`).
 */
function drawn(element: Element, page: { width: number; height: number }): Box {
  const degrees = (element.type === 'shape' ? element.rotation : 'visual' in element ? element.visual?.rotation : 0) ?? 0
  if (!degrees) return element
  const sine = Math.abs(Math.sin(degrees * Math.PI / 180)), cosine = Math.abs(Math.cos(degrees * Math.PI / 180))
  const around = (width: number, height: number) => ({ x: element.x + (element.width - width) / 2, y: element.y + (element.height - height) / 2, width, height })
  const boxes = [around(element.width * cosine + element.height * sine, element.width * sine + element.height * cosine)]
  const turned = (degrees % 180 + 180) % 180
  if (turned >= 45 && turned < 135) boxes.push(around(element.height, element.width))
  return boxes.find((box) => box.x >= -0.01 && box.y >= -0.01 && box.x + box.width <= page.width + 0.01 && box.y + box.height <= page.height + 0.01) ?? element
}

/**
 * How far a selection can be moved on its page: `left` and `top` are zero or below, `right` and `bottom` zero or above. The frame of a turned object stands
 * upright. For a date that PowerPoint has turned at the side of a page it begins beyond the edge, so what is drawn sets the limits.
 */
export function moveLimits(elements: Element[], page: { width: number; height: number }) {
  const boxes = elements.map((element) => drawn(element, page))
  return {
    left: -Math.min(...boxes.map((box) => box.x)), right: page.width - Math.max(...boxes.map((box) => box.x + box.width)),
    top: -Math.min(...boxes.map((box) => box.y)), bottom: page.height - Math.max(...boxes.map((box) => box.y + box.height)),
  }
}
