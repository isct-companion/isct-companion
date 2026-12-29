import { Camera, ImageUp, Undo2 } from 'lucide-react'
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import {
  Button,
  ColorSwatch,
  FileButton,
  Group,
  Input,
  Stack,
  Text,
  TextInput,
} from '@mantine/core'
import { IconButton } from '@app/components/ui'
import { MatrixCamera } from '@app/features/school-account/MatrixCamera'
import {
  SavedSecretButtons,
  type useSavedSecret,
} from '@app/features/school-account/saved-secret'
import type { MatrixConfidence, MatrixVote } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import {
  MATRIX_COLUMNS,
  MATRIX_ROWS,
  MATRIX_SIZE,
  normalizeMatrixText,
  parseMatrixText,
  recognizeMatrixImage,
} from '@app/platform/matrix-ocr'
import { notify } from '@app/stores/notifications'
import styles from './settings.module.scss'

type Confidence = (MatrixConfidence | undefined)[]

const CONFIDENCE_NOTE = {
  high: 'settings.schoolAccounts.confidenceHigh',
  medium: 'settings.schoolAccounts.confidenceMedium',
  low: 'settings.schoolAccounts.confidenceLow',
} satisfies Record<MatrixConfidence, MessageKey>

/** What the colours of a scanned grid mean. */
const CONFIDENCE_LEGEND: { color: string; label: MessageKey }[] = [
  { color: 'var(--ok)', label: 'settings.schoolAccounts.greenHigh' },
  { color: 'var(--warn)', label: 'settings.schoolAccounts.yellowReview' },
  { color: 'var(--danger)', label: 'settings.schoolAccounts.redLowUnreadable' },
]

/** Of the letter grid, whose cells stay near square. */
const GRID_WIDTH = 520

const COLUMN_NAMES = Array.from({ length: MATRIX_COLUMNS }, (_, column) =>
  String.fromCharCode(65 + column)
)
const ROWS = Array.from({ length: MATRIX_ROWS }, (_, row) => row)

/** The cell an arrow key moves to; left and right run on across the rows. */
const ARROW_STEPS: Partial<Record<string, number>> = {
  ArrowLeft: -1,
  ArrowRight: 1,
  ArrowUp: -MATRIX_COLUMNS,
  ArrowDown: MATRIX_COLUMNS,
}

const replaced = (cells: string[], start: number, letters: string[]) =>
  cells.map((cell, index) => letters[index - start] ?? cell)

interface MatrixEditorProps {
  /** The letters typed so far. */
  value: string[]
  /** The saved Matrix, while the grid stands for it rather than a new one. */
  saved?: ReturnType<typeof useSavedSecret>
  disabled: boolean
  error?: ReactNode
  onScanState: (scanning: boolean) => void
  onBeginEdit: () => void
  onChange: (value: string[]) => void
  /** While a saved Matrix is being replaced: drops the new grid and keeps
   * the saved one. */
  onKeepSaved?: () => void
}

