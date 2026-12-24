import type { AxisOptions, ChartData, ChartDataLabels, ChartKind, ChartOptions, ChartSeries } from './types'

const extendedKinds: ChartKind[] = ['funnel', 'waterfall', 'histogram', 'box_whisker', 'treemap', 'sunburst']
const polarKinds: ChartKind[] = ['pie', 'doughnut', 'pie3d']
const highlightKinds: ChartKind[] = ['column', 'bar', 'line', 'pie', 'doughnut', 'column3d', 'bar3d', 'pie3d']
/** Where the labels of a kind can stand besides the middle of their marks. The core refuses any other place. */
const labelPlaces: Partial<Record<ChartKind, ChartDataLabels['position'][]>> = {
  column: ['inside_end', 'outside_end'], bar: ['inside_end', 'outside_end'], stacked_column: ['inside_end'], stacked_bar: ['inside_end'],
  percent_stacked_column: ['inside_end'], percent_stacked_bar: ['inside_end'], pie: ['inside_end', 'outside_end', 'best_fit'], pie3d: ['inside_end', 'best_fit'],
}

/** A document always holds a color for a series; only the input of the core may leave it out. */
export const seriesColor = (series: ChartSeries): string => series.color ?? '@accent1'

/** The first theme accent that no series of the chart has yet. */
export function freeAccent(series: ChartSeries[]): string {
  const accents = [1, 2, 3, 4, 5, 6].map((slot) => `@accent${slot}`)
  return accents.find((accent) => !series.some((entry) => entry.color === accent)) ?? accents[series.length % 6]
}

/** Whether categories of this chart can be highlighted: one series of columns, bars, a line or slices. */
export const canHighlight = (chart: ChartData): boolean => chart.series.length === 1 && highlightKinds.includes(chart.kind)

/** What a group of settings says, without the ones that say nothing. */
const said = (settings: object | null | undefined): string => JSON.stringify(Object.entries(settings ?? {}).filter(([, value]) => value != null && value !== false).sort())

/**
 * A pie has no axes, and the core refuses one that still has the settings of an axis. The exception is the value axis that the look has hidden behind the
 * values on the bars: the core takes back both and gives the pie labels of its own.
 */
function withoutAxes(options: ChartOptions): ChartOptions {
  const own = options.style && said(options.primary_axis) === said({ label_position: 'hidden' }) && said(options.data_labels) === said({ show_value: true })
  return { ...options, category_axis: undefined, secondary_axis: undefined, ...(own ? {} : { primary_axis: undefined }) }
}

/**
 * The labels of a chart that has become one of another kind. Only a slice has a share of the whole. Labels that told these and not the values go, because
 * the names alone stand at the axis.
 */
function labelsFor(kind: ChartKind, given: ChartDataLabels): ChartDataLabels | undefined {
  const labels = given.position && given.position !== 'center' && !labelPlaces[kind]?.includes(given.position) ? { ...given, position: undefined } : given
  if (!labels.show_percent || polarKinds.includes(kind)) return labels
  return labels.show_value ? { ...labels, show_percent: undefined, number_format: labels.number_format?.includes('%') ? undefined : labels.number_format } : undefined
}

/** The settings of a chart after a change of its kind, without those that the new kind cannot have. */
function turned(kind: ChartKind, before: ChartKind, options: ChartOptions): ChartOptions {
  if (extendedKinds.includes(kind)) return { ...options, primary_axis: undefined, secondary_axis: undefined, category_axis: undefined, data_labels: undefined }
  const next = polarKinds.includes(kind) && !polarKinds.includes(before) ? withoutAxes(options) : { ...options }
  // An axis of amounts has other numbers than one of shares.
  const shares = (name: ChartKind) => name.startsWith('percent_')
  if (next.primary_axis && shares(kind) !== shares(before)) next.primary_axis = { ...next.primary_axis, min: undefined, max: undefined, major_unit: undefined, minor_unit: undefined, log_base: undefined, number_format: undefined }
  // The core gives columns labels of their own for the shares that the look has written on the slices.
  const own = options.style && said(options.data_labels) === said({ show_percent: true })
  return next.data_labels && !own ? { ...next, data_labels: labelsFor(kind, next.data_labels) } : next
}

