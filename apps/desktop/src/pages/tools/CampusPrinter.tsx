import { Printer } from 'lucide-react'
import { Button } from '@mantine/core'
import { t } from '@app/i18n'
import {
  desktopBridge,
  nativeOs,
  type CampusPrinterStatus,
} from '@app/api/desktop-bridge'
import { accountText } from '@app/features/campus-print'
import { InfoTip } from '@app/components/ui'
import { useBriefFlag } from '@app/hooks/use-brief-flag'
import { ToolCard, type ToolTone } from './ToolCard'
import { useToolRun } from './use-tool-run'

/** One line: what stops printing first, else that it can print and whose ID it
 * bills. Ready to print is the one good state; an account problem asks for
 * something from the person. */
const printerState = (
  status: CampusPrinterStatus | undefined
): { line: string; tone?: ToolTone } => {
  const offCampus = { line: t('tools.campusPrinter.connectScienceTokyo') }
  if (!status) return offCampus
  const account = accountText(status.account)
  if (status.account.kind !== 'ready') return { line: account, tone: 'warn' }
  if (status.reach !== 'reachable') return offCampus
  if (!status.installed)
    return { line: `${t('tools.campusPrinter.addToPrint')} · ${account}` }
  return { line: `${t('tools.campusPrinter.readyToPrint')} · ${account}`, tone: 'ok' }
}

/**
 * The campus printer: Core verifies the Tokyo Tech account, tries the
 * printer and asks the system for its queue each time the page or the window
 * is shown again and on Check, never in the background. The system print
 * dialog sends jobs through the queue; adding again updates it in place.
 */
export function CampusPrinter() {
  const windows = nativeOs() === 'windows'
  const [added, setAdded] = useBriefFlag()
  const {
    status,
    setStatus,
    checking,
    check,
    running: adding,
    run,
    result,
    checkAgain,
  } = useToolRun<CampusPrinterStatus>(desktopBridge.campusPrinterStatus)

  const add = () =>
    run(async () => {
      const outcome = await desktopBridge.installCampusPrinter(
        t('tools.campusPrinter.adminPrompt')
      )
      switch (outcome.kind) {
        case 'added':
          setAdded(true)
          void check()
          return undefined
        case 'account':
          setStatus((current) => current && { ...current, account: outcome.account })
          return () => accountText(outcome.account)
        case 'cancelled':
          return () => t('tools.campusPrinter.cancelled')
        case 'failed':
          return () => t('tools.campusPrinter.couldNotAdd')
      }
    })

  const ready = status?.account.kind === 'ready'
  const state = printerState(status)
  // A failed Add takes the line's place until the next check, and stays neutral.
  const shown = checking ? t('settings.academicCalendar.checking') : result
  return (
    <ToolCard
      icon={Printer}
      title="tools.campusPrinter.campusPrinter"
      info={
        <InfoTip label={t('tools.campusPrinter.printerRulesLabel')}>
          {t(
            windows
              ? 'tools.campusPrinter.printerRulesWindows'
              : 'tools.campusPrinter.printerRulesMac'
          )}
        </InfoTip>
      }
      status={shown ?? state.line}
      tone={shown ? undefined : state.tone}
      note={t('tools.campusPrinter.printerHint')}
      actions={
        <>
          {checkAgain}
          {ready && (
            <Button
              disabled={adding || checking}
              aria-busy={adding || undefined}
              onClick={() => void add()}
            >
              {t(
                added
                  ? 'tools.campusPrinter.added'
                  : 'tools.campusPrinter.addSystemPrinter'
              )}
            </Button>
          )}
        </>
      }
    />
  )
}