export function MatrixEditor({
  value,
  saved,
  disabled,
  error,
  onScanState,
  onBeginEdit,
  onChange,
  onKeepSaved,
}: MatrixEditorProps) {
  const [cameraOpen, setCameraOpen] = useState(false)
  const [recognizing, setRecognizing] = useState(false)
  /** How many cells of the image are read. Apart from `recognizing`: a late
   * report must not lock the grid again. */
  const [reading, setReading] = useState(0)
  const [confidence, setConfidence] = useState<Confidence>([])
  // A saved card stays one line until it is shown or changed.
  const [changing, setChanging] = useState(false)

  const cells = saved?.value ? [...saved.value.replace(/\s/g, '')] : value
  const masked = saved !== undefined && !saved.value
  const open = !masked || changing
  const scanning = cameraOpen || recognizing
  const locked = scanning || disabled

  useEffect(() => {
    onScanState(scanning)
    return () => onScanState(false)
  }, [scanning, onScanState])
  // Another grid's colours never show on what is typed next.
  const blank = masked || cells.every((cell) => !cell)
  useEffect(() => {
    if (blank) setConfidence([])
  }, [blank])

  const beginEdit = () => {
    setChanging(false)
    onBeginEdit()
  }

  /** Letters typed or pasted from `start` on, which no scan vouches for. */
  const write = (start: number, letters: string[]) => {
    beginEdit()
    if (!letters.length) return
    onChange(replaced(cells, start, letters))
    setConfidence((current) =>
      current.map((level, index) =>
        index >= start && index < start + letters.length ? undefined : level
      )
    )
  }

  const takeScan = (scan: MatrixVote[]) => {
    beginEdit()
    onChange(scan.map((cell) => cell.text))
    setConfidence(scan.map((cell) => cell.level))
    notify.info(t('settings.schoolAccounts.scanCompleteVerifyAllLetters'))
  }

  const load = async (text: string) => {
    try {
      const { cells, fromTitechApp } = await parseMatrixText(text)
      beginEdit()
      onChange(cells)
      setConfidence([])
      notify.info(
        fromTitechApp
          ? t('settings.credentialImport.matrixImportedFromTitechApp')
          : t('settings.schoolAccounts.matrixPastedVerifyItAgainst')
      )
    } catch (error) {
      notify.error(error)
    }
  }

  const recognize = async (file: File | null) => {
    if (!file || recognizing || disabled) return
    setRecognizing(true)
    setReading(0)
    try {
      const scan = await recognizeMatrixImage(file, setReading)
      if (scan.some((cell) => cell.text)) takeScan(scan)
      else notify.info(t('matrixCamera.noReadableLettersFoundCheck'))
    } catch (error) {
      notify.error(error)
    } finally {
      setRecognizing(false)
    }
  }

  return (
    <Stack gap="space3">
      {/* As wide as the grid under it: what the saved card offers beside its
          name, the ways to enter it again at the end. */}
      <Group gap="space5" maw={GRID_WIDTH} mih={30}>
        <Text size="sm" fw={600}>
          {t('settings.schoolAccounts.matrix')}
        </Text>
        <Text size="xs" c="muted">
          {masked ? MATRIX_SIZE : cells.filter(Boolean).length}/{MATRIX_SIZE}
        </Text>
        {saved && (
          <SavedSecretButtons
            saved={saved}
            show={t('common.show')}
            hide={t('common.hide')}
            disabled={locked}
          />
        )}
        {/* Where the saved card's eye was, so starting a new one moves nothing. */}
        {onKeepSaved && (
          <IconButton
            label={t('settings.schoolAccounts.keepSavedMatrix')}
            disabled={locked}
            onClick={onKeepSaved}
          >
            <Undo2 size={16} aria-hidden />
          </IconButton>
        )}
        {masked && (
          <Button
            variant="subtle"
            color={changing ? 'muted' : undefined}
            aria-expanded={changing}
            disabled={locked}
            onClick={() => setChanging(!changing)}
          >
            {t(changing ? 'common.cancel' : 'settings.credentialImport.change')}
          </Button>
        )}
        {open && (
          <Group gap="space2" wrap="nowrap" ml="auto">
            <Button
              variant="light"
              leftSection={<Camera size={14} aria-hidden />}
              disabled={locked}
              onClick={() => setCameraOpen(true)}
            >
              {t('settings.schoolAccounts.scanWithCamera')}
            </Button>
            <FileButton
              disabled={locked}
              onChange={(file) => void recognize(file)}
              accept="image/png,image/jpeg,image/webp,.heic,.heif"
            >
              {(props) => (
                // The label itself shows the progress, so it stays readable
                // instead of giving way to the Button's pending spinner.
                <Button
                  {...props}
                  variant="light"
                  leftSection={<ImageUp size={14} aria-hidden />}
                  aria-busy={recognizing || undefined}
                  disabled={disabled || recognizing}
                >
                  {recognizing
                    ? t('settings.schoolAccounts.readingCount70', { count: reading })
                    : t('settings.schoolAccounts.scanImage')}
                </Button>
              )}
            </FileButton>
          </Group>
        )}
        {cameraOpen && (
          <MatrixCamera
            onClose={() => setCameraOpen(false)}
            onComplete={(scan) => {
              setCameraOpen(false)
              takeScan(scan)
            }}
          />
        )}
      </Group>
      {/* The colours explain a scan; typed or pasted letters have none. */}
      {!masked && confidence.some((level) => level !== undefined) && (
        <Group
          gap="space6"
          aria-label={t('settings.schoolAccounts.recognitionConfidence')}
        >
          {CONFIDENCE_LEGEND.map(({ color, label }) => (
            <Group key={label} gap="space2">
              <ColorSwatch size={7} color={color} withShadow={false} />
              <Text size="xs" c="muted">
                {t(label)}
              </Text>
            </Group>
          ))}
          <Text size="xs" c="muted">
            {t('settings.schoolAccounts.uncoloredManualEntry')}
          </Text>
        </Group>
      )}
      {open && (
        <MatrixGrid
          cells={cells}
          masked={masked}
          confidence={confidence}
          disabled={locked}
          onWrite={write}
          onPasteAll={(text) => void load(text)}
        />
      )}
      {error && <Input.Error role="alert">{error}</Input.Error>}
    </Stack>
  )
}

