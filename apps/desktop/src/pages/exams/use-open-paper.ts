import { useState } from 'react'
import { pastExamActions } from '@app/stores/exam-actions'

/** Opens a past paper from the button that names it. It opens in the system's
 * own application, beside the app: a person works on it there, and the list
 * stays where it was. */
export function useOpenPaper(id: string) {
  const [opening, setOpening] = useState(false)
  const open = async () => {
    if (opening) return
    setOpening(true)
    await pastExamActions.open(id)
    setOpening(false)
  }
  return { opening, open: () => void open() }
}
