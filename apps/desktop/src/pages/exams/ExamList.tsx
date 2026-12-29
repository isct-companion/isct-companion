import type { ReactNode } from 'react'
import { ChevronLeft, Globe } from 'lucide-react'
import {
  ActionIcon,
  Box,
  Button,
  Group,
  NavLink,
  Space,
  Stack,
  Tooltip,
} from '@mantine/core'
import { ExternalLink } from '@app/components/ExternalLink'
import { ResizableWorkspace } from '@app/components/ResizableWorkspace'
import { ScrollColumn } from '@app/components/ScrollColumn'
import { TitleRow } from '@app/components/TitleRow'
import type { ExamSitePages } from '@app/generated/persistence'
import { t, type MessageKey } from '@app/i18n'
import { useExamsPage, type Place } from './exams-page-context'
import styles from './exams-page.module.scss'

const TITLES: Record<Place, MessageKey> = {
  exams: 'examShare.title',
  requests: 'examShare.requests',
  library: 'examShare.library',
}
/** The website's page for each place. */
const PLACE_PAGE: Record<Place, keyof ExamSitePages> = {
  exams: 'search',
  requests: 'requests',
  library: 'library',
}

interface ListHeadProps {
  webUrl?: string
}

/** The list column's title, the way back to the exams, and the way to the same
 * on the website: the paper on screen first, then `webUrl`, else the place's
 * page. */
function ListHead({ webUrl }: ListHeadProps) {
  const { place, go, reader, site, uploadNotice } = useExamsPage()
  const url = reader.file?.webUrl ?? webUrl ?? site?.[PLACE_PAGE[place]]
  const openOnWeb = t('examShare.openOnWeb')
  return (
    <>
      <TitleRow nav>
        <h1>{t(TITLES[place])}</h1>
        <Space flex={1} />
        {url && (
          <Tooltip label={openOnWeb}>
            <ActionIcon component={ExternalLink} href={url} aria-label={openOnWeb}>
              <Globe size={16} aria-hidden />
            </ActionIcon>
          </Tooltip>
        )}
      </TitleRow>
      {place !== 'exams' && (
        <Button
          variant="subtle"
          mt="space3"
          ml="space4"
          mr="auto"
          leftSection={<ChevronLeft size={14} aria-hidden />}
          onClick={() => go('exams')}
        >
          {t('examShare.title')}
        </Button>
      )}
      {uploadNotice}
    </>
  )
}

interface WorkspaceProps {
  place: Place
  /** What the list shows, on the website. */
  webUrl?: string
  /** The quarter, the search: stays put over the scrolling list. */
  top?: ReactNode
  list: ReactNode
  /** Brings its own title row. */
  detail: ReactNode
}

/** The list on the left and what it opens on the right; one layout for all
 * lists. Each column runs up to the window's top row: the list's with
 * the page title, the reader's with its own tools (ReaderPane). */
export function Workspace({ place, webUrl, top, list, detail }: WorkspaceProps) {
  const { foot } = useExamsPage()
  return (
    <ResizableWorkspace
      id="exams"
      enabled
      firstSize={320}
      firstMin={260}
      firstMax="45%"
      secondMin="40%"
    >
      <Stack variant="column" gap={0}>
        <ListHead webUrl={webUrl} />
        <ScrollColumn
          component="nav"
          aria-label={t(TITLES[place])}
          head={
            top && (
              <Box px="space5" pt="space5">
                {top}
              </Box>
            )
          }
        >
          <Box p="space5">{list}</Box>
        </ScrollColumn>
        {foot}
      </Stack>
      <Stack variant="column" gap={0} className={styles.detail}>
        {detail}
      </Stack>
    </ResizableWorkspace>
  )
}

interface RowsProps {
  children: ReactNode
}

/** Rows of one list. */
export function Rows({ children }: RowsProps) {
  return (
    <Stack component="ul" gap={0}>
      {children}
    </Stack>
  )
}

interface RowProps {
  title: ReactNode
  meta?: ReactNode
  tag?: ReactNode
  current?: boolean
  pending?: boolean
  disabled?: boolean
  onClick: () => void
  tool?: ReactNode
}

/** One list row: a title, a muted line under it, a tag at its end, and a
 * tool of its own beside it (`rowTool`). */
export function Row({
  title,
  meta,
  tag,
  current,
  pending,
  disabled,
  onClick,
  tool,
}: RowProps) {
  return (
    <Group component="li" gap="space2" wrap="nowrap" className={styles.row}>
      <NavLink
        component="button"
        type="button"
        flex={1}
        miw={0}
        label={title}
        description={meta}
        rightSection={tag}
        active={current}
        aria-current={current || undefined}
        aria-busy={pending || undefined}
        // Mantine only dims a disabled row; the keyboard would still press it.
        disabled={disabled}
        aria-disabled={disabled || undefined}
        onClick={disabled ? undefined : onClick}
      />
      {tool}
    </Group>
  )
}
