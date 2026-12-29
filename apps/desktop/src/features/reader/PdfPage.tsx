import { Text } from '@mantine/core'
import { useIntersection } from '@mantine/hooks'
import { useEffect, useRef, useState } from 'react'
import { TextLayer, type PDFDocumentProxy } from 'pdfjs-dist/legacy/build/pdf.mjs'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import styles from './reader.module.scss'

// Canvas budget per page: sharp on Retina without unbounded memory.
const MAX_DPR = 2
const MAX_PIXELS = 4_000_000

interface PdfPageProps {
  pdf: PDFDocumentProxy
  number: number
  width: number
  ratio: number
}

/** One page, drawn while it is near the viewport. */
export function PdfPage({ pdf, number, width, ratio }: PdfPageProps) {
  const paper = useRef<HTMLDivElement>(null)
  const text = useRef<HTMLDivElement>(null)
  const { ref: seen, entry } = useIntersection({ rootMargin: '200px' })
  const visible = entry ? entry.isIntersecting : number === 1
  const [error, setError] = useState('')
  // Leaving the viewport releases the decoded bitmap.
  useEffect(() => {
    if (visible) return
    paper.current?.querySelectorAll('canvas').forEach((canvas) => {
      canvas.width = 0
      canvas.height = 0
    })
    paper.current?.replaceChildren()
    text.current?.replaceChildren()
  }, [visible])
  useEffect(() => {
    if (!visible) return
    setError('')
    let disposed = false
    let render:
      ReturnType<Awaited<ReturnType<PDFDocumentProxy['getPage']>>['render']> | undefined
    let layer: TextLayer | undefined
    // Draw off-screen and swap in when done, so resizing never flashes blank.
    const canvas = document.createElement('canvas')
    canvas.setAttribute('role', 'img')
    canvas.setAttribute('aria-label', `${t('lms.page')} ${number}`)
    void pdf
      .getPage(number)
      .then(async (sheet) => {
        if (disposed) return
        const initial = sheet.getViewport({ scale: 1 })
        const scale = Math.min(
          (width * Math.min(window.devicePixelRatio || 1, MAX_DPR)) / initial.width,
          Math.sqrt(MAX_PIXELS / (initial.width * initial.height))
        )
        canvas.width = Math.floor(initial.width * scale)
        canvas.height = Math.floor(initial.height * scale)
        render = sheet.render({
          canvas,
          viewport: sheet.getViewport({ scale }),
        })
        try {
          await render.promise
          if (disposed || !paper.current) return
          paper.current.querySelectorAll('canvas').forEach((old) => {
            old.width = 0
            old.height = 0
          })
          paper.current.replaceChildren(canvas)
          if (text.current) {
            const textScale = width / initial.width
            const next = document.createElement('div')
            text.current.style.setProperty('--total-scale-factor', String(textScale))
            layer = new TextLayer({
              textContentSource: sheet.streamTextContent(),
              container: next,
              viewport: sheet.getViewport({ scale: textScale }),
            })
            await layer.render()
            if (!disposed) text.current.replaceChildren(...next.childNodes)
          }
        } finally {
          sheet.cleanup()
        }
      })
      .catch((e) => {
        if (!disposed && e?.name !== 'RenderingCancelledException') setError(errorText(e))
      })
    return () => {
      disposed = true
      render?.cancel()
      layer?.cancel()
      if (!canvas.isConnected) {
        canvas.width = 0
        canvas.height = 0
      }
    }
  }, [pdf, number, width, visible])
  return (
    <div
      className={styles.lmsPdfPage}
      ref={seen}
      style={{ aspectRatio: `${1 / ratio}` }}
      data-pdf-page={number}
    >
      {error ? (
        <Text size="sm" c="danger" p="space6" role="alert">
          {error}
        </Text>
      ) : (
        <>
          <div ref={paper} className={styles.lmsPdfPaper} />
          <div ref={text} className={styles.lmsPdfText} />
        </>
      )}
    </div>
  )
}
