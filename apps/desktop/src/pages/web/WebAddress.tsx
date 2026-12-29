import { Lock } from 'lucide-react'
import { useEffect, useRef, type RefObject } from 'react'
import { Text, TextInput } from '@mantine/core'
import { t } from '@app/i18n'
import styles from './web.module.scss'

/** A long address reads from its host. */
const showStart = (input: HTMLInputElement) => {
  input.scrollLeft = 0
}

interface WebAddressProps {
  address: string
  setAddress: (address: string) => void
  /** True while the person types here. */
  editing: RefObject<boolean>
  /** The page came over https; plain http shows no lock. */
  encrypted: boolean
  status: string
}

/** The address of the page shown, and where another is typed. */
export function WebAddress({
  address,
  setAddress,
  editing,
  encrypted,
  status,
}: WebAddressProps) {
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    if (!editing.current && input.current) showStart(input.current)
  }, [address, editing])
  return (
    <TextInput
      ref={input}
      variant="filled"
      size="xs"
      radius="xl"
      flex={1}
      miw={0}
      classNames={{ input: styles.webAddress }}
      aria-label={t('web.currentURL')}
      spellCheck={false}
      value={address}
      leftSection={encrypted && <Lock size={14} aria-hidden />}
      rightSection={
        <Text size="xs" c="muted" truncate role="status">
          {status}
        </Text>
      }
      rightSectionWidth={status ? 180 : undefined}
      rightSectionPointerEvents="none"
      onChange={(event) => setAddress(event.currentTarget.value)}
      onFocus={(event) => {
        editing.current = true
        event.currentTarget.select()
      }}
      onBlur={(event) => {
        editing.current = false
        showStart(event.currentTarget)
      }}
    />
  )
}
