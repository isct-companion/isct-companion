/** The address when it is a web page's or file's, HTTPS only. */
export const safeUrl = (raw?: string | null): string | undefined => {
  try {
    const url = new URL(raw ?? '')
    return url.protocol === 'https:' ? url.href : undefined
  } catch {
    return undefined
  }
}
