import { Minus, Plus, Search } from 'lucide-react'
import {
  Box,
  Button,
  Divider,
  NumberInput,
  PasswordInput,
  Select,
  Group,
  Stack,
  Text,
} from '@mantine/core'
import {
  getHotkeyHandler,
  useDebouncedValue,
  useElementSize,
  useMergedRef,
} from '@mantine/hooks'
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { IconButton } from '@app/components/ui'
import { t } from '@app/i18n'
import { FindBar } from './FindBar'
import { PdfPage } from './PdfPage'
import { ReaderMessage, ReaderTools } from './ReaderPane'
import { usePdf } from './use-pdf'
import { usePdfFind } from './use-pdf-find'
import { MAX_ZOOM, MIN_ZOOM, usePdfZoom } from './use-pdf-zoom'
import styles from './reader.module.scss'

const ZOOM_STEPS = [0.5, 0.75, 1, 1.25, 1.5, 2, 3]

interface ZoomToolsProps {
  zoom: number
  zoomTo: (zoom: number) => void
}

function ZoomTools({ zoom, zoomTo }: ZoomToolsProps) {
  return (
    <Group variant="tools">
      <IconButton
        variant="tool"
        label={t('common.zoomOut')}
        disabled={zoom <= MIN_ZOOM}
        onClick={() => zoomTo(zoom - 0.25)}
      >
        <Minus aria-hidden />
      </IconButton>
      <Select
        w={104}
        variant="unstyled"
        aria-label={t('lms.zoom')}
        value={String(zoom)}
        onChange={(value) => zoomTo(Number(value))}
        data={[...new Set([...ZOOM_STEPS, zoom])]
          .sort((a, b) => a - b)
          .map((value) => ({
            value: String(value),
            label: value === 1 ? t('lms.fitWidth') : `${Math.round(value * 100)}%`,
          }))}
      />
      <IconButton
        variant="tool"
        label={t('common.zoomIn')}
        disabled={zoom >= MAX_ZOOM}
        onClick={() => zoomTo(zoom + 0.25)}
      >
        <Plus aria-hidden />
      </IconButton>
    </Group>
  )
}

interface PasswordFormProps {
  /** The last password did not open the file. */
  wrong: boolean
  unlock: (password: string) => void
}

function PasswordForm({ wrong, unlock }: PasswordFormProps) {
  const [password, setPassword] = useState('')
  return (
    <Stack
      component="form"
      gap="spaceRowGap"
      w="min(100%, 320px)"
      mx="auto"
      my="spaceCard"
      onSubmit={(event) => {
        event.preventDefault()
        if (password) unlock(password)
      }}
    >
      <Text size="sm" c={wrong ? 'danger' : 'muted'} role={wrong ? 'alert' : undefined}>
        {t(wrong ? 'lms.pdfPasswordWrong' : 'lms.pdfNeedsPassword')}
      </Text>
      <PasswordInput
        value={password}
        autoComplete="off"
        autoFocus
        aria-label={t('lms.pdfPassword')}
        placeholder={t('lms.pdfPassword')}
        onChange={(event) => setPassword(event.currentTarget.value)}
      />
      <Button type="submit" disabled={!password}>
        {t('lms.openPdf')}
      </Button>
    </Stack>
  )
}

interface PdfDocumentProps {
  src: string
  title: string
  fileToolbar?: ReactNode
}

