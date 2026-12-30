/** A tutoring session this profile planned for itself (`tutoring.planned_sessions`). */
export interface PlannedSession { id: string; title: string; when: string }

/** The stored plans, soonest first, or null when the setting cannot be read as plans. */
export function parsePlannedSessions(value: unknown): PlannedSession[] | null {
  if (!Array.isArray(value) || !value.every((row): row is PlannedSession =>
    row && typeof row.id === 'string' && typeof row.title === 'string' &&
    typeof row.when === 'string' && Number.isFinite(Date.parse(row.when))
  )) return null
  return [...value].sort((a, b) => Date.parse(a.when) - Date.parse(b.when))
}
