import { Fragment, useContext, useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import type { Element, ElementPreview, RichParagraph, RichRun, RichSpacing, RunStyle, TextFormat, Theme, TextWarp } from './types'
import { fontScale, runStyle } from './design'
import { placeTabs, tabStops } from './tab-stops'
import type { TabStop } from './tab-stops'
import { core } from './api'
import { PreviewsLater, queuePreview } from './preview-queue'

const previewCache = new Map<string, ElementPreview>()

export function CoreElementPreview({ element, theme, label }: { element: Extract<Element, { type: 'chart' | 'text' | 'shape' }>; theme?: Theme; label: string }) {
  const key = JSON.stringify({ element, theme })
  const content = JSON.stringify({ element: { ...element, width: 0, height: 0 }, theme })
  const [state, setState] = useState<{ key: string; content: string; result?: ElementPreview; error?: string }>()
  const host = useRef<HTMLDivElement>(null)
  const later = useContext(PreviewsLater)
  useEffect(() => {
    let disposed = false
    let observer: IntersectionObserver | undefined
    let leave: (() => void) | undefined
    const show = (result: ElementPreview) => { if (!disposed) setState({ key, content, result }) }
    const draw = async () => {
      observer?.disconnect()
      try {
        // The slide and its small picture show the same chart, so the first of them has asked for both.
        let result = previewCache.get(key)
        if (!result) {
          result = await core<ElementPreview>({ op: 'render_element_preview', ...JSON.parse(key) })
          if (result.svg.length <= 262144) {
            if (previewCache.size >= 64) previewCache.delete(previewCache.keys().next().value!)
            previewCache.set(key, result)
          }
        }
        show(result)
      } catch (error) {
        if (!disposed) setState({ key, content, error: error instanceof Error ? error.message : 'Preview failed' })
      }
    }
    const known = previewCache.get(key)
    if (known) void Promise.resolve(known).then(show)
    else if (later && host.current) {
      observer = new IntersectionObserver((entries) => {
        leave?.()
        leave = entries[entries.length - 1].isIntersecting ? queuePreview(draw, true) : undefined
      })
      observer.observe(host.current)
    } else leave = queuePreview(draw, false)
    return () => { disposed = true; observer?.disconnect(); leave?.() }
  }, [key, content, later])
  const current = state?.key === key ? state : undefined
  // While only the frame changes, the last picture is stretched until the new one is there; an empty frame would flicker at every step of a resize.
  const shown = current ?? (state?.content === content && state.result ? state : undefined)
  const warnings = current?.result?.warnings.map((warning) => warning.message).join('; ')
  return <div ref={host} data-core-preview={current?.result ? 'ready' : current?.error ? 'error' : 'pending'} data-preview-warnings={warnings} title={warnings} style={{ width: element.width, height: element.height, overflow: 'hidden' }}>
    {shown?.result ? <img alt={label} draggable={false} src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(shown.result.svg)}`} style={{ width: '100%', height: '100%', display: 'block' }} /> : current?.error ? <span role="alert">{current.error}</span> : <span role="status" aria-label="Rendering preview" />}
  </div>
}

function WarpedText({ text, format, size, theme, warp, baseStyle }: { text: string; format?: TextFormat | null; size: number; theme?: Theme; warp: TextWarp; baseStyle?: RunStyle | null }) {
  const host = useRef<HTMLDivElement>(null)
  const [frame, setFrame] = useState<{ width: number; height: number; color: string; bold: boolean; padding: NonNullable<TextFormat['padding']> }>()
  useEffect(() => {
    const parent = host.current?.parentElement
    if (!parent) return
    const update = () => {
      const style = getComputedStyle(parent)
      const channels = style.color.match(/[\d.]+/g)?.slice(0, 3).map(Number) ?? [0, 0, 0]
      const next = { width: parent.clientWidth, height: parent.clientHeight, color: channels.map((channel) => Math.round(channel).toString(16).padStart(2, '0')).join('').toUpperCase(), bold: Number(style.fontWeight) >= 600, padding: { left: parseFloat(style.paddingLeft), right: parseFloat(style.paddingRight), top: parseFloat(style.paddingTop), bottom: parseFloat(style.paddingBottom) } }
      setFrame((previous) => JSON.stringify(previous) === JSON.stringify(next) ? previous : next)
    }
    update()
    const observer = new ResizeObserver(update)
    observer.observe(parent)
    return () => observer.disconnect()
  }, [text, format, size, theme, warp, baseStyle])
  const element: Extract<Element, { type: 'text' }> | undefined = frame && frame.width > 0 && frame.height > 0 ? { type: 'text', id: 'wordart-preview', x: 0, y: 0, width: frame.width, height: frame.height, text, font_size: size, color: frame.color, bold: frame.bold, format: { ...format, padding: frame.padding, placeholder: null, inherit_layout: false }, visual: { text_warp: warp } } : undefined
  return <div ref={host} style={{ position: 'absolute', inset: 0 }}>{element && <CoreElementPreview element={element} theme={theme} label={text} />}</div>
}

function spacing(value: RichSpacing | null | undefined, size: number): number | string | undefined {
  if (!value) return undefined
  return value.kind === 'points' ? `${value.value / 75}px` : size * value.value / 100000
}

/** The height of the lines of a paragraph, as the core gives it (`rich_text::paragraph_metrics`): never less than the text, unless PowerPoint took a part of it to fit the text into its frame. */
function lineHeight(value: RichSpacing | null | undefined, format?: TextFormat | null): number | string | undefined {
  if (value?.kind === 'points') return `max(${value.value / 75}px, 1em)`
  const reduction = (format?.autofit?.line_reduction ?? 0) / 100000
  return value || reduction ? Math.max((value?.value ?? 115000) / 100000, 1) - reduction : undefined
}

function ordinal(value: number, kind: RichParagraph['numbering']): string {
  let label = String(value)
  if (kind?.startsWith('alpha')) {
    label = ''
    for (let remaining = value; remaining > 0; remaining = Math.floor((remaining - 1) / 26)) label = String.fromCharCode(65 + (remaining - 1) % 26) + label
    if (kind.includes('Lc')) label = label.toLowerCase()
  } else if (kind?.startsWith('roman')) {
    label = ''
    let remaining = Math.min(value, 3999)
    for (const [amount, letters] of [[1000, 'M'], [900, 'CM'], [500, 'D'], [400, 'CD'], [100, 'C'], [90, 'XC'], [50, 'L'], [40, 'XL'], [10, 'X'], [9, 'IX'], [5, 'V'], [4, 'IV'], [1, 'I']] as const) {
      while (remaining >= amount) { label += letters; remaining -= amount }
    }
    if (kind.includes('Lc')) label = label.toLowerCase()
  }
  return kind === 'arabicPlain' ? label : kind === 'arabicParenBoth' ? `(${label})` : kind?.endsWith('ParenR') ? `${label})` : `${label}.`
}

/**
 * The lines of a text as they show (`rich_text::shown`): one behind a line break has the values of its paragraph, but no space before it and no
 * indent of its own, and the space after the paragraph stands after its last line.
 */
function shownLines(paragraphs: RichParagraph[]): RichParagraph[] {
  const none: RichSpacing = { kind: 'points', value: 0 }
  const lines: RichParagraph[] = []
  for (const paragraph of paragraphs) {
    const above = lines.at(-1)
    if (!paragraph.continued || !above) { lines.push(paragraph); continue }
    lines[lines.length - 1] = { ...above, space_after: none }
    lines.push({ ...above, runs: paragraph.runs, continued: true, indent: 0, space_before: none })
  }
  return lines
}

/**
 * The bullet or the number in front of each paragraph, counted as the core does (`rich_text::markers`): an empty paragraph shows none and is
 * not counted, and a number goes on from the one before it on its level that is numbered in the same way. A line behind a line break has none.
 */
function markers(paragraphs: RichParagraph[], format?: TextFormat | null): (string | null)[] {
  const lists: ({ kind: string; start: number; last: number } | undefined)[] = []
  return paragraphs.map((paragraph, index) => {
    if (paragraph.continued) return null
    const bullet = paragraph.bullet ?? format?.bullet ?? 'none'
    const next = paragraphs.findIndex((line, other) => other > index && !line.continued)
    const empty = paragraphs.slice(index, next < 0 ? undefined : next).every((line) => line.runs.every((run) => !run.text))
    if (empty && bullet === 'numbered') return null
    const level = paragraph.level ?? 0
    lists.length = level + 1
    if (bullet !== 'numbered') lists[level] = undefined
    if (empty || bullet === 'none') return null
    if (bullet === 'bullet') return paragraph.bullet_character ?? '\u2022'
    const kind = paragraph.numbering ?? 'arabicPeriod'
    const start = paragraph.number_start ?? 1
    const open = lists[level]
    const last = open?.kind === kind && open.start === start ? open.last + 1 : start
    lists[level] = { kind, start, last }
    return ordinal(last, kind)
  })
}

/** The left margin and the indent of a paragraph in pixels, as the core gives them (`rich_text::paragraph_indents`). */
function indents(paragraph: RichParagraph, format: TextFormat | null | undefined, size: number): [number, number] {
  const bullet = paragraph.bullet ?? format?.bullet ?? 'none'
  const [room, hanging] = bullet === 'none' ? [0, 0] : bullet === 'bullet' ? [1, -0.7] : [1.5, -1.5]
  const margin = paragraph.margin_left == null ? size * (room + 1.5 * (paragraph.level ?? 0)) : paragraph.margin_left / 9525
  return [margin, Math.max(paragraph.indent == null ? size * hanging : paragraph.indent / 9525, -margin)]
}

/** A tab is a space of its own, which `placeTabs` makes as wide as its stop is far. */
function withTabs(text: string): ReactNode {
  return text.split('\t').map((part, index) => <Fragment key={index}>{index > 0 && <span className="document-tab"> </span>}{part}</Fragment>)
}

function runsContent(runs: RichRun[], size: number, theme?: Theme): ReactNode[] {
  return runs.map((run, index) => {
    const field = 'field' in run && run.field && typeof run.field === 'object' && 'kind' in run.field ? String(run.field.kind) : undefined
    return <span key={index} lang={run.style?.language ?? undefined} data-field-kind={field} style={runStyle(run.style, theme, size)}>{run.text.includes('\t') ? withTabs(run.text) : run.text}</span>
  })
}

/** Runs with tabs. Where a tab ends hangs on the words in front of it as the browser lays them out, so the tabs are placed after that and before anything shows. */
function TabbedRuns({ stops, margin, children }: { stops: TabStop[]; margin: number; children: ReactNode }) {
  const host = useRef<HTMLSpanElement>(null)
  // After every change: the look of the words may come from any element around them.
  useLayoutEffect(() => {
    const runs = host.current
    const paragraph = runs?.closest('.document-paragraph')
    if (!runs || !paragraph) return
    let width = 0
    const place = () => { width = placeTabs(runs, stops, margin) }
    place()
    // The height does not matter. It changes with the lines that the tabs make.
    const observer = new ResizeObserver(([entry]) => { if (Math.abs(entry.contentRect.width - width) > 0.01) place() })
    observer.observe(paragraph)
    document.fonts.addEventListener('loadingdone', place)
    return () => { observer.disconnect(); document.fonts.removeEventListener('loadingdone', place) }
  })
  return <span ref={host} className="document-tabs">{children}</span>
}

/** The runs of a paragraph whose lines start at `margin`, and its first one `indent` further. */
function paragraphContent(paragraph: RichParagraph, size: number, theme: Theme | undefined, margin: number, indent: number) {
  const runs = runsContent(paragraph.runs, size, theme)
  return paragraph.runs.some((run) => run.text.includes('\t')) ? <TabbedRuns stops={tabStops(paragraph, margin, indent)} margin={margin}>{runs}</TabbedRuns> : runs
}

export function RichTextSurface({ text, format, size, theme, warp, baseStyle }: { text: string; format?: TextFormat | null; size: number; theme?: Theme; warp?: TextWarp | null; baseStyle?: RunStyle | null }) {
  if (warp && (text.includes('\t') || format?.paragraphs?.some((paragraph) => paragraph.tabs?.length))) return <span data-preview-warnings="WordArt with tab stops is unsupported; unwarped rich text displayed" title="WordArt with tab stops is unsupported; unwarped rich text displayed"><RichTextSurface text={text} format={format} size={size} theme={theme} baseStyle={baseStyle} /></span>
  if (warp) return <WarpedText text={text} format={format} size={size} theme={theme} warp={warp} baseStyle={baseStyle} />
  if (!text && !format?.paragraphs?.length && (!format?.bullet || format.bullet === 'none')) return null
  const paragraphs: RichParagraph[] = format?.paragraphs?.length ? shownLines(format.paragraphs) : text.split('\n').map((line) => ({ runs: [{ text: line }] }))
  const lead = markers(paragraphs, format)
  const scale = fontScale(format), drawn = size * scale
  return <>{paragraphs.map((sourceParagraph, index) => {
    const paragraph = { ...sourceParagraph, runs: sourceParagraph.runs.map((run) => {
      const style: RunStyle = { underline: format?.underline, ...baseStyle, ...Object.fromEntries(Object.entries(run.style ?? {}).filter(([, value]) => value != null)) }
      return { ...run, style: { ...style, font_size: (style.font_size ?? size) * scale } }
    }) }
    // The largest words of a paragraph give all its lines their height and the space around them (`rich_text::paragraph_metrics`), not the size of the frame.
    const largest = paragraph.runs.length ? Math.max(...paragraph.runs.map((run) => run.style.font_size)) : drawn
    const marker = lead[index]
    // The indents of a list do not shrink with its text.
    const [margin, indent] = indents(paragraph, format, size)
    // A bullet looks like the first run, but is neither underlined nor raised nor highlighted, and it may have a color of its own.
    const first = paragraph.runs.find((run) => run.text)?.style
    const look = { ...first, underline: undefined, baseline: undefined, highlight: undefined, color: paragraph.bullet_color ?? first?.color }
    return <Fragment key={index}>{index > 0 && '\n'}<div className="document-paragraph" data-level={paragraph.level ?? 0} style={{ fontSize: largest, textAlign: paragraph.alignment ?? format?.alignment, marginLeft: margin, textIndent: indent, lineHeight: lineHeight(paragraph.line_spacing, format), marginTop: index > 0 ? spacing(paragraph.space_before, largest) : undefined, marginBottom: index < paragraphs.length - 1 ? spacing(paragraph.space_after, largest) : undefined }}>
      {marker && <span className="document-list-marker" style={{ ...runStyle(look, theme, drawn), minWidth: Math.max(0, -indent) }}>{marker}</span>}
      {paragraphContent(paragraph, drawn, theme, margin, indent)}
      {paragraph.runs.every((run) => !run.text) && <br />}
    </div></Fragment>
  })}</>
}