import { Anchor, EmptyState, Stack } from '@mantine/core'
import { FileText } from 'lucide-react'
import { ExternalCue, ExternalLink } from '@app/components/ExternalLink'
import { t } from '@app/i18n'
import styles from './syllabus.module.scss'

interface SyllabusFrameProps {
  url?: string | null
  /** Takes the height its column leaves. */
  fill?: boolean
}

/**
 * The school's syllabus page of one offering, inside the app. Core builds
 * `url` (offering id and content language); it is shown as given.
 */
export function SyllabusFrame({ url, fill }: SyllabusFrameProps) {
  if (!url)
    return (
      <EmptyState
        size="sm"
        role="status"
        icon={<FileText />}
        description={t('courses.noSyllabusIsLinkedTo')}
      />
    )
  return (
    <Stack
      component="section"
      gap="space3"
      mih={0}
      flex={fill ? 1 : undefined}
      className={styles.syllabusFrame}
      data-syllabus-frame
      data-fill={fill || undefined}
      aria-label={t('courses.officialSyllabus')}
    >
      <iframe
        key={url}
        title={t('courses.officialSyllabus')}
        src={url}
        referrerPolicy="no-referrer"
      />
      <Anchor component={ExternalLink} size="sm" ta="end" href={url}>
        {t('common.openInBrowser')}
        <ExternalCue />
      </Anchor>
    </Stack>
  )
}
