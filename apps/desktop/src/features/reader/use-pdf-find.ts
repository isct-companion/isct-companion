import { useEffect, useRef, useState } from 'react'
import type { PDFDocumentProxy } from 'pdfjs-dist/legacy/build/pdf.mjs'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'

/** A page's text in lower case; undefined once the search is `superseded`. */
const pageText = async (
  pdf: PDFDocumentProxy,
  number: number,
  superseded: () => boolean
) => {
  const sheet = await pdf.getPage(number)
  // WKWebView supports stream readers but not ReadableStream async iteration.
  const reader = sheet.streamTextContent().getReader()
  const words: string[] = []
  try {
    for (;;) {
      const chunk = await reader.read()
      if (superseded()) {
        await reader.cancel()
        return undefined
      }
      if (chunk.done) break
      words.push(...chunk.value.items.map((item: { str?: string }) => item.str || ''))
    }
  } finally {
    reader.releaseLock()
  }
  return words.join(' ').toLocaleLowerCase()
}

/** Finding a word in `pdf`, page by page from the one shown. */
export function usePdfFind(
  src: string,
  pdf: PDFDocumentProxy | undefined,
  page: number,
  showPage: (number: number) => void
) {
  const [term, setTerm] = useState('')
  const [status, setStatus] = useState('')
  const [finding, setFinding] = useState(false)
  const task = useRef(0)
  /** Ends the search that is running, if any. */
  const cancel = () => {
    task.current++
    setFinding(false)
  }
  // Another document, or the reader hidden, ends it too.
  useEffect(() => () => void task.current++, [src])
  useEffect(() => setFinding(false), [src])
  const search = (next: string) => {
    cancel()
    setTerm(next)
    setStatus('')
  }
  /** Finds the next (1) or previous (-1) page with the term, wrapping. */
  const find = async (step: 1 | -1) => {
    const wanted = term.trim().toLocaleLowerCase()
    if (!wanted || !pdf) return
    const current = ++task.current
    setFinding(true)
    setStatus('')
    try {
      for (let offset = 0; offset < pdf.numPages; offset++) {
        const count = pdf.numPages
        const away = step * (offset + (status ? 1 : 0))
        const number = ((((page - 1 + away) % count) + count) % count) + 1
        const text = await pageText(pdf, number, () => current !== task.current)
        if (text === undefined) return
        if (text.includes(wanted)) {
          showPage(number)
          setStatus(`${t('lms.page')} ${number}`)
          return
        }
      }
      setStatus(t('lms.noMatches'))
    } catch (error) {
      if (current === task.current)
        setStatus(`${t('lms.searchUnavailable')} · ${errorText(error)}`)
    } finally {
      if (current === task.current) setFinding(false)
    }
  }
  return {
    term,
    status: finding ? t('lms.searching') : status,
    disabled: finding || !pdf || !term.trim(),
    search,
    find,
    cancel,
  }
}
