import { invoke } from '@app/api/native-error'
import type {
  Preference,
  ResetReport,
  ResetScope,
  SchoolSite,
  SiteStyleSource,
  Subscription,
} from '@app/generated/persistence'
import { workspaceActions } from './workspace'

const setPreference = (change: Preference) =>
  workspaceActions.mutate({ kind: 'setPreferences', changes: [change] })

/** What Settings changes besides the settings record (`useEditSettings`). Each
 * resolves once it is stored; the caller shows a failure. */
export const settingsActions = {
  followOfficialData: (kind: Subscription['kind'], enabled: boolean) =>
    workspaceActions.mutate({
      kind: 'setSubscription',
      subscriptionKind: kind,
      enabled,
    }),
  turnAllSiteStyles: (on: boolean) => setPreference({ name: 'allSiteStylesOn', on }),
  turnSiteStyles: (site: SchoolSite, on: boolean) =>
    setPreference({ name: 'siteStylesOn', site, on }),
  /** A blank part is the app's own source again. */
  saveSiteStyles: (site: SchoolSite, { css, js }: Pick<SiteStyleSource, 'css' | 'js'>) =>
    setPreference({ name: 'siteStyles', site, css, js }),
  resetDevice: async (scope: ResetScope) => {
    await invoke<ResetReport>('reset', { scope })
    await workspaceActions.refreshSchool()
  },
}
