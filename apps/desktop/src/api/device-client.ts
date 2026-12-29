import { QueryClient } from '@tanstack/react-query'

/**
 * The cache of what the device itself answers: files, folders, what the
 * system can do. Apart from Core's answers (`query-client`), which a commit
 * or a reload has read again as a whole; that must not repeat a download.
 * A caller says when its answer is out of date.
 */
export const deviceClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: Infinity,
      // The system reporting no network must not hold these back.
      networkMode: 'always',
      // A page left for a while still shows what it had open.
      gcTime: 60 * 60_000,
      retry: false,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
    mutations: { networkMode: 'always' },
  },
})
