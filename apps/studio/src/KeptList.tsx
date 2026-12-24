import './object-tools.css'

/** The core names at most this many in one answer. */
export const KEPT_LIMIT = 256

/** What a change left as it is, in the words of the core: each says what it is, where it stands and why. */
export function KeptList({ label, messages }: { label: string; messages: string[] }) {
  if (!messages.length) return null
  return <div className="object-tools-scroll" role="region" aria-label={label} tabIndex={0}>
    <ul className="kept-list">
      {messages.map((message, index) => <li key={index}>{message}</li>)}
      {messages.length >= KEPT_LIMIT && <li>There may be more.</li>}
    </ul>
  </div>
}
