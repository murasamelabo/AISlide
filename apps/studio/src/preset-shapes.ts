import definitions from '../../../crates/aislide-core/src/preset_shapes.json' with { type: 'json' }
import type { ShapeAdjustment } from './types'

/** The preset shapes from the definitions the core draws with (`preset_shapes.rs` explains them); `tools/preset-shapes.test.mjs` compares both. */
export type ShapePart = { d: string; fill: 'normal' | 'lighten' | 'none'; stroke: boolean }
export type Insets = { left: number; top: number; right: number; bottom: number }
type Definition = { adjust?: Record<string, number>; guides?: string[]; text: string; paths: { d: string; w?: number; h?: number; fill?: ShapePart['fill']; stroke?: boolean }[] }
type Lookup = (name: string) => number
type Point = [number, number]

const shapes = definitions as unknown as Record<string, Definition>
/** How much white a part that is filled with `lighten` adds. */
export const LIGHTER = 0.4

/** The adjustments that a user can turn, with their standard values. `hf` and `vf` only fit a star or a polygon into its frame. */
export function shapeAdjustments(preset: string): [ShapeAdjustment['name'], number][] {
  return Object.entries(shapes[preset]?.adjust ?? {}).filter(([name]) => name.startsWith('adj')) as [ShapeAdjustment['name'], number][]
}

const radians = (angle: number) => angle / 60000 * Math.PI / 180
const calculations: Record<string, (x: number, y: number, z: number) => number> = {
  '*/': (x, y, z) => x * y / z,
  '+-': (x, y, z) => x + y - z,
  '+/': (x, y, z) => (x + y) / z,
  '?:': (x, y, z) => x > 0 ? y : z,
  pin: (x, y, z) => y < x ? x : y > z ? z : y,
  abs: (x) => Math.abs(x),
  cos: (x, y) => x * Math.cos(radians(y)),
  sin: (x, y) => x * Math.sin(radians(y)),
  at2: (x, y) => Math.atan2(y, x) * 180 / Math.PI * 60000,
}

function values(definition: Definition, width: number, height: number, adjustments?: ShapeAdjustment[] | null): Lookup {
  const known: Record<string, number> = {
    l: 0, t: 0, r: width, w: width, b: height, h: height, hc: width / 2, vc: height / 2, ss: Math.min(width, height), cd2: 10800000, cd4: 5400000, '3cd4': 16200000,
    ...definition.adjust, ...Object.fromEntries((adjustments ?? []).filter(({ name }) => definition.adjust?.[name] !== undefined).map(({ name, value }) => [name, value])),
  }
  const value: Lookup = (name) => known[name] ?? (name.startsWith('wd') ? width / Number(name.slice(2)) : name.startsWith('hd') ? height / Number(name.slice(2)) : Number(name))
  for (const guide of definition.guides ?? []) {
    const [name, operation, ...operands] = guide.split(' ')
    const [x, y = 0, z = 0] = operands.map(value)
    known[name] = calculations[operation](x, y, z)
  }
  return value
}

function arc([fromX, fromY]: Point, [radiusX, radiusY]: Point, start: number, sweep: number): [Point, Point, Point][] {
  if (!radiusX && !radiusY || !sweep) return []
  const turned = (angle: number) => {
    if (!radiusX || !radiusY || radiusX === radiusY) return angle
    const turns = (Math.atan2(radiusX * Math.sin(angle), radiusY * Math.cos(angle)) - angle) / (2 * Math.PI)
    return angle + (turns - Math.round(turns)) * 2 * Math.PI
  }
  const first = turned(start), last = turned(start + sweep)
  const center: Point = [fromX - radiusX * Math.cos(first), fromY - radiusY * Math.sin(first)]
  const count = Math.max(1, Math.ceil(Math.abs(last - first) / (Math.PI / 2) - 1e-9))
  const step = (last - first) / count, reach = 4 / 3 * Math.tan(step / 4)
  const at = (angle: number): Point => [center[0] + radiusX * Math.cos(angle), center[1] + radiusY * Math.sin(angle)]
  return Array.from({ length: count }, (_, index) => {
    const begin = first + step * index, end = first + step * (index + 1)
    const [left, right] = [at(begin), at(end)]
    return [[left[0] - reach * radiusX * Math.sin(begin), left[1] + reach * radiusY * Math.cos(begin)], [right[0] + reach * radiusX * Math.sin(end), right[1] - reach * radiusY * Math.cos(end)], right]
  })
}

/** What a shape draws, in the pixels of its frame. An unknown preset is drawn as its frame. */
export function shapeParts(preset: string, width: number, height: number, adjustments?: ShapeAdjustment[] | null): ShapePart[] {
  const definition = shapes[preset] ?? shapes.rect
  const value = values(definition, width, height, adjustments)
  return definition.paths.map((path) => {
    const scale = [width / (path.w ?? width), height / (path.h ?? height)]
    const text = (points: Point[]) => points.map((point) => point.map((position, axis) => Math.round(position * scale[axis] * 1000) / 1000 + 0).join(' ')).join(' ')
    const words = path.d.split(' ')
    let current: Point = [0, 0], result = '', index = 0
    const point = (): Point => [value(words[index++]), value(words[index++])]
    while (index < words.length) {
      const command = words[index++]
      if (command === 'A') {
        const radii = point(), [start, sweep] = point()
        for (const curve of arc(current, radii, radians(start), radians(sweep))) { current = curve[2]; result += `C${text(curve)}` }
        continue
      }
      const points = command === 'Z' ? [] : command === 'C' ? [point(), point(), point()] : [point()]
      current = points.at(-1) ?? current
      result += command + text(points)
    }
    return { d: result, fill: path.fill ?? 'normal', stroke: path.stroke ?? true }
  })
}

/** How far the area that a shape leaves for its text lies from the sides of its frame. */
export function shapeTextInsets(preset: string, width: number, height: number, adjustments?: ShapeAdjustment[] | null): Insets {
  const definition = shapes[preset] ?? shapes.rect
  const [left, top, right, bottom] = definition.text.split(' ').map(values(definition, width, height, adjustments))
  return { left, top, right: width - right, bottom: height - bottom }
}
