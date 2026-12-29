import { Button, Group, Stack, Text } from '@mantine/core'
import { useOpenSettings } from '@app/features/navigation'
import { ResizableWorkspace } from '@app/components/ResizableWorkspace'
import { t } from '@app/i18n'
import { CalendarView } from './CalendarView'
import { Today } from './TodayPage'

interface HomePageProps {
  /** No school account and no course yet. */
  needsSetup: boolean
}

/** The work beside the week, with what is new under the week. */
export function HomePage({ needsSetup }: HomePageProps) {
  const openSettings = useOpenSettings()
  return (
    <Stack variant="column" gap={0} data-home-page>
      {needsSetup && (
        // One line: the welcome sheet already offered this, so after
        // "Later" the page only keeps the way back to it.
        <Group
          component="aside"
          variant="bar"
          aria-label={t('app.schoolAccountSetup')}
          title={t('app.connectTokyoTechForYour')}
        >
          <Text size="sm" c="muted">
            {t('app.connectYourSchoolAccounts')}
          </Text>
          <Button variant="subtle" onClick={() => openSettings('accounts')}>
            {t('common.connectSchoolAccounts')} ›
          </Button>
        </Group>
      )}
      <ResizableWorkspace
        id="home"
        enabled
        firstSize="40%"
        firstMin={240}
        firstMax="50%"
        secondMin="45%"
        secondMax="100%"
      >
        <Today />
        <CalendarView />
      </ResizableWorkspace>
    </Stack>
  )
}
