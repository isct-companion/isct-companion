import { useEffect, useState } from 'react'
import {
  getDocument,
  GlobalWorkerOptions,
  PasswordResponses,
  type PDFDocumentProxy,
} from 'pdfjs-dist/legacy/build/pdf.mjs'
import workerUrl from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url'
import { errorText } from '@app/lib/error-text'

GlobalWorkerOptions.workerSrc = workerUrl
// Copied beside the bundle by vite.config.ts. Without CMaps, text in
// non-embedded Japanese fonts (common in LMS handouts) silently disappears.
const pdfjsData = (folder: string) => new URL(`pdfjs/${folder}/`, document.baseURI).href
const pdfjsAssets = {
  cMapUrl: pdfjsData('cmaps'),
  cMapPacked: true,
  standardFontDataUrl: pdfjsData('standard_fonts'),
  wasmUrl: pdfjsData('wasm'),
  iccUrl: pdfjsData('iccs'),
}

/** The PDF at `src` with its own worker, open while the reader is shown. By an
 * effect, not the query cache: a cached document would keep the worker. */
export function usePdf(src: string) {
  const [pdf, setPdf] = useState<PDFDocumentProxy>()
  // Height/width of each page; mixed portrait/landscape decks are common.
  const [ratios, setRatios] = useState<number[]>([])
  const [error, setError] = useState('')
  // A PDF that needs its open password, as a browser's viewer asks for it.
  const [locked, setLocked] = useState<{
    wrong: boolean
    unlock: (password: string) => void
  }>()
  useEffect(() => {
    let disposed = false
    setError('')
    setLocked(undefined)
    const task = getDocument({
      url: src,
      disableAutoFetch: true,
      ...pdfjsAssets,
    })
    task.onPassword = (unlock: (password: string) => void, reason: number) => {
      if (!disposed)
        setLocked({
          wrong: reason === PasswordResponses.INCORRECT_PASSWORD,
          unlock: (password) => {
            unlock(password)
            setLocked(undefined)
          },
        })
    }
    void task.promise
      .then(async (doc) => {
        if (disposed) return
        setLocked(undefined)
        const ratioOf = async (number: number) => {
          const size = (await doc.getPage(number)).getViewport({ scale: 1 })
          return size.height / size.width
        }
        const first = await ratioOf(1)
        if (disposed) return
        const known = Array<number>(doc.numPages).fill(first)
        setRatios(known)
        setPdf(doc)
        // Page sizes only need each page's dictionary, not its content.
        for (let number = 2; number <= doc.numPages && !disposed; number++) {
          known[number - 1] = await ratioOf(number)
          if (number % 20 === 0 || number === doc.numPages)
            if (!disposed) setRatios([...known])
        }
      })
      .catch((e) => {
        if (!disposed) setError(errorText(e))
      })
    return () => {
      disposed = true
      // Activity keeps state on hide, but its effect cleanup closes this worker.
      setPdf(undefined)
      void task.destroy()
    }
  }, [src])
  return { pdf, ratios, error, locked }
}
