import type { Issue } from './types'

/** These hold for every report. */
const general = ['FONT_PARITY_UNVERIFIED', 'AI_CONTENT_UNVERIFIED']

/** What the compiler says about this report alone: content that the slides show in another way than it stands there, or not at all. */
export const reportNotes = (issues: Issue[]) => issues.filter((issue) => !general.includes(issue.code))

const list = (value: unknown): unknown[] => Array.isArray(value) ? value : []
const fields = (value: unknown) => (value && typeof value === 'object' ? value : {}) as Record<string, unknown>

/** Where a part that draws a list has its entries, which have IDs. */
const lists: Record<string, string> = { icon_rows: 'rows', agenda: 'items', open_steps: 'steps', rail_steps: 'steps', milestones: 'events' }

/** The name of the list with IDs in the data of a part, or nothing for any other part. */
export const entriesOf = (data: unknown): string | undefined => lists[String(fields(data).kind)]

/** The IDs of the sections, items, metrics and entries of parts of a report, which can be one that somebody has typed. */
export const reportIds = (report: unknown) => list(fields(report).sections).map(fields)
  .flatMap((section) => {
    const data = fields(fields(section.part).data)
    return [section, ...[section.items, section.metrics, data[entriesOf(data) ?? '']].flatMap(list).map(fields)]
  })
  .map((entry) => entry.id).filter((id): id is string => typeof id === 'string')
