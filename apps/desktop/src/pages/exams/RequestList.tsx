import { useState } from 'react'
import { Inbox, Upload } from 'lucide-react'
import {
  Badge,
  Button,
  EmptyState,
  Group,
  SegmentedControl,
  Stack,
  Text,
  Title,
} from '@mantine/core'
import { ScrollColumn } from '@app/components/ScrollColumn'
import { TitleRow } from '@app/components/TitleRow'
import { confirmAction } from '@app/components/confirm'
import { ErrorBanner, Skeleton } from '@app/components/ui'
import type { ExamRequest, ExamRequestPage } from '@app/generated/persistence'
import { lookup, t } from '@app/i18n'
import { pastExamActions } from '@app/stores/exam-actions'
import { Row, Rows, Workspace } from './ExamList'
import { ExamReader } from './ExamReader'
import { occasionName, roleName, teacherLine } from './exam-labels'
import { useExamRequests } from './exam-queries'
import { useExamsPage } from './exams-page-context'
import styles from './exams-page.module.scss'

const requestFacts = (item: ExamRequest) =>
  [item.academicYear, occasionName(item.occasion), roleName(item.wantedRole)]
    .filter(Boolean)
    .join(' · ')
const statusName = ({ status }: ExamRequest) =>
  lookup(`examShare.requestStatus.${status}`) ?? status
/** Any other status is muted. */
const STATUS_COLORS: Partial<Record<string, 'ok' | 'accent'>> = {
  fulfilled: 'ok',
  open: 'accent',
}
const statusColor = ({ status }: ExamRequest) => STATUS_COLORS[status] ?? 'muted'

export function RequestList() {
  const { reader } = useExamsPage()
  const [mine, setMine] = useState(false)
  const requests = useExamRequests(mine)
  const [selected, setSelected] = useState<string>()
  const chosen = requests.items?.find((item) => item.id === selected)

  const select = (id: string) => {
    setSelected(id)
    reader.close()
  }

  let detail = (
    <>
      <TitleRow />
      <EmptyState icon={<Inbox />} description={t('examShare.pickRequest')} />
    </>
  )
  if (reader.shown) detail = <ExamReader />
  else if (chosen)
    detail = (
      <ScrollColumn head={<TitleRow />}>
        <RequestDetail
          item={chosen}
          mine={mine}
          show={requests.show}
          deselect={() => setSelected(undefined)}
        />
      </ScrollColumn>
    )

  return (
    <Workspace
      place="requests"
      top={
        <SegmentedControl
          value={mine ? 'mine' : 'open'}
          onChange={(value) => setMine(value === 'mine')}
          data={[
            { value: 'open', label: t('examShare.openRequests') },
            { value: 'mine', label: t('examShare.myRequests') },
          ]}
        />
      }
      list={
        <RequestRows
          requests={requests}
          none={t(mine ? 'examShare.noMyRequests' : 'examShare.noOpenRequests')}
          selected={selected}
          select={select}
        />
      }
      detail={detail}
    />
  )
}

interface RequestRowsProps {
  requests: ReturnType<typeof useExamRequests>
  /** Said when there are none. */
  none: string
  selected?: string
  select: (id: string) => void
}

function RequestRows({ requests, none, selected, select }: RequestRowsProps) {
  const { items, failed, reload, more, loadingMore } = requests
  if (failed)
    return <ErrorBanner onRetry={reload}>{t('examShare.loadFailed')}</ErrorBanner>
  if (!items) return <Skeleton count={5} />
  if (!items.length) return <EmptyState size="sm" description={none} />
  return (
    <>
      <Rows>
        {items.map((item) => (
          <Row
            key={item.id}
            title={item.subject.name}
            tag={
              item.status !== 'open' && (
                <Badge color={statusColor(item)}>{statusName(item)}</Badge>
              )
            }
            meta={
              [requestFacts(item), item.description].filter(Boolean).join(' · ') ||
              item.subject.code
            }
            current={selected === item.id}
            onClick={() => select(item.id)}
          />
        ))}
      </Rows>
      {more && (
        <Group justify="center" py="space4">
          <Button variant="subtle" loading={loadingMore} onClick={more}>
            {t('examShare.more')}
          </Button>
        </Group>
      )}
    </>
  )
}

interface RequestDetailProps {
  item: ExamRequest
  /** Whether the person's own requests are listed. */
  mine: boolean
  /** Shows the list as a change answered it. */
  show: (page: ExamRequestPage) => Promise<void>
  deselect: () => void
}

/** One request in full: what is wanted and from whom, what it is for, and
 * what to do next: share a file, see the shared one, or manage one's own. */
function RequestDetail({ item, mine, show, deselect }: RequestDetailProps) {
  const { reader, openUpload } = useExamsPage()
  const facts = requestFacts(item)
  const isOpen = item.status === 'open'
  const answerId = item.answerExamId

  const toggleOpen = async () => {
    const page = await pastExamActions.setRequestOpen(item.id, !isOpen, mine)
    if (page) await show(page)
  }
  const remove = async () => {
    if (!(await confirmAction(t('examShare.deleteRequest'), t('common.delete')))) return
    const page = await pastExamActions.deleteRequest(item.id, mine)
    if (!page) return
    deselect()
    await show(page)
  }

  return (
    <Stack component="article" gap="space5" maw={640} px="space11" pb="space10">
      <Stack component="header" gap="space2" align="flex-start">
        <Text size="sm" c="muted">
          {item.subject.code}
        </Text>
        <Title order={2} size="h1">
          {item.subject.name}
        </Title>
        <Badge color={statusColor(item)}>{statusName(item)}</Badge>
      </Stack>
      {facts && <Text c="muted">{facts}</Text>}
      {item.teachers.length > 0 && (
        <Text c="muted">
          {teacherLine({ teachers: item.teachers, allTeachers: false })}
        </Text>
      )}
      {item.description && <Text className={styles.requestText}>{item.description}</Text>}
      <Group gap="space4" mt="space4">
        {answerId && (
          <Button
            onClick={() => void reader.open(answerId)}
            loading={reader.opening === answerId}
            disabled={reader.reading === answerId}
          >
            {t('examShare.viewAnswer')}
          </Button>
        )}
        {!item.mine && isOpen && (
          <Button
            onClick={() => openUpload({ kind: 'request', request: item })}
            leftSection={<Upload size={14} aria-hidden />}
          >
            {t('examShare.upload.answerRequest')}
          </Button>
        )}
        {item.mine && (
          <>
            <Button variant="light" onClick={() => void toggleOpen()}>
              {t(isOpen ? 'examShare.closeRequest' : 'examShare.reopenRequest')}
            </Button>
            <Button variant="subtle" color="danger" onClick={() => void remove()}>
              {t('common.delete')}
            </Button>
          </>
        )}
      </Group>
    </Stack>
  )
}
