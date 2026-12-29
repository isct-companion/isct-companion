import {
  QueryClient,
  useInfiniteQuery,
  useQueries,
  useQuery,
  type InfiniteData,
} from '@tanstack/react-query'
import { useDebouncedValue } from '@mantine/hooks'
import { desktopBridge } from '@app/api/desktop-bridge'
import { deviceClient } from '@app/api/device-client'
import type {
  ExamAction,
  ExamAnswer,
  ExamFreshness,
  ExamLibrary,
  ExamRequestCursor,
  ExamRequestPage,
  ExamSubject,
  ExamSubjectPage,
  ExamUploadFile,
} from '@app/generated/persistence'
import { askExamShare } from '@app/stores/exam-actions'

/**
 * What ScienceTokyoExam answered. It is a cache of its own beside Core's
 * (`query-client`): a commit on this device makes every Core answer suspect,
 * and must not send the partner's site a request. An answer is read again
 * when the page asks (`readExamsAgain`), and all go with the account.
 */
const examClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: Infinity,
      gcTime: Infinity,
      retry: false,
      retryOnMount: false,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
      // Core answers offline too, from what it keeps on the device.
      networkMode: 'always',
    },
  },
})
const LIBRARY = ['library']
const REQUESTS = ['requests']
type RequestPages = InfiniteData<ExamRequestPage, ExamRequestCursor | null>

/** Reads every answer on screen again, and the others when they next show:
 * back in the foreground, after an upload, in another language. */
export const readExamsAgain = () => {
  // From the start of the requests, not page by page.
  examClient.setQueriesData<RequestPages>(
    { queryKey: REQUESTS },
    (all) =>
      all && {
        pages: all.pages.slice(0, 1),
        pageParams: all.pageParams.slice(0, 1),
      }
  )
  void examClient.invalidateQueries()
}

/** Signing out forgets every answer, those still on their way included. */
export const forgetExams = () => examClient.clear()

/** Shows what a write answered with; a read still out cannot replace it. */
async function show<T>(queryKey: readonly unknown[], value: T) {
  await examClient.cancelQueries({ queryKey })
  examClient.setQueryData(queryKey, value)
}

/** How Core opens a subject: a course by its id, so Core can put its own
 * class's teachers first, or a search hit by its code. */
type SubjectAction = Extract<ExamAction, { kind: 'subject' | 'courseSubject' }>
type WithoutFreshness<A> = A extends SubjectAction ? Omit<A, 'freshness'> : never
/** One course's or subject's past papers: the page, or the subjects a course
 * maps to when there are several. */
type SubjectAnswer = { page?: ExamSubjectPage; subjects?: ExamSubject[] }
export type SubjectPapersState = SubjectAnswer & { failed?: boolean }
/** What a course's or a subject's papers are cached by, and how Core opens it. */
export interface PapersSource {
  key: string
  action: WithoutFreshness<SubjectAction>
}

const subjectKey = (key: string) => ['subject', key]
const asSubjectAnswer = (
  answer: Extract<ExamAnswer, { kind: 'subject' | 'subjects' }>
): SubjectAnswer =>
  answer.kind === 'subject' ? { page: answer.value } : { subjects: answer.value }
// The page says when papers did not load; a toast would repeat it for every
// course in the list.
const readSubject = async (action: SubjectAction) =>
  asSubjectAnswer(await askExamShare(action, ['subject', 'subjects'], { quiet: true }))
const shownSubject = (key: string) =>
  examClient.getQueryData<SubjectAnswer>(subjectKey(key))

/** Reads a subject again as it was opened: in the same order, and the one
 * chosen where a course maps to several. */
const again = (
  { key, action }: PapersSource,
  freshness: ExamFreshness
): SubjectAction => {
  const page = shownSubject(key)?.page
  return page
    ? { kind: 'subject', code: page.subject.code, classId: page.classId, freshness }
    : { ...action, freshness }
}
/** What Core keeps on the device shows at once, however old; the answer is a
 * recent one, for which Core asks the site at most once a day. */
const readSource = async (source: PapersSource) => {
  if (!shownSubject(source.key))
    examClient.setQueryData(
      subjectKey(source.key),
      await readSubject(again(source, 'kept'))
    )
  return readSubject(again(source, 'recent'))
}

