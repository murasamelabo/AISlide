import type { Issue } from './types'

/** These hold for every report. */
const general = ['FONT_PARITY_UNVERIFIED', 'AI_CONTENT_UNVERIFIED']

/** What the compiler says about this report alone: content that the slides show in another way than it stands there, or not at all. */
export const reportNotes = (issues: Issue[]) => issues.filter((issue) => !general.includes(issue.code))
