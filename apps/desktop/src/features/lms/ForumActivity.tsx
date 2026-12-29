import { Anchor, Text, Title, UnstyledButton } from '@mantine/core'
import clsx from 'clsx'
import { useSettings } from '@app/stores/settings'
import type { CoursePost, LessonItem } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { formatTimestamp } from '@app/lib/civil-date'
import type { Material } from '@app/lib/model'
import { safeUrl } from './content'
import { useCoursePage } from './course-page'
import { CourseText } from './CourseText'
import type { OpenedContent } from './reading-state'
import styles from './lms.module.scss'

const postId = (item: LessonItem, post: CoursePost) =>
  `announcement:${item.materialId}:${post.id}`

/** The post the reader shows, among the course's sections. */
export const openedPost = (
  sections: { items: LessonItem[] }[],
  opened: OpenedContent
) => {
  for (const item of sections.flatMap((section) => section.items)) {
    const post = item.posts?.find((post) => postId(item, post) === opened.id)
    if (post) return post
  }
}

interface ForumActivityProps {
  material: Material
  item: LessonItem
}

/** A forum in its lesson: its text and its announcements, each opened in the
 * reader. */
export function ForumActivity({ material, item }: ForumActivityProps) {
  const { locale } = useSettings()
  const { view, reader } = useCoursePage()
  const { url } = material
  return (
    <article className={styles.lmsInlineActivity}>
      {/* Its posts say what a forum is; one without any needs its name. */}
      {!item.posts?.length && (
        <Title order={4} size="h2">
          {material.title}
        </Title>
      )}
      {item.bodyHtml && <CourseText html={item.bodyHtml} />}
      {item.posts?.map((post) => {
        const id = postId(item, post)
        const title = post.title || t('lms.announcement')
        return (
          <UnstyledButton
            className={clsx(
              styles.lmsAnnouncementCard,
              reader.opened?.id === id && styles.selected
            )}
            key={id}
            onClick={() =>
              reader.open({ id, title, kind: 'announcement', url: post.sourceUrl })
            }
          >
            <Text component="span" size="xs" c="muted">
              {formatTimestamp(post.postedAt, locale)}
            </Text>
            <Text component="span" size="md" fw={600}>
              {title}
            </Text>
            <Text component="span" size="md" c="muted" lineClamp={2}>
              {view.searchText(post.id).slice(0, 140)}
            </Text>
          </UnstyledButton>
        )
      })}
      {!item.posts?.length && !item.bodyHtml && (
        <Text size="sm" c="muted">
          {t('lms.noAnnouncementsYet')}{' '}
          {url && safeUrl(url) && (
            <Anchor
              component="button"
              type="button"
              onClick={() => reader.openWebPage(url, material.title)}
            >
              {t('common.openInLMS')}
            </Anchor>
          )}
        </Text>
      )}
    </article>
  )
}
