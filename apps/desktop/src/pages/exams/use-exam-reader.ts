import { useRef, useState } from 'react'
import type { ExamLocalDocument } from '@app/generated/persistence'
import { pastExamActions } from '@app/stores/exam-actions'

export type ExamReaderState = ReturnType<typeof useExamReader>

/** The past paper on screen, and the one on its way. */
export function useExamReader() {
  const [file, setFile] = useState<ExamLocalDocument>()
  /** The document being opened; only its button spins. */
  const [opening, setOpening] = useState<string>()
  // The last document clicked wins: an earlier one still loading is dropped
  // when it arrives.
  const latest = useRef(0)
  const reading = file?.document.id

  const open = async (id: string) => {
    const own = ++latest.current
    setOpening(id)
    const opened = await pastExamActions.open(id)
    if (own !== latest.current) return
    setOpening(undefined)
    if (opened) setFile(opened)
  }
  /** Reads the open document again without a sign of it. */
  const reread = async () => {
    if (!reading) return
    const own = ++latest.current
    const opened = await pastExamActions.open(reading)
    if (own === latest.current && opened) setFile(opened)
  }
  const close = () => {
    latest.current += 1
    setOpening(undefined)
    setFile(undefined)
  }
  /** Marks the document `id`, if it is still the one open. */
  const change = (
    id: string,
    update: (current: ExamLocalDocument) => ExamLocalDocument
  ) => setFile((current) => (current?.document.id === id ? update(current) : current))

  return {
    file,
    opening,
    reading,
    /** Something stands in the reader's place. */
    shown: Boolean(file || opening),
    open,
    reread,
    close,
    change,
  }
}