/**
 * Keeps a chart valid after an edit of its kind or data. The core refuses a look that does not fit, so what no longer fits goes. Which way the categories
 * run is left to the core, which turns their order when columns become bars, unless a person has set it.
 */
export function refitLook<Chart extends ChartData>(edited: Chart, previous: ChartData): Chart {
  const next = edited.options && edited.kind !== previous.kind ? { ...edited, options: turned(edited.kind, previous.kind, edited.options) } : edited
  const { style, ...options } = next.options ?? {}
  if (!style) return next
  if (extendedKinds.includes(next.kind)) return { ...next, options: { ...options, style: { text_size: style.text_size, text_color: style.text_color, gridlines: style.gridlines, fall_color: style.fall_color } } }
  const highlight = canHighlight(next) ? style.highlight?.filter((index) => index < next.categories.length) : undefined
  return { ...next, options: { ...options, style: { ...style, highlight: highlight?.length ? highlight : undefined } } }
}

export function numberFormat(value: unknown, format?: string | null): string {
  const numeric = Number(value)
  if (!Number.isFinite(numeric)) return String(value ?? '')
  if (!format || format.toLowerCase() === 'general') return String(Number(numeric.toPrecision(12)))
  const section = format.split(';')[numeric < 0 && format.includes(';') ? 1 : 0].replace(/\[[^\]]*\]/g, '')
  const decimal = section.match(/\.([0#]+)/)?.[1]
  const percent = section.includes('%')
  const negativeSection = numeric < 0 && format.includes(';')
  const magnitude = (negativeSection ? Math.abs(numeric) : numeric) * (percent ? 100 : 1)
  const scientific = /[Ee][+-]?0+/.test(section)
  const rendered = scientific ? magnitude.toExponential(Math.min(decimal?.length ?? 2, 12)) : new Intl.NumberFormat('en-US', { useGrouping: section.includes(','), minimumFractionDigits: Math.min(decimal?.replace(/#/g, '').length ?? 0, 12), maximumFractionDigits: Math.min(decimal?.length ?? 0, 12) }).format(magnitude)
  const literals = (value: string) => value.replace(/"([^"]*)"|\\(.)|[_*].|[0#?,.%Ee+]/g, (_token, quoted: string | undefined, escaped: string | undefined) => quoted ?? escaped ?? '')
  const pattern = section.match(/[0#?,]+(?:\.[0#?]+)?(?:[Ee][+-]?0+)?%?/)
  if (!pattern || pattern.index == null) return String(numeric)
  return `${literals(section.slice(0, pattern.index))}${rendered}${percent ? '%' : ''}${literals(section.slice(pattern.index + pattern[0].length))}`
}

export function axisDomain(options: AxisOptions | undefined, values: number[], zero = true, percent = false): [number, number] {
  const valid = values.filter((value) => Number.isFinite(value) && (!options?.log_base || value > 0))
  const minimum = valid.length ? Math.min(...valid) : options?.log_base ? 1 : 0
  const maximum = valid.length ? Math.max(...valid) : options?.log_base ? 10 : 1
  let low = options?.min ?? (options?.log_base || !zero ? minimum : Math.min(0, minimum))
  let high = options?.max ?? (percent ? 1 : options?.log_base || !zero ? maximum : Math.max(0, maximum))
  if (options?.log_base) {
    const base = options.log_base
    low = options.min ?? Math.pow(base, Math.floor(Math.log(Math.max(low, Number.MIN_VALUE)) / Math.log(base)))
    high = options.max ?? Math.pow(base, Math.ceil(Math.log(Math.max(high, Number.MIN_VALUE)) / Math.log(base)))
  }
  if (high <= low) {
    const delta = options?.log_base ? Math.max(low, 1) * (options.log_base - 1) : Math.max(Math.abs(low) * 0.1, 1)
    if (options?.max != null && options.min == null) low = options.log_base ? high / options.log_base : high - delta
    else high = low + delta
  }
  return [low, high]
}

export function axisTicks(options: AxisOptions | undefined, domain: [number, number], minor = false): number[] | undefined {
  const [minimum, maximum] = domain
  if (options?.log_base && !minor) {
    const base = options.log_base
    const first = Math.ceil(Math.log(minimum) / Math.log(base) - 1e-10)
    const count = Math.floor(Math.log(maximum) / Math.log(base) + 1e-10) - first + 1
    return count > 0 && count <= 128 ? Array.from({ length: count }, (_, index) => Math.pow(base, first + index)) : undefined
  }
  const unit = minor ? options?.minor_unit : options?.major_unit
  if (!unit || unit <= 0) return undefined
  const first = Math.ceil(minimum / unit) * unit
  const count = Math.floor((maximum - first) / unit + 1e-10) + 1
  if (!Number.isFinite(count) || count < 1 || count > 128) return undefined
  return Array.from({ length: count }, (_, index) => Number((first + index * unit).toPrecision(14)))
}

export function dataLabel(chart: ChartData, seriesIndex: number, index: number, labels?: ChartDataLabels | null): string {
  if (!labels) return ''
  const series = chart.series[seriesIndex]
  const value = series.values[index]
  const total = ['pie', 'pie3d', 'doughnut'].includes(chart.kind) ? series.values.reduce((sum, entry) => sum + entry, 0) : chart.series.reduce((sum, entry) => sum + entry.values[index], 0)
  return [labels.show_series_name ? series.name : '', labels.show_category_name ? chart.categories[index] : '', labels.show_value ? numberFormat(value, labels.number_format) : '', labels.show_percent ? numberFormat(total ? value / total : 0, labels.number_format?.includes('%') ? labels.number_format : '0%') : ''].filter(Boolean).join(' ')
}

export function waterfallData(chart: ChartData): { category: string; value: number; range: [number, number]; total: boolean }[] {
  if (chart.kind !== 'waterfall' || chart.options?.waterfall_totals == null || chart.series.length !== 1) return []
  const totals = new Set(chart.options.waterfall_totals)
  let running = 0
  return chart.categories.map((category, index) => {
    const value = chart.series[0].values[index]
    const total = totals.has(index)
    const start = total ? 0 : running
    running = total ? value : running + value
    return { category, value, range: [start, running], total }
  })
}

export function chartWarnings(chart: ChartData): string[] {
  const warnings: string[] = []
  if (chart.kind === 'funnel' || chart.kind === 'waterfall') warnings.push('Approximate chartEx preview; Office 2016+ native layout is not visually qualified')
  if (chart.kind === 'waterfall' && chart.options?.waterfall_totals == null) warnings.push('Missing explicit waterfall total markers')
  if (chart.kind.endsWith('3d')) warnings.push('3D preview: 2D projection')
  const limitedFormat = (format: string) => format.toLowerCase() !== 'general' && (!/[0#]/.test(format) || !/^[0#?,.E+%$()\- ;]*$/i.test(format.replace(/"[^"]*"|\\./g, '')))
  for (const [name, options] of [['primary', chart.options?.primary_axis], ['secondary', chart.options?.secondary_axis], ['category', chart.options?.category_axis]] as const) {
    if (options?.minor_unit) warnings.push(`${name} minor units ${chart.kind.startsWith('radar') ? 'are preserved, not previewed on radar' : 'are previewed as gridlines'}`)
    if (options?.number_format && limitedFormat(options.number_format)) warnings.push(`${name} number format uses a numeric preview subset`)
    if (options?.major_unit || options?.minor_unit) warnings.push(`${name} tick generation is capped at 128 per axis`)
  }
  if (chart.options?.data_labels?.position === 'best_fit') warnings.push('Best-fit label placement uses Recharts layout')
  if (chart.options?.data_labels?.number_format && limitedFormat(chart.options.data_labels.number_format)) warnings.push('Data-label number format uses a numeric preview subset')
  return warnings
}