interface MatrixGridProps {
  cells: string[]
  masked: boolean
  confidence: Confidence
  disabled: boolean
  /** Puts letters in from a cell on; a blank one empties it. */
  onWrite: (start: number, letters: string[]) => void
  onPasteAll: (text: string) => void
}

/** The Matrix in its 7×10 shape. A saved one keeps it, and typing over a cell
 * replaces the card. */
function MatrixGrid({
  cells,
  masked,
  confidence,
  disabled,
  onWrite,
  onPasteAll,
}: MatrixGridProps) {
  const inputs = useRef<(HTMLInputElement | null)[]>([])
  const firstBlank = cells.findIndex((letter) => !letter)

  const focus = (index: number) => inputs.current[index]?.focus()

  const noteOf = (index: number) => {
    if (masked) return t('settings.schoolAccounts.savedHidden')
    const level = confidence[index]
    return t(level ? CONFIDENCE_NOTE[level] : 'settings.schoolAccounts.manualEntry')
  }

  const type = (index: number, text: string) => {
    const letter = normalizeMatrixText(text).at(-1) ?? ''
    onWrite(index, [letter])
    if (letter) focus(index + 1)
  }

  const paste = (index: number, text: string) => {
    // A complete Matrix always replaces the grid from A1; shorter snippets
    // continue from the focused cell.
    if (text.replace(/\s/g, '').length >= MATRIX_SIZE) return onPasteAll(text)
    const letters = [...normalizeMatrixText(text)]
    onWrite(index, letters)
    if (letters.length) focus(Math.min(MATRIX_SIZE - 1, index + letters.length))
  }

  const move = (event: KeyboardEvent, index: number) => {
    const erasesPrevious = event.key === 'Backspace' && !cells[index]
    const step = erasesPrevious ? -1 : ARROW_STEPS[event.key]
    const target = index + (step ?? 0)
    if (!step || target < 0 || target >= MATRIX_SIZE) return
    event.preventDefault()
    if (erasesPrevious) onWrite(target, [''])
    focus(target)
  }

  return (
    <div
      className={styles.matrixGrid}
      style={{ maxWidth: GRID_WIDTH }}
      aria-label={t('settings.schoolAccounts.tokyoTechMatrix')}
    >
      <span />
      {COLUMN_NAMES.map((name) => (
        <b key={name}>{name}</b>
      ))}
      {ROWS.map((row) => (
        <div className={styles.matrixRow} key={row}>
          <b>{row + 1}</b>
          {COLUMN_NAMES.map((name, column) => {
            const index = row * MATRIX_COLUMNS + column
            return (
              <TextInput
                key={name}
                size="xs"
                classNames={{ input: styles.matrixCell }}
                ref={(element) => {
                  inputs.current[index] = element
                }}
                disabled={disabled}
                aria-label={`${name}${row + 1}`}
                data-trace-sensitive
                // The form focuses the first cell left blank.
                data-path={index === firstBlank ? 'matrix' : undefined}
                data-confidence={masked ? undefined : confidence[index]}
                title={noteOf(index)}
                value={masked ? '' : cells[index]}
                placeholder={masked ? '•' : ''}
                autoCapitalize="characters"
                autoComplete="off"
                spellCheck={false}
                inputMode="text"
                maxLength={1}
                onFocus={(event) => event.currentTarget.select()}
                onChange={(event) => type(index, event.target.value)}
                onPaste={(event) => {
                  event.preventDefault()
                  paste(index, event.clipboardData.getData('text'))
                }}
                onKeyDown={(event) => move(event, index)}
              />
            )
          })}
        </div>
      ))}
    </div>
  )
}
