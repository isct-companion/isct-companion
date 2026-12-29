import { useEffect, useState } from 'react'
import { ChevronDown, ChevronRight } from 'lucide-react'
import {
  Button,
  Collapse,
  Group,
  NavLink,
  Stack,
  Switch,
  Text,
  Textarea,
} from '@mantine/core'
import { useScheduleQuery } from '@app/api/core-query'
import { confirmAction } from '@app/components/confirm'
import type { SiteStyle, SiteStyleSource } from '@app/generated/persistence'
import { t } from '@app/i18n'
import { siteName } from '@app/lib/school-sites'
import { attempt, notify } from '@app/stores/notifications'
import { settingsActions } from '@app/stores/settings-actions'
import { Row, SettingsGroup, SettingsHeader } from './parts'
import styles from './settings.module.scss'

const PARTS = [
  { part: 'css', label: 'CSS' },
  { part: 'js', label: 'JavaScript' },
] as const

/** The parts the person changed and has not saved. */
type Draft = Partial<Pick<SiteStyleSource, 'css' | 'js'>>

/** The school sites the app restyles, each off until the person turns it on.
 * The editors hold what the pages take, the app's own source until the person
 * saves a version of theirs (Core's `Preference::SiteStyles`). */
export function SiteStylesSettings() {
  const siteStyles = useScheduleQuery({ kind: 'preferences' }).value?.siteStyles
  return (
    <>
      <SettingsHeader title="settings.siteStyles.title" help="settings.siteStyles.help" />
      {siteStyles && (
        <SettingsGroup id="sites">
          <Row title="settings.siteStyles.all">
            <Switch
              checked={siteStyles.every((style) => style.on)}
              onChange={(event) =>
                attempt(settingsActions.turnAllSiteStyles(event.currentTarget.checked))
              }
            />
          </Row>
          {siteStyles.map((style) => (
            <SiteStyleItem key={style.site} style={style} />
          ))}
        </SettingsGroup>
      )}
    </>
  )
}

interface SiteStyleItemProps {
  style: SiteStyle
}

function SiteStyleItem({ style }: SiteStyleItemProps) {
  const { site, on } = style
  const name = t(siteName[site])
  const [open, setOpen] = useState(false)
  // Kept here, so folding the editors loses nothing.
  const [draft, setDraft] = useState<Draft>({})
  const Glyph = open ? ChevronDown : ChevronRight
  return (
    <div className={styles.siteEditor}>
      <Group component="h3" gap="space5" wrap="nowrap">
        <NavLink
          component="button"
          className={styles.rowLink}
          label={name}
          leftSection={<Glyph size={16} aria-hidden />}
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        />
        <Switch
          aria-label={name}
          checked={on}
          onChange={(event) =>
            attempt(settingsActions.turnSiteStyles(site, event.currentTarget.checked))
          }
        />
      </Group>
      <Collapse expanded={open}>
        <SiteStyleEditor style={style} name={name} draft={draft} setDraft={setDraft} />
      </Collapse>
    </div>
  )
}

interface SiteStyleEditorProps {
  style: SiteStyle
  name: string
  draft: Draft
  setDraft: (draft: Draft) => void
}

function SiteStyleEditor({
  style: { site, edited },
  name,
  draft,
  setDraft,
}: SiteStyleEditorProps) {
  const source = useScheduleQuery({ kind: 'siteStyleSource', site }).value
  const { css = source?.css ?? '', js = source?.js ?? '' } = draft
  const shown = { css, js }
  const started = Object.keys(draft).length > 0
  const dirty = PARTS.some(({ part }) => part in draft && draft[part] !== source?.[part])

  // What was saved has arrived from Core: follow it again.
  useEffect(() => {
    if (source && started && !dirty) setDraft({})
  }, [source, started, dirty, setDraft])

  const store = async (next: Required<Draft>, left: Draft) => {
    try {
      await settingsActions.saveSiteStyles(site, next)
      setDraft(left)
    } catch (error) {
      notify.error(error)
    }
  }
  // A blank part is the app's again.
  const save = () =>
    void store(shown, {
      ...(draft.css?.trim() && { css: draft.css }),
      ...(draft.js?.trim() && { js: draft.js }),
    })
  const reset = async () => {
    const confirmed = await confirmAction(
      t('settings.siteStyles.resetAsk', { name }),
      t('settings.siteStyles.reset')
    )
    if (confirmed) await store({ css: '', js: '' }, {})
  }

  return (
    <Stack gap="space4" pb="space6">
      <Group gap="space4" wrap="nowrap">
        <Text size="sm" c="muted" mr="auto">
          {source && source.kept > 0
            ? t('settings.siteStyles.kept', { count: source.kept })
            : t('settings.siteStyles.own')}
        </Text>
        <Button
          variant="subtle"
          disabled={!edited && !dirty}
          onClick={() => void reset()}
        >
          {t('settings.siteStyles.reset')}
        </Button>
        <Button variant="subtle" disabled={!source || !dirty} onClick={save}>
          {t('common.save')}
        </Button>
      </Group>
      {PARTS.map(({ part, label }) => (
        <Textarea
          key={part}
          classNames={{ input: styles.siteEditorSource }}
          label={label}
          aria-label={`${name} ${label}`}
          resize="vertical"
          spellCheck={false}
          wrap="off"
          disabled={!source}
          value={shown[part]}
          onChange={(event) => setDraft({ ...draft, [part]: event.target.value })}
        />
      ))}
    </Stack>
  )
}
