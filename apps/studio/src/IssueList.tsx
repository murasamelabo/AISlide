import type { Issue } from './types'

export function IssueList({ issues }: { issues: Issue[] }) {
  return issues.length > 0 && <ul className="layout-issues">{issues.map((issue, index) => <li key={index} className={['error', 'warning'].includes(issue.severity) ? issue.severity : undefined}><strong>{issue.code}</strong><span>{issue.message}</span></li>)}</ul>
}