/** Continuous reading; only pages near the viewport own decoded canvases. */
export function PdfDocument({ src, title, fileToolbar }: PdfDocumentProps) {
  const host = useRef<HTMLDivElement>(null)
  const { pdf, ratios, error, locked } = usePdf(src)
  // The first size applies at once; later ones settle before pages re-render.
  const { ref: sized, width: room } = useElementSize({ box: 'content-box' })
  const [settled] = useDebouncedValue(room, 150)
  const width = Math.max(200, Math.round(settled || room || 600))
  const hostRef = useMergedRef(host, sized)
  const [page, setPage] = useState(1)
  const [pageInput, setPageInput] = useState('1')
  const [searchOpen, setSearchOpen] = useState(false)
  const searchToggle = useRef<HTMLButtonElement>(null)
  const { zoom, zoomTo } = usePdfZoom(host)
  const markPage = useCallback((number: number) => {
    setPage(number)
    setPageInput(String(number))
  }, [])
  const showPage = (number: number) => {
    host.current
      ?.querySelector(`[data-pdf-page="${number}"]`)
      ?.scrollIntoView({ block: 'start' })
    markPage(number)
  }
  const finder = usePdfFind(src, pdf, page, showPage)
  // By hand: Mantine's `useIntersection` watches one element, and the page
  // shown is the one with the most of itself in view.
  useEffect(() => {
    if (!pdf || !host.current || typeof IntersectionObserver === 'undefined') return
    const shown = new Map<number, number>()
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const number = Number((entry.target as HTMLElement).dataset.pdfPage)
          if (entry.isIntersecting) shown.set(number, entry.intersectionRatio)
          else shown.delete(number)
        }
        const best = [...shown].sort((a, b) => b[1] - a[1])[0]
        if (best) markPage(best[0])
      },
      { threshold: [0, 0.25, 0.5, 0.75, 1] }
    )
    host.current
      .querySelectorAll('[data-pdf-page]')
      .forEach((element) => observer.observe(element))
    return () => observer.disconnect()
  }, [pdf, markPage])
  const goToPage = () =>
    showPage(Math.max(1, Math.min(pdf?.numPages || 1, Number(pageInput) || page)))
  const closeSearch = () => {
    finder.cancel()
    setSearchOpen(false)
    searchToggle.current?.focus()
  }
  const content = () => {
    if (locked) return <PasswordForm wrong={locked.wrong} unlock={locked.unlock} />
    if (error)
      return (
        <Text size="sm" c="danger" role="alert">
          {error}
        </Text>
      )
    if (!pdf) return <ReaderMessage role="status">{t('lms.loadingPDF')}</ReaderMessage>
    return Array.from({ length: pdf.numPages }, (_, i) => (
      <PdfPage
        key={i}
        pdf={pdf}
        number={i + 1}
        width={width * zoom}
        ratio={ratios[i] ?? ratios[0]}
      />
    ))
  }
  return (
    <div className={styles.lmsPdfReader}>
      <ReaderTools>
        <Group gap="space4" role="toolbar" aria-label={t('lms.pdfTools')}>
          <Group variant="tools" className={styles.lmsPdfPagination}>
            <NumberInput
              classNames={{ input: styles.lmsPdfPageInput }}
              variant="unstyled"
              hideControls
              aria-label={t('lms.page')}
              min={1}
              max={pdf?.numPages || 1}
              value={pageInput}
              onChange={(value) => setPageInput(String(value))}
              onBlur={goToPage}
              onKeyDown={getHotkeyHandler([['Enter', goToPage]])}
            />
            <Text component="span" size="sm">
              / {pdf?.numPages || '—'}
            </Text>
          </Group>
          <ZoomTools zoom={zoom} zoomTo={zoomTo} />
          <IconButton
            variant="round"
            ref={searchToggle}
            label={t('lms.findInDocument')}
            aria-expanded={searchOpen}
            onClick={() => setSearchOpen((value) => !value)}
          >
            <Search aria-hidden />
          </IconButton>
        </Group>
        {fileToolbar && (
          <>
            <Divider orientation="vertical" />
            {fileToolbar}
          </>
        )}
      </ReaderTools>
      {searchOpen && (
        <FindBar
          term={finder.term}
          status={finder.status}
          disabled={finder.disabled}
          onTerm={finder.search}
          onFind={(step) => void finder.find(step)}
          onClose={closeSearch}
        />
      )}
      <div className={styles.lmsPdfDocument} ref={hostRef} aria-label={title}>
        <Box data-pdf-pages w={`${zoom * 100}%`} miw={200} mx="auto">
          {content()}
        </Box>
      </div>
    </div>
  )
}
