import { create } from 'zustand'

/** A school page another page asked Web to open, and where Back leads. */
export interface WebRequest {
  from: 'timetable' | 'lectures'
  url: string
  /** Tells two requests for the same address apart. */
  at: number
}

export const useWebRequest = create<{ request: WebRequest | null }>(() => ({
  request: null,
}))

export const webRequest = {
  open: (url: string, from: WebRequest['from']) =>
    useWebRequest.setState({ request: { from, url, at: Date.now() } }),
  clear: () => useWebRequest.setState({ request: null }),
}
