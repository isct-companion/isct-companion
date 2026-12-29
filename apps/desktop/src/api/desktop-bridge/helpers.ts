/** A file saved to Downloads by any desktop source. */
export type SavedDownload = { name: string; path: string }

export type InvokeNative = (
  command: string,
  payload?: Record<string, unknown>
) => Promise<unknown>
export type ListenNative = <T>(
  event: string,
  callback: (payload: T) => void
) => Promise<() => void>

/** Register before reading the initial snapshot. A live event supersedes a pending read. */
export function subscribe<T>(
  listen: ListenNative,
  event: string,
  decode: (payload: T) => T | undefined,
  callback: (payload: T) => void,
  snapshot?: () => Promise<T>,
  /** The first read failed, and no event has come since. */
  failed?: (error: unknown) => void
): () => void {
  let disposed = false
  let received = false
  let unlisten: (() => void) | undefined
  void listen<T>(event, (payload) => {
    if (disposed) return
    const decoded = decode(payload)
    if (decoded !== undefined) {
      received = true
      callback(decoded)
    }
  })
    .then(async (fn) => {
      if (disposed) return quietly(fn)
      unlisten = fn
      if (snapshot && !received) {
        const initial = await snapshot()
        if (!disposed && !received) callback(initial)
      }
    })
    .catch((error) => {
      if (!disposed && !received) failed?.(error)
    })
  return () => {
    disposed = true
    if (unlisten) quietly(unlisten)
  }
}

/** Tauri's unlisten throws, or rejects, once the runtime is gone (window closing, tests). */
export const quietly = (unlisten: () => unknown) => {
  try {
    void Promise.resolve(unlisten()).catch(() => undefined)
  } catch {
    // Already gone.
  }
}

/** `value` as what `command` promises, or the one error for an answer that is not. */
export function requireValid<T>(
  command: string,
  value: unknown,
  valid: (value: unknown) => value is T
): T {
  if (!valid(value)) throw new Error(`${command} returned an invalid result.`)
  return value
}
export const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)
const isBoolean = (value: unknown) => typeof value === 'boolean'
const isString = (value: unknown) => typeof value === 'string'

export const requireString = (command: string, value: unknown) =>
  requireValid(command, value, isString)

export const createBridgeCommands = (invoke: InvokeNative) => {
  const invokeCommand = async <T>(command: string, payload?: Record<string, unknown>) =>
    (await invoke(command, payload)) as T
  const result = async <T>(command: string, payload?: Record<string, unknown>) =>
    requireValid(command, await invokeCommand(command, payload), isRecord) as T
  const booleanCommand = async (command: string, payload?: Record<string, unknown>) =>
    requireValid(command, await invokeCommand(command, payload), isBoolean)
  return { invokeCommand, result, booleanCommand }
}

export type BridgeCommands = ReturnType<typeof createBridgeCommands>