/** The past papers of each source. */
export function useSubjectPapers(enabled: boolean, sources: readonly PapersSource[]) {
  const answers = useQueries(
    {
      queries: sources.map((source) => ({
        queryKey: subjectKey(source.key),
        queryFn: () => readSource(source),
        enabled,
      })),
    },
    examClient
  )
  const shown = new Map(sources.map(({ key }, index) => [key, answers[index]]))
  return (key: string): SubjectPapersState | undefined => {
    const answer = shown.get(key)
    return answer?.data ?? (answer?.isError ? { failed: true } : undefined)
  }
}
export const reloadSubject = (key: string) =>
  void examClient.refetchQueries({ queryKey: subjectKey(key) })
/** Asks the site itself, on the person's word; what is shown stays if it does
 * not answer. */
export const refreshSubject = async (source: PapersSource) => {
  const action = again(source, 'latest')
  const answer = await askExamShare(action, ['subject', 'subjects']).catch(
    () => undefined
  )
  if (!answer) return
  await show<SubjectAnswer>(subjectKey(source.key), asSubjectAnswer(answer))
}
/** Opens one of the subjects a course maps to in the course's place. */
export const chooseSubject = async (key: string, code: string) => {
  await examClient.cancelQueries({ queryKey: subjectKey(key) })
  await examClient
    .fetchQuery({
      queryKey: subjectKey(key),
      queryFn: () =>
        readSubject({ kind: 'subject', code, classId: null, freshness: 'recent' }),
      staleTime: 0,
    })
    // The subjects to choose from stay.
    .catch(() => undefined)
}

/** The person's library, read when it shows. */
export function useExamLibrary() {
  const query = useQuery(
    {
      queryKey: LIBRARY,
      queryFn: async () => (await askExamShare({ kind: 'library' }, ['library'])).value,
      // Opening the list again tries again after a failure.
      retryOnMount: true,
    },
    examClient
  )
  return { library: query.data, failed: query.isError }
}
export const refreshLibrary = () =>
  void examClient.invalidateQueries({ queryKey: LIBRARY })
export const showLibrary = (value: ExamLibrary) => show(LIBRARY, value)

/** The open requests, or the person's own, page by page. */
export function useExamRequests(mine: boolean) {
  const queryKey = [...REQUESTS, mine]
  const query = useInfiniteQuery(
    {
      queryKey,
      queryFn: async ({ pageParam }) =>
        (await askExamShare({ kind: 'requests', mine, cursor: pageParam }, ['requests']))
          .value,
      initialPageParam: null as ExamRequestCursor | null,
      getNextPageParam: (page) => page.cursor,
      // Others post requests: the list starts afresh each time it opens.
      gcTime: 0,
    },
    examClient
  )
  return {
    items: query.data?.pages.flatMap((page) => page.items),
    failed: query.isError && !query.data,
    reload: () => void query.refetch(),
    more: query.hasNextPage ? () => void query.fetchNextPage() : undefined,
    loadingMore: query.isFetchingNextPage,
    /** What a change to a request answered with: the list's first page. */
    show: (page: ExamRequestPage) =>
      show<RequestPages>(queryKey, { pages: [page], pageParams: [null] }),
  }
}

/** The subjects ScienceTokyoExam finds; undefined until it has answered for
 * this text. */
export function useSubjectSearch(needle: string, connected: boolean) {
  const [debounced] = useDebouncedValue(needle, 300)
  const query = useQuery(
    {
      queryKey: ['search', debounced],
      queryFn: async () =>
        (await askExamShare({ kind: 'search', query: debounced }, ['subjects'])).value,
      enabled: connected && Boolean(debounced),
      gcTime: 5 * 60_000,
    },
    examClient
  )
  if (!needle || !connected || needle !== debounced) return undefined
  return query.isError ? [] : query.data
}

/** The website's pages, which Core answers itself: the page links to them in
 * every account state, so they do not go with the account. Not through
 * `askExamShare`: a call it counts would hold back the first account read. */
export function useExamSite(active: boolean) {
  const query = useQuery(
    {
      queryKey: ['exam-share', 'site'],
      queryFn: async () => {
        const answer = await desktopBridge.examShare({ kind: 'site' })
        return answer.kind === 'site' ? answer.value : null
      },
      enabled: active,
    },
    deviceClient
  )
  return query.data ?? undefined
}

/** Whether Core would take these files, checked anew for each selection. */
export function useUploadReadiness(files: ExamUploadFile[], enabled: boolean) {
  const query = useQuery(
    {
      queryKey: ['exam-share', 'readiness', files],
      queryFn: async () =>
        (await askExamShare({ kind: 'uploadReadiness', files }, ['uploadReadiness']))
          .value,
      enabled,
      staleTime: 0,
      gcTime: 0,
    },
    deviceClient
  )
  return query.data
}
