import { useEffect, useState } from 'react'
import { keepPreviousData, skipToken, useQuery } from '@tanstack/react-query'
import { useWindowEvent } from '@mantine/hooks'
import { deviceClient } from '@app/api/device-client'
import type {
  AssignmentState,
  AssignmentWorkspace,
  CreatedWorkspace,
  HandInAvailability,
  HandInView,
} from '@app/generated/persistence'
import { useSubmissionGuard } from '@app/hooks/use-submission-guard'
import { wallNow } from '@app/lib/clock'
import {
  checkHandIn,
  deleteWorkspace,
  findWorkspace,
  openWorkspace,
  prepareSubmission,
  readHandInLimits,
  setWorkspaceSubmission,
  workspaceMissing,
} from './assignment-workspace'

interface HandInFacts {
  state?: AssignmentState
  availability?: HandInAvailability
  dueAt?: string
}

export type HandIn = ReturnType<typeof useHandIn>

/** The assignment's file limits, read from the LMS once `wanted` or on
 * `refetch`, and shared by all who show them. */
export function useHandInLimits(assignmentId: string, wanted: boolean) {
  return useQuery(
    {
      queryKey: ['hand-in-limits', assignmentId],
      queryFn: () => readHandInLimits(assignmentId),
      enabled: wanted,
    },
    deviceClient
  )
}

/** An assignment's folder on this device, and handing it in from there. */
export function useHandIn(
  assignmentId: string,
  { state, availability, dueAt }: HandInFacts
) {
  // Core answers for the state and dates the assignment has now.
  const queryKey = ['hand-in', assignmentId, state, availability]
  const {
    data: view,
    dataUpdatedAt,
    refetch,
  } = useQuery(
    {
      queryKey,
      queryFn: () => findWorkspace(assignmentId).catch(() => null),
      staleTime: 0,
      placeholderData: keepPreviousData,
    },
    deviceClient
  )
  const workspace = view?.workspace
  const hasFiles = Boolean(workspace?.submitFiles.length)
  const { data: limits } = useHandInLimits(
    assignmentId,
    hasFiles && availability === 'prepareDraft'
  )
  const { data: issues } = useQuery(
    {
      // Checked with every read of the folder: a file can change under its name.
      queryKey: ['hand-in-issues', assignmentId, dataUpdatedAt, limits],
      queryFn: hasFiles && limits ? () => checkHandIn(assignmentId, limits) : skipToken,
      placeholderData: keepPreviousData,
      gcTime: 0,
    },
    deviceClient
  )
  const { busy, error, run } = useSubmissionGuard()
  /** Attachments Core could not download when it created the workspace. */
  const [missing, setMissing] = useState<string[]>([])
  // The folder last seen, to tell one deleted in Finder from one never made.
  const [seen, setSeen] = useState<string>()
  if (workspace && workspace.name !== seen) setSeen(workspace.name)

  useEffect(() => {
    if (!dueAt) return
    const due = Date.parse(dueAt)
    if (!(due > wallNow())) return
    let timer: ReturnType<typeof setTimeout>
    const arm = () => {
      const delay = due - wallNow()
      if (delay <= 0) void refetch()
      else timer = setTimeout(arm, Math.min(delay, 2_147_483_647))
    }
    arm()
    return () => clearTimeout(timer)
  }, [dueAt, refetch])
  // Folders are also edited in Finder and VS Code; look again on return.
  useWindowEvent('focus', () => void refetch())

  const show = (next: AssignmentWorkspace) =>
    deviceClient.setQueryData<HandInView | null>(
      queryKey,
      (current) => current && { ...current, workspace: next }
    )
  /** Works on the folder there is. One that vanished becomes the notice about
   * it, not an OS error. */
  const withFolder = (work: (folder: AssignmentWorkspace) => Promise<unknown>) =>
    void run(async () => {
      if (!workspace) return
      try {
        await work(workspace)
      } catch (cause) {
        if (!workspaceMissing(cause)) throw cause
        await refetch()
      }
    })
  return {
    view,
    workspace,
    /** The folder that vanished outside the app. */
    lost: view && !workspace ? seen : undefined,
    limits,
    /** What the files, as they are handed in now, are over. */
    issues: hasFiles ? issues : undefined,
    missing,
    busy,
    error,
    /** Runs what creates the folder: making it, or adding files to it. */
    create: (work: () => Promise<CreatedWorkspace | null>) =>
      void run(async () => {
        const created = await work()
        if (!created) return
        setMissing(created.missing.map((file) => file.name))
        await refetch()
      }),
    openIn: (target: 'finder' | 'vscode') =>
      withFolder((folder) => openWorkspace(folder.path, target)),
    /** What is uploaded: the files themselves, or one ZIP of this name. */
    handInAs: (zip: boolean, zipName: string) =>
      withFolder(async (folder) =>
        show(await setWorkspaceSubmission(folder.path, zip, zipName))
      ),
    /** Queues the files for the LMS draft, then opens it. */
    prepare: (openDraft: (url: string) => void) =>
      withFolder(async (folder) => {
        const prepared = await prepareSubmission(folder.path, assignmentId)
        show(prepared.workspace)
        openDraft(prepared.url)
      }),
    remove: (path: string) =>
      void run(async () => {
        await deleteWorkspace(path)
        // Deleted here, so not "gone" however the reads that follow end.
        deviceClient.setQueryData<HandInView | null>(
          queryKey,
          (current) => current && { ...current, workspace: null }
        )
        setSeen(undefined)
        await refetch()
      }),
  }
}
