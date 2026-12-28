import type { Issue } from './types'

/** These hold for every report. */
const general = ['FONT_PARITY_UNVERIFIED', 'AI_CONTENT_UNVERIFIED']

/** What the compiler says about this report alone: content that the slides show in another way than it stands there, or not at all. */
export const reportNotes = (issues: Issue[]) => issues.filter((issue) => !general.includes(issue.code))

const list = (value: unknown): unknown[] => Array.isArray(value) ? value : []
const fields = (value: unknown) => (value && typeof value === 'object' ? value : {}) as Record<string, unknown>

/** The IDs of the sections, items and metrics of a report, which can be one that somebody has typed. */
export const reportIds = (report: unknown) => list(fields(report).sections).map(fields)
  .flatMap((section) => [section, ...list(section.items).map(fields), ...list(section.metrics).map(fields)])
  .map((entry) => entry.id).filter((id): id is string => typeof id === 'string')
