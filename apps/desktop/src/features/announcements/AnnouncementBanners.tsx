import { CircleAlert, Info, TriangleAlert } from 'lucide-react'
import { Alert, CloseButton, Stack, Text } from '@mantine/core'
import type { AnnouncementSeverity, AnnouncementView } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { announcementActions } from '@app/stores/announcement-actions'
import { ExternalLink } from '@app/components/ExternalLink'
import { Disclosure } from '@app/components/ui'
import { attempt } from '@app/stores/notifications'

/** Each severity's tint and leading icon. */
const severities = {
  info: { color: 'accent', Icon: Info },
  warning: { color: 'warn', Icon: TriangleAlert },
  critical: { color: 'danger', Icon: CircleAlert },
} as const satisfies Record<AnnouncementSeverity, object>

interface AnnouncementIconProps {
  severity: AnnouncementSeverity
}

export function AnnouncementIcon({ severity }: AnnouncementIconProps) {
  const { Icon } = severities[severity]
  return <Icon size={18} aria-hidden />
}

interface AnnouncementBodyProps {
  item: AnnouncementView
}

/** The whole text and, below it, where to go. */
export function AnnouncementBody({ item }: AnnouncementBodyProps) {
  return (
    <>
      <Text size="sm" style={{ whiteSpace: 'pre-wrap' }}>
        {item.body}
      </Text>
      {item.action && (
        <ExternalLink href={item.action.url}>{item.action.label}</ExternalLink>
      )}
    </>
  )
}

const dismiss = (item: AnnouncementView) => attempt(announcementActions.dismiss(item.id))

interface AnnouncementCloseProps {
  item: AnnouncementView
  className?: string
}

/** Closes an announcement for good on this device; nothing for one that
 * may not be closed, which stays until it ends. */
export function AnnouncementClose({ item, className }: AnnouncementCloseProps) {
  if (!item.closable) return null
  return (
    <CloseButton
      className={className}
      aria-label={t('common.close')}
      onClick={() => dismiss(item)}
    />
  )
}

interface AnnouncementBannerProps {
  item: AnnouncementView
}

function AnnouncementBanner({ item }: AnnouncementBannerProps) {
  return (
    <Alert
      role={item.severity === 'critical' ? 'alert' : 'status'}
      color={severities[item.severity].color}
      icon={<AnnouncementIcon severity={item.severity} />}
      title={item.title}
      withCloseButton={item.closable}
      closeButtonLabel={t('common.close')}
      onClose={() => dismiss(item)}
    >
      <AnnouncementBody item={item} />
    </Alert>
  )
}

interface AnnouncementBannersProps {
  items?: readonly AnnouncementView[]
}

/** The first announcement in full, the others folded under it. */
export function AnnouncementBanners({ items = [] }: AnnouncementBannersProps) {
  const [first, ...others] = items
  if (!first) return null
  return (
    <Stack gap="space3">
      <AnnouncementBanner item={first} />
      {others.length > 0 && (
        <Disclosure label={t('announcements.more', { count: others.length })}>
          <Stack gap="space3" mt="space3">
            {others.map((item) => (
              <AnnouncementBanner key={item.id} item={item} />
            ))}
          </Stack>
        </Disclosure>
      )}
    </Stack>
  )
}
