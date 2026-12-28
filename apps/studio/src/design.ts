import type { CSSProperties } from 'react'
import type { ChartKind, Element, RichSpacing, RunStyle, TextFormat, Theme } from './types'
import { contrastRatio, defaultThemeColors } from '../../../packages/client/index.mjs'
import { shapeTextInsets, type Insets } from './preset-shapes'

export function cssColor(value: string, theme?: Theme): string {
  return `#${value.startsWith('@') ? (theme?.colors[value.slice(1)] ?? defaultThemeColors[value.slice(1)] ?? '202525') : value}`
}

/** The color of the words of a table cell that state none, on the `fill` that the cell itself has (`effective_default_color` in the core): white in the first row and dark in the others, unless that is hard to read there. */
export function cellInk(row: number, fill: string | null | undefined, theme?: Theme): string {
  const usual = row === 0 ? '@lt1' : '@dk1'
  if (!fill || fill === 'none') return usual
  const on = (ink: string) => contrastRatio(cssColor(ink, theme).slice(1), cssColor(fill, theme).slice(1))
  if (on(usual) >= 4.5) return usual
  const dark = on('@dk1'), light = on('@lt1')
  return dark > light ? '@dk1' : light > dark ? '@lt1' : usual
}

export function displayFieldElement(element: Element, pageNumber?: number): Element {
  if (pageNumber == null || (element.type !== 'text' && element.type !== 'shape') || !element.format?.paragraphs?.some((paragraph) => paragraph.runs.some((run) => run.field?.kind === 'slidenum'))) return element
  const paragraphs = element.format.paragraphs.map((paragraph) => ({ ...paragraph, runs: paragraph.runs.map((run) => run.field?.kind === 'slidenum' ? { ...run, text: String(pageNumber) } : run) }))
  return { ...element, text: paragraphs.map((paragraph) => paragraph.runs.map((run) => run.text).join('')).join('\n'), format: { ...element.format, paragraphs } }
}

export function fontFamily(family?: string | null, theme?: Theme): string {
  const latin = family === '@major' ? theme?.fonts.major : family === '@minor' || !family ? theme?.fonts.minor : family
  return [latin ?? 'Aptos', theme?.fonts.east_asian ?? 'Yu Gothic', theme?.fonts.complex_script ?? 'Arial'].map((font) => JSON.stringify(font)).join(', ') + ', sans-serif'
}

/** What the sizes of a text are drawn with: PowerPoint shrank it to fit its frame (`autofit` in the core). */
export function fontScale(format?: TextFormat | null): number {
  return (format?.autofit?.font_scale ?? 100000) / 100000
}

/** What a line spacing of 100% is, as a multiple of the text size, and the spacing of a text that states none, in 1/1000 percent. The core has the same (`rich_text::SINGLE` and `OPEN`). */
const SINGLE_LINE = 1.2, OPEN_SPACING = 95833

/** The height of a line of text that states no spacing, as a multiple of its size. `OPEN_SPACING` stands for exactly this. The style sheets have it as `--open-line`. */
export const OPEN_LINE = 1.15

function percentLine(percent: number, reduction = 0): number {
  return (percent === OPEN_SPACING ? OPEN_LINE : Math.max(SINGLE_LINE * percent / 100000, 1)) - SINGLE_LINE * reduction
}
document.documentElement.style.setProperty('--open-line', String(OPEN_LINE))

/** The height of the lines of a paragraph, as the core gives it (`rich_text::line_height`): never less than the text, unless PowerPoint took a part of it to fit the text into its frame. Undefined where the style sheets give it. */
export function lineHeight(value: RichSpacing | null | undefined, format?: TextFormat | null): number | string | undefined {
  if (value?.kind === 'points') return `max(${value.value / 75}px, 1em)`
  const reduction = (format?.autofit?.line_reduction ?? 0) / 100000
  return value || reduction ? percentLine(value?.value ?? OPEN_SPACING, reduction) : undefined
}

