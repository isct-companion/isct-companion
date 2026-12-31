import { useEffect, useState } from 'react'
import { errorCode } from '@app/api/native-error'
import type { SessionDecision, SessionReview } from '@app/generated/persistence'
import { useSubmissionGuard } from '@app/hooks/use-submission-guard'
import { sessionActions } from '@app/stores/session-actions'
import { sessionReview } from '@app/stores/session-review'

export interface SessionReviewProps {
  reviews: SessionReview[]
  /** The review a timetable block opened; the dialog then closes once that
   * one is settled. */
  named?: string
  /** The list is being read again: what it shows may be settled already. */
  pending: boolean
  /** Why reading it again failed: what it shows can be read, not decided. */
  failure?: string
}

/** The review chosen in the dialog, and what its buttons do. */
export function useSessionReview({
  reviews,
  named,
  pending,
  failure,
}: SessionReviewProps) {
  const only = reviews.length === 1 ? reviews[0].id : undefined
  const [chosen, setChosen] = useState(named ?? only)
  const [changed, setChanged] = useState(false)
  // The review the last decision was on: what came of it is said there only.
  const [decided, setDecided] = useState<string>()
  const { busy: saving, error, run } = useSubmissionGuard()
  const busy = saving || pending || failure !== undefined
  const review = reviews.find((row) => row.id === chosen)
  const told = review !== undefined && review.id === decided
  const finished = !busy && (!reviews.length || (named !== undefined && !review))

  useEffect(() => {
    if (finished) sessionReview.close()
  }, [finished])

  const choose = (id?: string) => {
    setChosen(id)
    setDecided(undefined)
  }
  const decide = ({ id, version }: SessionReview, decision: SessionDecision) =>
    void run(async () => {
      setChanged(false)
      setDecided(id)
      try {
        await sessionActions.decide(id, version, decision)
      } catch (cause) {
        // Settled or changed since it was shown: a refused write has every
        // view read again, and the person is asked again.
        if (errorCode(cause) !== 'conflict') throw cause
        setChanged(true)
      }
    })

  return {
    review,
    saving,
    busy,
    error: told ? error : '',
    changed: told && changed,
    finished,
    choose,
    /** Only a review picked from the list has a list to go back to. */
    back: named === undefined && reviews.length > 1 ? () => choose() : undefined,
    decide,
  }
}
