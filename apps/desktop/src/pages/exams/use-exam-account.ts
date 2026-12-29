import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { desktopBridge } from '@app/api/desktop-bridge'
import type { ExamAccount } from '@app/generated/persistence'
import {
  examShareBusy,
  pastExamActions,
  type ExamAccountAction,
} from '@app/stores/exam-actions'
import { readExamsAgain } from './exam-queries'

/** The ScienceTokyoExam account, as Core's events and each action answer it.
 * `onSignedOut` runs whenever it turns out not to be connected. */
export function useExamAccount(active: boolean, onSignedOut: () => void) {
  const [account, setAccount] = useState<ExamAccount>()
  /** The action running; while it runs no other starts. */
  const [pending, setPending] = useState<ExamAccountAction>()
  /** Whether the site has answered for the account; until then the page goes by
   * what the device knew last. */
  const checked = useRef(false)

  const apply = (next: ExamAccount) => {
    setAccount(next)
    if (next.status !== 'connected') onSignedOut()
  }
  const change = async (action: ExamAccountAction) => {
    setPending(action)
    const next = await pastExamActions.changeAccount(action)
    setPending(undefined)
    if (next) apply(next)
    return Boolean(next)
  }

  const hear = useEffectEvent(apply)
  // Not through `askExamShare`: a call it counts would hold back the check.
  const recall = useEffectEvent(async () => {
    if (account) return
    // The check that follows says what is wrong.
    const known = desktopBridge.examShare({ kind: 'knownAccount' })
    const answer = await known.catch(() => undefined)
    if (answer?.kind === 'account') setAccount((now) => now ?? answer.value)
  })
  // Back in the foreground: read the account, then the views again.
  const refresh = useEffectEvent(async () => {
    if (examShareBusy() || document.visibilityState === 'hidden') return
    const next = await pastExamActions.readAccount()
    if (!next) return
    apply(next)
    // The first look only checks the account; the lists read for themselves.
    if (checked.current && next.status === 'connected') readExamsAgain()
    checked.current = true
  })
  useEffect(() => {
    if (!active) return
    const stop = desktopBridge.onExamAccount((next) => hear(next))
    void recall()
    const returned = () => void refresh()
    returned()
    window.addEventListener('focus', returned)
    document.addEventListener('visibilitychange', returned)
    return () => {
      stop()
      window.removeEventListener('focus', returned)
      document.removeEventListener('visibilitychange', returned)
    }
  }, [active])

  return { account, pending, change }
}