/** The step of a field for a number. One from a presentation of PowerPoint, or that the form of a shape gives, is seldom on it, and the browser would not take the form then. */
export function fieldStep(value: number | null | undefined, step: number): number | 'any' {
  return value == null || Math.abs(value / step - Math.round(value / step)) < 1e-6 ? step : 'any'
}

/** The room that the form of a shape leaves around its words. A text, and a shape with connection sites of its own, has none. */
export function formInsets(element: Extract<Element, { type: 'text' | 'shape' }>): Insets {
  if (element.type === 'text' || element.visual?.connection_sites?.length) return { left: 0, right: 0, top: 0, bottom: 0 }
  const form = shapeTextInsets(element.preset, element.width, element.height, element.visual?.adjustments)
  return Boolean(element.visual?.flip_h) === Boolean(element.visual?.flip_v) ? form : { ...form, left: form.right, right: form.left }
}

/** The room between a frame and its words: the padding, or for a shape without one what its form leaves (`Element::content_frame_in` in the core). */
function textInsets(element: Extract<Element, { type: 'text' | 'shape' }>): Insets | undefined {
  const padding = element.format?.padding
  if (padding) return { left: padding.left ?? 0, top: padding.top ?? 0, right: padding.right ?? 0, bottom: padding.bottom ?? 0 }
  return element.type === 'text' || element.visual?.connection_sites?.length ? undefined : formInsets(element)
}

/**
 * How far the words of an element stand from where their padding leaves them, when the groups around it mirror it an odd number of times: the room that the
 * form leaves changes sides, and the words keep their width (`Element::content_frame_in` in the core). They can reach over the frame then, which no padding
 * can say.
 */
export function mirroredShift(element: Extract<Element, { type: 'text' | 'shape' }>): number {
  const form = formInsets(element)
  return form.right - form.left
}

export function textStyle(element: Extract<Element, { type: 'text' | 'shape' }>, theme?: Theme): CSSProperties {
  const insets = textInsets(element)
  return { fontSize: element.font_size * fontScale(element.format), fontFamily: fontFamily(element.format?.font_family, theme), color: cssColor(element.color, theme), fontWeight: element.bold ? 700 : 400, fontStyle: element.format?.italic ? 'italic' : 'normal', textDecoration: element.format?.underline ? 'underline' : 'none', textAlign: element.format?.alignment ?? 'left', ...(insets ? { paddingLeft: insets.left, paddingRight: insets.right, paddingTop: insets.top, paddingBottom: insets.bottom } : {}) }
}

export function runStyle(style: RunStyle | null | undefined, theme?: Theme, size = 24): CSSProperties {
  if (!style) return {}
  return Object.fromEntries(Object.entries({
    fontWeight: style.bold == null ? undefined : style.bold ? 700 : 400,
    fontStyle: style.italic == null ? undefined : style.italic ? 'italic' : 'normal',
    textDecoration: style.underline == null ? undefined : style.underline ? 'underline' : 'none',
    fontSize: style.font_size ?? undefined,
    color: style.color ? cssColor(style.color, theme) : undefined,
    fontFamily: style.font_family ? fontFamily(style.font_family, theme) : undefined,
    backgroundColor: style.highlight ? cssColor(style.highlight, theme) : undefined,
    verticalAlign: style.baseline == null ? undefined : `${style.baseline / 100000 * (style.font_size ?? size)}px`,
  }).filter(([, value]) => value !== undefined)) as CSSProperties
}

export const chartNames: Record<ChartKind, string> = { column: 'Column', bar: 'Bar', line: 'Line', pie: 'Pie', doughnut: 'Doughnut', area: 'Area', scatter: 'Scatter', stacked_column: 'Stacked column', stacked_bar: 'Stacked bar', percent_stacked_column: '100% stacked column', percent_stacked_bar: '100% stacked bar', combo: 'Combination', bubble: 'Bubble', radar: 'Radar', radar_filled: 'Filled radar', column3d: '3D column', bar3d: '3D bar', pie3d: '3D pie', funnel: 'Funnel', waterfall: 'Waterfall', histogram: 'Histogram', box_whisker: 'Box and whisker', treemap: 'Treemap', sunburst: 'Sunburst' }