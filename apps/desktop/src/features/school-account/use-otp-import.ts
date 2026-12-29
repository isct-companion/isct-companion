import { useEffect, useRef, useState } from 'react'
import { errorCode } from '@app/api/native-error'
import { t } from '@app/i18n'
import { errorText } from '@app/lib/error-text'
import { importOtp, readOtpImage, type OtpImportAccount } from '@app/platform/otp-import'

/** How the setup reaches the app: the app sets it up at school, or it is
 * imported from where the person already has it. */
export type OtpBranch = 'help' | 'import'
/** Where an imported setup comes from. */
export type OtpSource = 'export' | 'paste'

interface OtpImportOptions {
  /** The setup in the field. It stays with the form that holds it. */
  value: string
  onChange: (value: string) => void
  /** Whether a setup is saved already. */
  saved: boolean
  onScanState: (scanning: boolean) => void
}

/** Reads a school OTP setup from a scan, an image or a paste, and says which
 * step of choosing one is on screen. */
export function useOtpImport({ value, onChange, saved, onScanState }: OtpImportOptions) {
  const [branch, setBranch] = useState<OtpBranch>('help')
  const [source, setSource] = useState<OtpSource>('export')
  const [camera, setCamera] = useState(false)
  const [reading, setReading] = useState(false)
  const [accounts, setAccounts] = useState<OtpImportAccount[]>([])
  const [error, setError] = useState('')
  // What the field holds was read: the account's name, or "" for a bare
  // secret. `null` until something is read.
  const [label, setLabel] = useState<string | null>(null)
  const [changing, setChanging] = useState(false)
  // Counts the reads: only the latest one shows what it found.
  const generation = useRef(0)

  const filled = Boolean(value.trim())
  // What the field holds was read and is waiting for Connect.
  const read = label !== null && filled
  // The chooser folds to one line once a setup is saved or read; Change
  // opens it again, to fix a wrong image or link.
  const choosing = changing || (filled ? !read : !saved)

  // A newly saved setup closes the chooser again.
  useEffect(() => setChanging(false), [saved])
  useEffect(
    () => () => {
      generation.current += 1
    },
    []
  )
  useEffect(() => {
    onScanState(camera || reading)
    return () => onScanState(false)
  }, [camera, reading, onScanState])

  // A good read from a scan, an image or a paste folds the chooser into one
  // line, like a saved setup. A typed entry read as the field loses focus
  // stays open: that blur is often the press on Connect, which must not move
  // away before the pointer comes up.
  const choose = (account: OtpImportAccount, fold = true) => {
    onChange(account.setup)
    // What was read lands in the paste field, so Change shows it there.
    setBranch('import')
    setSource('paste')
    setLabel(account.label || account.issuer)
    setAccounts([])
    setError('')
    setChanging(!fold)
  }
  // `typed` text is a setup link or secret, not a QR code, so a payload Core
  // cannot read is worded for what the person gave.
  const load = async (from: string | File, { typed = false, fold = true } = {}) => {
    const own = ++generation.current
    setError('')
    // Only decoding an image takes long enough to hold Connect back; text
    // is read at once, and Connect sends the field as it is anyway.
    if (typeof from !== 'string') setReading(true)
    try {
      const found = await importOtp(
        typeof from === 'string' ? from : await readOtpImage(from)
      )
      if (own !== generation.current) return
      if (found.length === 1) choose(found[0], fold)
      else setAccounts(found)
    } catch (reason) {
      if (own !== generation.current) return
      setError(
        typed && errorCode(reason) === 'otp-import-invalid'
          ? t('settings.credentialImport.notASetupLinkOrSecret')
          : errorText(reason)
      )
    } finally {
      if (own === generation.current) setReading(false)
    }
  }

  const type = (text: string) => {
    onChange(text)
    setLabel(null)
    setError('')
  }
  /** Drops a wrong entry and folds back to the saved setup. */
  const keepSaved = () => {
    generation.current += 1
    setReading(false)
    type('')
    setChanging(false)
  }

  return {
    branch,
    setBranch,
    source,
    setSource,
    camera,
    setCamera,
    reading,
    accounts,
    choose: (account: OtpImportAccount) => choose(account),
    dropAccounts: () => setAccounts([]),
    error,
    read,
    /** The line for a setup read and not connected yet. */
    readText: t('settings.credentialImport.readAccountReadyOnceConnected', {
      account: label || t('settings.credentialImport.otpSecret'),
    }),
    choosing,
    changing,
    setChanging,
    scan: (payload: string) => void load(payload),
    loadImage: (file: File) => void load(file),
    paste: (text: string) => void load(text, { typed: true }),
    /** A finished entry is read at once; Connect is only for whether the
     * school accepts it. */
    readTyped: () => {
      if (filled && label === null && !error)
        void load(value, { typed: true, fold: false })
    },
    type,
    keepSaved,
  }
}
