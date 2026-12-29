export type OpenedContent = {
  id: string
  title: string
  kind: 'material' | 'official' | 'link' | 'note' | 'syllabus' | 'announcement'
  section?: string
  url?: string
}
export type ReadingState = {
  version: 3
  expanded: string[]
  scroll: number
  opened?: OpenedContent
  anchor?: { id: string; ratio: number }
  /** The lesson shown alone in the outline, by section id. */
  lesson?: number
}
const reading = new Map<string, ReadingState>()

const readSaved = (key: string): ReadingState | undefined => {
  try {
    const saved = sessionStorage.getItem(`lms-reading:${key}`)
    const value = JSON.parse(saved || 'null') as ReadingState | null
    return value?.version === 3 && Array.isArray(value.expanded) ? value : undefined
  } catch {
    return undefined
  }
}

/** Where a course was left, in this session. */
export const loadReading = (key: string) => reading.get(key) ?? readSaved(key)

export const persistReading = (key: string, deviceId: string, state: ReadingState) => {
  reading.delete(key)
  reading.set(key, state)
  for (const oldest of [...reading.keys()].slice(0, -8)) reading.delete(oldest)
  try {
    sessionStorage.setItem(`lms-reading:${key}`, JSON.stringify(state))
  } catch {
    /* Reading remains available in memory. */
  }
  try {
    const indexKey = `lms-reading-index:${deviceId}`
    const stored: unknown = JSON.parse(sessionStorage.getItem(indexKey) || '[]')
    const index = [
      ...(Array.isArray(stored)
        ? stored.filter((k) => typeof k === 'string' && k !== key)
        : []),
      key,
    ]
    index.slice(0, -8).forEach((k) => sessionStorage.removeItem(`lms-reading:${k}`))
    sessionStorage.setItem(indexKey, JSON.stringify(index.slice(-8)))
  } catch {
    /* Persistence is optional. */
  }
}
