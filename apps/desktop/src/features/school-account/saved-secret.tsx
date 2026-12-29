import { Check, Copy, Eye, EyeOff } from 'lucide-react'
import { useEffect, useRef, useState, type ComponentProps } from 'react'
import { Group, PasswordInput, type ActionIconProps } from '@mantine/core'
import type { SavedSecret } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { desktopBridge } from '@app/api/desktop-bridge'
import { errorCode } from '@app/api/native-error'
import { notify } from '@app/stores/notifications'
import { IconButton } from '@app/components/ui'
import { useBriefFlag } from '@app/hooks/use-brief-flag'

const SAVED_SECRET = '••••••••'

/** Runs a copy and says so for two seconds. Closing the system's prompt is
 * the person's own answer, so it says nothing. */
export function useSecretCopy() {
  const [copied, setCopied] = useBriefFlag()
  const copy = async (run: () => Promise<void> | undefined) => {
    try {
      await run()
      setCopied(true)
    } catch (error) {
      setCopied(false)
      if (errorCode(error) !== 'cancelled') notify.error(error)
    }
  }
  return { copied, copy }
}

/**
 * A saved secret the person can show or copy. Core reads it only after the
 * system confirmed the device's owner; once shown, copying it asks nothing
 * more. It is hidden again when the window is hidden or the page is left.
 */
export function useSavedSecret(secret: SavedSecret) {
  const [value, setValue] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const { copied, copy } = useSecretCopy()
  // Counts the hidings: a prompt answered after one shows nothing.
  const hidings = useRef(0)
  const hide = () => {
    hidings.current += 1
    setValue(null)
  }
  useEffect(() => {
    const hidden = () => {
      if (document.hidden) hide()
    }
    document.addEventListener('visibilitychange', hidden)
    const stop = desktopBridge.onSavedSecretsHidden(hide)
    return () => {
      document.removeEventListener('visibilitychange', hidden)
      stop?.()
      // A page left keeps its state (KeptPage) but hears of no hiding.
      hide()
    }
  }, [])
  const asking = async (run: () => Promise<void>) => {
    setBusy(true)
    try {
      await run()
    } finally {
      setBusy(false)
    }
  }
  return {
    value,
    busy,
    copied,
    hide,
    show: () =>
      asking(async () => {
        const before = hidings.current
        try {
          const text = (await desktopBridge.readSavedSecret(secret)) ?? null
          if (hidings.current === before) setValue(text)
        } catch (error) {
          if (errorCode(error) !== 'cancelled') notify.error(error)
        }
      }),
    copy: () =>
      asking(() =>
        copy(() =>
          value === null
            ? desktopBridge.copySavedSecret(secret)
            : desktopBridge.copyShownSecret(value)
        )
      ),
  }
}

interface SecretCopyButtonProps {
  copied: boolean
  disabled: boolean
  onCopy: () => void
  label?: string
  size?: ActionIconProps['size']
}

export function SecretCopyButton({
  copied,
  disabled,
  onCopy,
  label = t('settings.schoolAccounts.copy'),
  size,
}: SecretCopyButtonProps) {
  const shown = copied ? t('settings.credentialImport.copied') : label
  const Glyph = copied ? Check : Copy
  return (
    <IconButton size={size} label={shown} disabled={disabled} onClick={onCopy}>
      <Glyph size={16} aria-hidden />
    </IconButton>
  )
}

interface SavedSecretButtonsProps {
  saved: ReturnType<typeof useSavedSecret>
  disabled?: boolean
  /** The eye's name while the secret is hidden, and while it is shown. */
  show?: string
  hide?: string
}

/** The eye and the copy button of a saved secret. */
export function SavedSecretButtons({
  saved,
  disabled = false,
  show = t('common.showPassword'),
  hide = t('common.hidePassword'),
}: SavedSecretButtonsProps) {
  const hidden = saved.value === null
  const Glyph = hidden ? Eye : EyeOff
  const off = disabled || saved.busy
  return (
    <Group gap={0} wrap="nowrap">
      <IconButton
        size="sm"
        label={hidden ? show : hide}
        aria-pressed={!hidden}
        disabled={off}
        onClick={() => (hidden ? void saved.show() : saved.hide())}
      >
        <Glyph size={16} aria-hidden />
      </IconButton>
      <SecretCopyButton
        copied={saved.copied}
        disabled={off}
        onCopy={() => void saved.copy()}
      />
    </Group>
  )
}

interface SavedPasswordInputProps extends Omit<
  ComponentProps<typeof PasswordInput>,
  'value' | 'onChange' | 'placeholder' | 'visible' | 'onVisibilityChange'
> {
  saved: ReturnType<typeof useSavedSecret>
  kept: boolean
  value: string
  onEdit?: (value: string) => void
}

/** A password field with a saved password behind it. While `kept` and empty it
 * stands for the saved one: the eye and the copy button then reach that, and
 * the first edit replaces it. */
export function SavedPasswordInput({
  saved,
  kept,
  value,
  onEdit,
  ...props
}: SavedPasswordInputProps) {
  const [typedShown, setTypedShown] = useState(false)
  const standing = kept && !value
  return (
    <PasswordInput
      {...props}
      value={value || saved.value || ''}
      placeholder={kept ? SAVED_SECRET : ''}
      visible={standing ? saved.value !== null : typedShown}
      onVisibilityChange={setTypedShown}
      // The system must let a saved password out first, which can take a
      // moment, so its eye is ours; the copy button goes after it.
      rightSectionWidth={standing ? 64 : undefined}
      rightSection={
        standing && <SavedSecretButtons saved={saved} disabled={props.disabled} />
      }
      onChange={(event) => {
        // Editing a password on screen keeps it there; a new one starts hidden.
        if (standing) setTypedShown(saved.value !== null)
        saved.hide()
        onEdit?.(event.target.value)
      }}
    />
  )
}
