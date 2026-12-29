/** Drafts of notes that could not be saved yet, kept in this webview's own
 * storage: the last 20 changed within 30 days, 5 MB together. */
const PREFIX = 'lms-note-recovery:'
const TTL_MS = 30 * 24 * 60 * 60 * 1000
const MAX_ENTRIES = 20
const MAX_BYTES = 5 * 1024 * 1024
const MAX_NOTE_BYTES = 1_000_000

interface RecoveryDraft {
  version: 1
  updatedAt: string
  text: string
}

const keyOf = (id: string) => `${PREFIX}${id}`
const bytesOf = (value: string) => new TextEncoder().encode(value).length

const parseDraft = (raw: string): RecoveryDraft | undefined => {
  try {
    const draft = JSON.parse(raw) as RecoveryDraft
    const current =
      draft.version === 1 &&
      typeof draft.text === 'string' &&
      Date.parse(draft.updatedAt) >= Date.now() - TTL_MS
    return current ? draft : undefined
  } catch {
    return undefined
  }
}

/** Drops expired and unreadable drafts, then the oldest over the limits. */
const prune = () => {
  const kept: { key: string; bytes: number; at: number }[] = []
  const keys = Object.keys(localStorage).filter((key) => key.startsWith(PREFIX))
  for (const key of keys) {
    const raw = localStorage.getItem(key) ?? ''
    const draft = parseDraft(raw)
    if (draft) kept.push({ key, bytes: bytesOf(raw), at: Date.parse(draft.updatedAt) })
    else localStorage.removeItem(key)
  }
  let total = 0
  kept
    .sort((a, b) => b.at - a.at)
    .forEach(({ key, bytes }, index) => {
      total += bytes
      if (index >= MAX_ENTRIES || total > MAX_BYTES) localStorage.removeItem(key)
    })
}

export const writeRecovery = (id: string, text: string) => {
  if (bytesOf(text) > MAX_NOTE_BYTES) return
  const draft: RecoveryDraft = { version: 1, updatedAt: new Date().toISOString(), text }
  try {
    localStorage.setItem(keyOf(id), JSON.stringify(draft))
  } catch {
    // Full: pruning makes room for the next write.
  }
  prune()
}

export const readRecovery = (id: string): string | null => {
  prune()
  const raw = localStorage.getItem(keyOf(id))
  return raw ? (parseDraft(raw)?.text ?? null) : null
}

export const clearRecovery = (id: string) => localStorage.removeItem(keyOf(id))
