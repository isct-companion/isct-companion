import { Pencil } from 'lucide-react'
import { useForm } from '@mantine/form'
import { useState } from 'react'
import {
  ActionIcon,
  Button,
  Group,
  Popover,
  Stack,
  Text,
  TextInput,
  Title,
} from '@mantine/core'
import { t } from '@app/i18n'
import { RemovablePill } from '@app/components/ui'
import type { VpnStatus } from '@app/api/desktop-bridge'
import styles from './tools.module.scss'

interface VpnPublishersProps {
  publishers: string[]
  isDefault: boolean
  /** Without a list, the default one. Resolves to what Core made of it. */
  onChange: (list?: string[]) => Promise<VpnStatus | undefined>
}

/**
 * The publisher sites the campus VPN carries, edited from a pencil beside
 * the card's route line. Core normalizes what is typed (a pasted article
 * address becomes its host), so an entry that does not show up afterwards
 * is one it could not read or already had.
 */
export function VpnPublishers({ publishers, isDefault, onChange }: VpnPublishersProps) {
  const [open, setOpen] = useState(false)
  const invalid = () => t('tools.campusWifi.vpnPublisherInvalid')
  const form = useForm({
    initialValues: { host: '' },
    validate: { host: (host) => !host.trim() && invalid() },
  })
  const busy = form.submitting

  const change = async (list?: string[]) => {
    form.setSubmitting(true)
    try {
      return await onChange(list)
    } finally {
      form.setSubmitting(false)
    }
  }

  const add = form.onSubmit(async ({ host }) => {
    const next = await change([...publishers, host])
    if (next && (next.publishers?.length ?? 0) > publishers.length) form.reset()
    else form.setFieldError('host', invalid())
  })

  return (
    <Popover opened={open} onChange={setOpen} position="bottom-end" width={300}>
      <Popover.Target>
        <ActionIcon
          size="sm"
          color="accent"
          aria-label={t('tools.campusWifi.vpnEditPublishers')}
        >
          <Pencil size={14} aria-hidden />
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown>
        <Stack gap="space4">
          <div>
            <Title order={4}>{t('tools.campusWifi.vpnPublishersTitle')}</Title>
            <Text size="sm" c="muted">
              {t('tools.campusWifi.vpnPublishersHint')}
            </Text>
          </div>
          <Group component="ul" gap="space2" className={styles.publishers}>
            {publishers.map((host) => (
              <RemovablePill
                key={host}
                component="li"
                disabled={busy}
                removeLabel={t('tools.campusWifi.vpnPublisherRemove', { host })}
                onRemove={() => void change(publishers.filter((entry) => entry !== host))}
              >
                {host}
              </RemovablePill>
            ))}
          </Group>
          <form onSubmit={add}>
            <Group gap="space3" align="flex-start" wrap="nowrap">
              <TextInput
                size="xs"
                flex={1}
                aria-label={t('tools.campusWifi.vpnPublishersTitle')}
                placeholder="nature.com"
                errorProps={{ role: 'alert' }}
                {...form.getInputProps('host')}
              />
              <Button variant="light" type="submit" disabled={busy}>
                {t('tools.campusWifi.vpnPublisherAdd')}
              </Button>
            </Group>
          </form>
          {!isDefault && (
            <Button
              mr="auto"
              variant="subtle"
              disabled={busy}
              onClick={() => void change()}
            >
              {t('tools.campusWifi.vpnPublishersReset')}
            </Button>
          )}
        </Stack>
      </Popover.Dropdown>
    </Popover>
  )
}
