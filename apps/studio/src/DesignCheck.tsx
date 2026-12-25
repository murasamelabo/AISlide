import { useState } from 'react'
import { Navigation, ScanSearch } from 'lucide-react'
import type { DocumentSession } from '../../../packages/client/index.mjs'
import type { DesignAdvice, PreflightFinding, PreflightReport } from './types'
import { Tool } from './Tool'

/** As many pages as one preflight takes. */
const PAGES = 8

export type DesignCheckProps = {
  session: DocumentSession
  /** The IDs of the slides in their order. */
  slides: string[]
  run: (action: (active: () => boolean) => Promise<void>) => Promise<void>
  onNavigate?: (slideId: string, elementId: string | null) => void
}

/** What says how the preview differs from PowerPoint, which is no question of the design. */
const aboutPreview = (code: string) => /_(APPROXIMATED|APPROXIMATION|PREVIEW|PREVIEWED)$/.test(code)

/** How many findings an answer has left out for want of room. The least severe go first, so none of the listed kinds is missing while there is information. */
const missing = ({ findings, findings_left_out = 0 }: PreflightReport) => findings.some((finding) => finding.severity === 'info') ? 0 : findings_left_out

/** `SLIDE_MOSTLY_EMPTY` as a person reads it. */
function named(code: string) {
  const words = code.toLowerCase().replaceAll('_', ' ')
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/** What the preflight says about the design of a deck: advice, which no deck has to follow, and the warnings about what may be wrong. */
export function DesignCheck({ session, slides, run, onNavigate }: DesignCheckProps) {
  const [report, setReport] = useState<{ advice: DesignAdvice[]; findings: PreflightFinding[]; crowded: number[]; leftOut: number } | null>(null)
  const check = () => run(async (active) => {
    const advice = new Map<string, DesignAdvice>()
    const findings: PreflightFinding[] = []
    const crowded: number[] = []
    let leftOut = 0
    const waiting = Array.from({ length: Math.ceil(slides.length / PAGES) }, (_, part) => slides.map((_, index) => index).slice(part * PAGES, (part + 1) * PAGES))
    for (let pages = waiting.shift(); pages; pages = waiting.shift()) {
      const result = await session.preflightPresentation({ page_indices: pages, include_preview_notices: false })
      if (!active()) return
      const more = missing(result)
      // One answer holds a limited number of findings, so pages that have more of them together are asked for one by one.
      if (more && pages.length > 1) { waiting.unshift(...pages.map((page) => [page])); continue }
      if (more) { crowded.push(...pages); leftOut += more }
      // The advice about the whole deck comes with every part of it.
      for (const piece of result.design_advice ?? []) advice.set(JSON.stringify(piece), piece)
      findings.push(...result.findings.filter((finding) => finding.severity !== 'info' && !aboutPreview(finding.code)))
    }
    setReport({ advice: [...advice.values()], findings, crowded, leftOut })
  })
  function entry(label: string, code: string, ids: string[], element: string | undefined, message: string, suggestions: string[]) {
    const place = ids.length === 0 ? 'Whole deck' : `${ids.length === 1 ? 'Slide' : 'Slides'} ${ids.map((id) => slides.indexOf(id) + 1).join(', ')}`
    return <li key={label}>
      <div className="design-check-piece"><strong>{named(code)}</strong> <span>{place}</span><p>{message}.</p><ul>{suggestions.map((suggestion) => <li key={suggestion}>{suggestion}</li>)}</ul></div>
      {onNavigate && ids.length > 0 && <Tool label={`Go to ${label}`} onClick={() => onNavigate(ids[0], ids.length === 1 && element ? element : null)}><Navigation /></Tool>}
    </li>
  }
  return <>
    <p>What might make the deck better to look at and easier to follow. A good deck may leave any of it as it is.</p>
    <Tool label="Check design" onClick={() => void check()}><ScanSearch /></Tool>
    {report && <>
      <p role="status">{`Design advice: ${report.advice.length}. Layout warnings: ${report.findings.length}.`}</p>
      {report.leftOut > 0 && <p className="warning" role="note">{`Not all warnings are listed: ${report.leftOut} more ${report.leftOut === 1 ? 'finding' : 'findings'} on ${report.crowded.length === 1 ? 'slide' : 'slides'} ${report.crowded.map((page) => page + 1).join(', ')} did not fit, the least severe first. Check again when some of the listed ones are settled.`}</p>}
      {report.advice.length > 0 && <ul className="object-tools-list" aria-label="Design advice">{report.advice.map((piece, index) => entry(`design advice ${index + 1}`, piece.code, piece.slide_ids, piece.element_ids[0], piece.message, piece.suggestions))}</ul>}
      {report.findings.length > 0 && <details><summary>Layout warnings</summary><ul className="object-tools-list" aria-label="Layout warnings">{report.findings.map((finding, index) => entry(`layout warning ${index + 1}`, finding.code, finding.affected_slide_ids, finding.scopes[0] === 'slide' ? finding.element_ids[0] : undefined, finding.message, finding.suggestions))}</ul></details>}
    </>}
  </>
}
