import { createContext } from 'react'

/** Whether the pictures inside wait until somebody sees them, and until those of the slide that somebody works on are there. The list of slides says so. */
export const PreviewsLater = createContext(false)

type Task = () => Promise<void>
const first: Task[] = []
const last: Task[] = []
let working = false

async function work() {
  for (let task = first.shift() ?? last.shift(); task; task = first.shift() ?? last.shift()) await task().catch(() => undefined)
  working = false
}

/**
 * The core draws one picture at a time. A task has its turn after those that wait already, and one for `later` after all others. It shows its own errors.
 * The answer takes it out of the queue as long as its turn has not come.
 */
export function queuePreview(task: Task, later: boolean): () => void {
  const line = later ? last : first
  line.push(task)
  if (!working) {
    working = true
    // The list of slides stands before the slide itself in the page, so its pictures ask first. The first turn comes when all of one change have asked.
    queueMicrotask(() => { void work() })
  }
  return () => {
    const place = line.indexOf(task)
    if (place >= 0) line.splice(place, 1)
  }
}
