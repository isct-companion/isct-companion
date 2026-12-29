// @vitest-environment jsdom
import { act } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  buttonByText,
  click,
  chooseOption,
  typeInto,
  flush,
  advance,
  mountApp,
  applySettings,
  shellQueries,
  until,
  workspaceFixture,
  YEAR,
  type FakeCoreOptions,
  type MountedApp,
  readRepoFile,
  schoolProfiles,
  sent,
  find,
  findButton,
} from '@tests/harness'
import type {
  CloudProviderState,
  CloudSyncState,
  CredentialBackupState,
  SchoolCredentialStatus,
  SchoolProfileSession,
} from '@app/generated/persistence'
import type { StudyEnrollment, Workspace } from '@app/lib/model'
import { paths } from '@app/lib/paths'
import { schoolSessions } from '@app/api/school-session'

/**
 * The settings pages through the real shell: school accounts and the Matrix
 * editor, backup and cloud sync, the study profile, and local agent access.
 *
 * Everything runs over the scripted host installed by `mountApp`, so the real
 * bridge, query cache and workspace store drive the real pages. Each case
 * checks that its path goes through and where the host's state ends; what a
 * page draws is for a person to look at (docs/verification/manual-checks.yaml).
 * Platform seams are stubbed only where jsdom cannot supply the native
 * runtime:
 *
 * - `navigator.clipboard` is absent in jsdom, so the agent suite installs one.
 * - ZXing camera/canvas decoding is replaced by controlled results; account
 *   selection, draft replacement and explicit credential saves remain real.
 *
 * Matrix OCR is not driven here: recognition on real card photos is tool-matrix's
 * (the MATRIX_PHOTO test) and the camera and photo flows are OCR-CAMPUS-CARD.
 *
 * `mountApp` must stay the first thing that imports the shell, after it has
 * installed the scripted host.
 */

type Handler = NonNullable<FakeCoreOptions['handle']>
type Apply = NonNullable<FakeCoreOptions['apply']>

// ZXing needs native camera/canvas APIs unavailable in jsdom. Only the
// decoder transport is replaced; the real input, import intent and save flow run.
const qrDecode = vi.hoisted(() => vi.fn())
const qrVideo = vi.hoisted(() => vi.fn())
vi.mock('@zxing/browser', () => ({
  BrowserQRCodeReader: class {
    decodeFromImageUrl = qrDecode
    decodeFromVideoDevice = qrVideo
  },
}))

let app: MountedApp | undefined

beforeEach(() => {
  // `schoolSessions` is a module singleton that outlives a single mount.
  schoolSessions.reset()
})

afterEach(async () => {
  await app?.unmount()
  app = undefined
  vi.unstubAllGlobals()
  qrDecode.mockReset()
  qrVideo.mockReset()
})

function settingsPane(mounted: MountedApp): HTMLElement {
  const pane = mounted.host.querySelector<HTMLElement>('.settingsPane')
  if (!pane) throw new Error('The settings pane is not mounted.')
  return pane
}

function buttonIn(scope: ParentNode, label: string): HTMLButtonElement {
  const element = buttonByText(scope, label)
  if (!element) throw new Error(`Missing the ${label} button.`)
  return element
}

async function clickButton(scope: ParentNode, label: string): Promise<void> {
  await click(buttonIn(scope, label))
}

function openDialog(): HTMLElement {
  const dialogs = document.querySelectorAll<HTMLElement>('[role="dialog"]')
  if (!dialogs.length) throw new Error('No confirm dialog is open.')
  return dialogs[dialogs.length - 1]
}

async function answerDialog(label: string): Promise<void> {
  const dialog = await until(() => openDialog())
  await clickButton(dialog, label)
}

function mountSettings(
  route: string,
  options: Partial<FakeCoreOptions> = {}
): Promise<MountedApp> {
  return mountApp(
    {
      ...options,
      workspace: options.workspace ?? workspaceFixture(),
      capabilities: options.capabilities ?? {},
      queries: {
        ...shellQueries,
        academicYears: { currentYear: YEAR },
        ...options.queries,
      },
    },
    { route }
  )
}

/* ------------------------------------------------------------------ accounts */

type Portal = SchoolCredentialStatus['science']

const notConfigured = (): Portal => ({
  availability: 'not-configured',
  saved: false,
  username: '',
  hasOtp: false,
  hasMatrix: false,
})

const saved = (overrides: Partial<Portal> = {}): Portal => ({
  availability: 'saved-locked',
  saved: true,
  username: '',
  hasOtp: false,
  hasMatrix: false,
  ...overrides,
})

const noSession = {
  revision: 0,
  profiles: schoolProfiles('not-configured', 'not-configured'),
}

/** How Core asks the page to show a state, with no retry time running. */
const shown = (
  stateKey: string,
  reasonKey: string | null = null,
  recovery: string[] = []
) =>
  ({
    stateKey,
    reasonKey,
    recovery,
    time: null,
    retryWaits: false,
  }) as SchoolProfileSession['presentation']

/** Core's answer to a Connect that signed in and saved the credentials. */
const connected = {
  kind: 'connected',
  presentation: shown('schoolSession.connect.connected'),
}

function account(mounted: MountedApp, profile: 'science' | 'tokyo-tech'): HTMLElement {
  const card = mounted.host.querySelector<HTMLElement>(
    `section[data-setting="${profile}"]`
  )
  if (!card) throw new Error(`The ${profile} account card is not mounted.`)
  return card
}

/** The accounts page over the credentials `status` says are saved. */
async function mountAccounts(
  options: { status?: SchoolCredentialStatus; handle?: Handler } = {}
): Promise<MountedApp> {
  const mounted = await mountSettings(paths.settings('accounts'), {
    handle: (command, args, core) => {
      if (command === 'school_credential_status') return options.status
      if (command === 'school_session_snapshot') return noSession
      return options.handle?.(command, args, core)
    },
  })
  app = mounted
  await until(() => account(mounted, 'science'))
  return mounted
}

/** Picks one of the OTP setup paths, a radio card whose name starts with its
 * title and goes on with its hint. */
async function chooseOtpPath(card: HTMLElement, title: string): Promise<void> {
  const path = [...card.querySelectorAll<HTMLButtonElement>('[role="radio"]')].find(
    (radio) => radio.textContent?.startsWith(title)
  )
  if (!path) throw new Error(`Missing the ${title} OTP path.`)
  await click(path)
}

const PNG = () => new File(['test'], 'card.png', { type: 'image/png' })

async function chooseFile(input: HTMLInputElement, file: File): Promise<void> {
  Object.defineProperty(input, 'files', { configurable: true, value: [file] })
  await act(async () => input.dispatchEvent(new Event('change', { bubbles: true })))
}

async function scanFile(card: HTMLElement, file: File): Promise<void> {
  const input = card.querySelector<HTMLInputElement>('input[type="file"]')
  if (!input) throw new Error('The scan input is not mounted.')
  await chooseFile(input, file)
}

describe('School accounts', () => {
  it('imports a selected QR account into the draft and saves only on Connect', async () => {
    const setup = 'otpauth://totp/School?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ'
    qrDecode.mockResolvedValue({ getText: () => 'google-export-fixture' })
    const revoke = vi.fn()
    vi.stubGlobal(
      'URL',
      class extends URL {
        static createObjectURL() {
          return 'blob:qr-test'
        }
        static revokeObjectURL = revoke
      }
    )
    const mounted = await mountAccounts({
      status: {
        science: saved({ hasOtp: true }),
        tokyoTech: notConfigured(),
      },
      handle: (command) => {
        if (command === 'copy_otp_draft' || command === 'copy_saved_secret') return null
        if (command === 'import_school_otp')
          return [
            {
              label: 'Other account',
              issuer: 'Other',
              setup: 'other-secret',
            },
            { label: 'School account', issuer: 'School', setup },
          ]
        if (command === 'connect_school') return connected
        return undefined
      },
    })
    const science = account(mounted, 'science')
    await click(science.querySelector<HTMLButtonElement>('[aria-label="Copy setup"]')!)
    await until(() =>
      expect(sent(mounted.core, 'copy_saved_secret')).toEqual({
        secret: 'otp-setup',
      })
    )
    await clickButton(science, 'Change')
    await chooseOtpPath(science, 'Import the one you have')
    await scanFile(science, PNG())
    await click(await findButton(document.body, 'School · School account'))
    expect(revoke).toHaveBeenCalledWith('blob:qr-test')
    await click(science.querySelector<HTMLButtonElement>('[aria-label="Copy setup"]')!)
    await until(() =>
      expect(mounted.core.commands('copy_otp_draft').at(-1)?.args).toEqual({
        otpSetup: setup,
      })
    )
    expect(mounted.core.commands('connect_school')).toHaveLength(0)
    await clickButton(science, 'Connect')
    await until(() =>
      expect(sent(mounted.core, 'connect_school')).toMatchObject({
        credentials: { otpSecret: setup },
      })
    )
  })

  it('stops a QR camera that finishes opening after the dialog is closed', async () => {
    let resolveCamera: (controls: { stop: () => void }) => void = () => {}
    qrVideo.mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveCamera = resolve
        })
    )
    const mounted = await mountAccounts()
    await chooseOtpPath(account(mounted, 'science'), 'Import the one you have')
    await clickButton(account(mounted, 'science'), 'Scan QR')
    await until(() => expect(qrVideo).toHaveBeenCalled())
    const close = document.querySelector<HTMLButtonElement>(
      '[role="dialog"] button[aria-label="Close"]'
    )!
    await click(close)
    const stop = vi.fn()
    await act(async () => resolveCamera({ stop }))
    await until(() => expect(stop).toHaveBeenCalled())
    expect(mounted.core.commands('connect_school')).toHaveLength(0)
  })

  it('connects in one call, keeps a draft the school refused or the vault did not save and clears it once connected', async () => {
    const status: SchoolCredentialStatus = {
      science: saved({ username: 'saved-id', hasOtp: true }),
      tokyoTech: notConfigured(),
    }
    const answers = [
      {
        kind: 'refused',
        reason: 'invalid-otp',
        refusalUnsaved: false,
        presentation: shown(
          'schoolSession.state.refused',
          'schoolSession.problem.invalidOtp'
        ),
      },
      {
        kind: 'not-saved',
        presentation: shown('schoolSession.connect.saveFailed'),
      },
      connected,
    ]
    const mounted = await mountAccounts({
      status,
      handle: (command) => {
        if (command === 'connect_school') return answers.shift()
        return undefined
      },
    })

    const science = account(mounted, 'science')
    const password = science.querySelector<HTMLInputElement>(
      'input[autocomplete="current-password"]'
    )!
    const connectAndSettle = async (calls: number) => {
      await clickButton(science, 'Connect')
      await until(() =>
        expect(mounted.core.commands('connect_school')).toHaveLength(calls)
      )
    }
    const connectReady = () =>
      until(() => expect(buttonIn(science, 'Connect').disabled).toBe(false))
    await typeInto(password, 'new-secret')

    // Refused by the school: nothing was saved, so the draft stays.
    await connectAndSettle(1)
    await connectReady()
    expect(sent(mounted.core, 'connect_school')).toMatchObject({
      profile: 'science',
      credentials: { username: 'saved-id', password: 'new-secret' },
    })
    expect(password.value).toBe('new-secret')

    // Accepted by the school but not saved by the vault: the draft stays.
    await connectAndSettle(2)
    await connectReady()
    expect(password.value).toBe('new-secret')

    // Only a connection saves the draft, and the form empties; with nothing
    // changed since, there is no Connect to press.
    await connectAndSettle(3)
    await until(() => expect(buttonByText(science, 'Connect')).toBeUndefined())
    expect(sent(mounted.core, 'connect_school', 2)).toMatchObject({
      credentials: { password: 'new-secret' },
    })
    await until(() => expect(password.value).toBe(''))
  })

  it('retries a refused account in one call and sends one without a school OTP to the portal', async () => {
    const status: SchoolCredentialStatus = {
      science: saved({ username: 'saved-id', hasOtp: true }),
      tokyoTech: notConfigured(),
    }
    const snapshot = (revision: number, science: Partial<SchoolProfileSession>) => {
      const profiles = schoolProfiles('normal', 'not-configured')
      return {
        revision,
        profiles: {
          ...profiles,
          science: { ...profiles.science, ...science },
        },
      }
    }
    const mounted = await mountAccounts({
      status,
      handle: (command) => {
        if (command === 'retry_school') return snapshot(4, { state: 'normal' })
        return undefined
      },
    })
    const science = account(mounted, 'science')
    await until(() => expect(mounted.core.listenerCount('school-session')).toBe(1))

    // Core offers Retry for a refusal: one call that keeps the saved
    // credentials instead of sending them again.
    await act(async () =>
      mounted.core.emit(
        'school-session',
        snapshot(2, {
          state: 'refused',
          presentation: shown(
            'schoolSession.state.refused',
            'failure.theIDOrPasswordWas',
            ['retry']
          ),
          problem: { kind: 'invalid-credentials', message: 'HTTP 401' },
        })
      )
    )
    await click(await findButton(science, 'Retry'))
    await until(() => expect(mounted.core.commands('retry_school')).toHaveLength(1))
    expect(sent(mounted.core, 'retry_school')).toEqual({
      profile: 'science',
    })
    expect(mounted.core.commands('connect_school')).toHaveLength(0)

    // The emailed-code page means the account has no school OTP: the way
    // on is the portal as it is, unsigned, where the person sets one up.
    await act(async () =>
      mounted.core.emit(
        'school-session',
        snapshot(5, {
          state: 'needs-web',
          presentation: shown(
            'schoolSession.state.otpNotSetUp',
            'schoolSession.problem.emailOtp',
            ['set-up-otp-on-portal']
          ),
          problem: { kind: 'email-otp', message: 'email' },
        })
      )
    )
    await click(await findButton(science, 'Open school site'))
    expect(sessionStorage.getItem('isct-companion-active-school-site')).toBe(
      'science-portal'
    )
    expect(JSON.parse(sessionStorage.getItem('isct-companion-school-entry')!)).toEqual({
      kind: 'unsigned',
    })

    // The LMS stopped at its site policies: the way on is the LMS itself,
    // signed in as usual, where the person agrees.
    await act(async () =>
      mounted.core.emit(
        'school-session',
        snapshot(6, {
          state: 'needs-web',
          presentation: shown(
            'schoolSession.state.needsWeb',
            'schoolSession.problem.lmsPolicy',
            ['open-lms', 'retry']
          ),
          problem: { kind: 'lms-policy', message: 'policies' },
        })
      )
    )
    await click(await findButton(science, 'Open school site'))
    expect(sessionStorage.getItem('isct-companion-active-school-site')).toBe(
      'science-lms'
    )
    expect(sessionStorage.getItem('isct-companion-school-entry')).toBeNull()
  })

  it('forgets the saved portal only after confirming', async () => {
    const status: SchoolCredentialStatus = {
      science: saved({ username: 'saved-id', hasOtp: true }),
      tokyoTech: notConfigured(),
    }
    const mounted = await mountAccounts({
      status,
      handle: (command) => {
        if (command === 'delete_credentials') {
          status.science = notConfigured()
          return true
        }
        return undefined
      },
    })

    await clickButton(account(mounted, 'science'), 'Remove')
    const confirm = await until(() => openDialog())
    // Asking is not doing.
    expect(mounted.core.commands('delete_credentials')).toHaveLength(0)

    await clickButton(confirm, 'Remove')
    await until(() => expect(mounted.core.commands('delete_credentials')).toHaveLength(1))
    expect(sent(mounted.core, 'delete_credentials')).toEqual({
      profile: 'science',
    })
  })
})

/* -------------------------------------------------------------- matrix input */

const matrixCard = (mounted: MountedApp) => account(mounted, 'tokyo-tech')

function matrixInputs(card: HTMLElement): HTMLInputElement[] {
  return [...card.querySelectorAll<HTMLInputElement>('.matrixGrid input')]
}

async function pasteInto(input: HTMLInputElement, text: string): Promise<void> {
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', {
    value: { getData: () => text },
  })
  await act(async () => input.dispatchEvent(event))
}

describe('Matrix input', () => {
  it('refuses an incomplete Matrix, keeps a pasted one through a failed save and drops it from the page once saved', async () => {
    // Core owns the reading (crates/app-core school_auth tests); the scripted
    // host answers with distinct letters, so a grid filled from the focused
    // cell instead of A1 would show.
    const cells = Array.from({ length: 70 }, (_, index) =>
      String.fromCharCode(65 + (index % 26))
    ).join('')
    const status: SchoolCredentialStatus = {
      science: notConfigured(),
      tokyoTech: notConfigured(),
    }
    let vaultUp = false
    const mounted = await mountAccounts({
      status,
      handle: (command) => {
        if (command === 'parse_school_matrix') return { cells, order: 'rows' }
        if (command === 'connect_school') {
          if (!vaultUp) throw new Error('Vault unavailable')
          status.tokyoTech = saved({ username: 'id', hasMatrix: true })
          return connected
        }
        return undefined
      },
    })
    const card = matrixCard(mounted)
    const inputs = await until(() => {
      const all = matrixInputs(card)
      if (all.length !== 70) throw new Error('The Matrix grid is not ready.')
      return all
    })
    const grid = () =>
      matrixInputs(card)
        .map((input) => input.value)
        .join('')

    // One letter is not a Matrix: Connect sends nothing and keeps it.
    await typeInto(inputs[0], 'L')
    await clickButton(card, 'Connect')
    await flush()
    expect(mounted.core.commands('connect_school')).toHaveLength(0)
    expect(grid()).toBe('L')
    // The card says why, and the first blank cell takes the focus.
    expect(card.querySelector('[role="alert"]')?.textContent).toContain(
      'Fill in all 70 letters'
    )
    expect(document.activeElement).toBe(inputs[1])

    // A whole Matrix pasted into a middle cell fills the grid from A1, as
    // Core read it from the pasted text.
    const rows = 'abcdefghij '.repeat(7)
    await pasteInto(inputs[5], rows)
    await until(() => expect(grid()).toBe(cells))
    expect(sent(mounted.core, 'parse_school_matrix')).toEqual({
      text: rows,
    })

    // A save that could not run keeps the Matrix for another try.
    await clickButton(card, 'Connect')
    await until(() => expect(mounted.core.commands('connect_school')).toHaveLength(1))
    await until(() => expect(buttonIn(card, 'Connect').disabled).toBe(false))
    expect(grid()).toBe(cells)

    vaultUp = true
    await clickButton(card, 'Connect')
    await until(() => expect(mounted.core.commands('connect_school')).toHaveLength(2))
    for (const call of mounted.core.commands('connect_school'))
      expect(call.args).toMatchObject({
        profile: 'tokyo-tech',
        credentials: { matrix: cells },
      })
    // Saved, the Matrix lives only in the vault: no letter stays in the page.
    await until(() => expect(grid()).toBe(''))
  })

  it("shows and copies saved secrets only through the system's check", async () => {
    const cells = 'ABCDEFGHIJ'.repeat(7)
    let confirmed = false
    let prompt = Promise.resolve()
    const status = {
      science: saved({ username: 'student', hasOtp: true }),
      tokyoTech: saved({ hasMatrix: true }),
    }
    const mounted = await mountAccounts({
      status,
      handle: (command, args) => {
        if (command === 'school_otp_code')
          return {
            otp: '012345',
            expiresAt: Math.floor(Date.now() / 1000) + 30,
            period: 30,
          }
        if (command === 'read_saved_secret') {
          if (!confirmed) throw { code: 'cancelled', detail: '' }
          const secret =
            args.secret === 'matrix' ? cells.match(/.{10}/g)!.join('\n') : 'hunter2 saved'
          return prompt.then(() => ({ secret }))
        }
        if (command === 'connect_school') return connected
        if (command.startsWith('copy_')) return null
        return undefined
      },
    })
    const science = account(mounted, 'science')
    const password = () =>
      science.querySelector<HTMLInputElement>('input[autocomplete="current-password"]')!
    const labelled = (scope: HTMLElement, label: string) =>
      scope.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`)!

    // The current code is in the row itself and needs no check.
    const code = await until(() => {
      const digits = science.querySelector<HTMLButtonElement>('.schoolOtpCodeDigits')!
      expect(digits.textContent).toBe('012345')
      return digits
    })
    await click(code)
    await until(() =>
      expect(sent(mounted.core, 'copy_shown_secret')).toEqual({
        secret: '012345',
        expiresAt: expect.any(Number),
      })
    )

    // A closed system prompt shows nothing, and says nothing.
    await click(labelled(science, 'Show password'))
    await until(() => expect(mounted.core.commands('read_saved_secret')).toHaveLength(1))
    expect(password().value).toBe('')
    expect(document.body.textContent).not.toContain('Canceled.')

    confirmed = true
    await until(() => expect(labelled(science, 'Show password').disabled).toBe(false))
    await click(labelled(science, 'Show password'))
    await until(() => expect(password().value).toBe('hunter2 saved'))
    expect(password().type).toBe('text')
    // Showing it is no edit: there is still nothing to connect with.
    expect(buttonByText(science, 'Connect')).toBeUndefined()
    // What is on screen is copied without asking again.
    await click(labelled(science, 'Copy'))
    await until(() =>
      expect(mounted.core.commands('copy_shown_secret').at(-1)?.args).toEqual({
        secret: 'hunter2 saved',
        expiresAt: undefined,
      })
    )
    // Closing the window to the Dock or the tray hides it.
    await act(async () => mounted.core.emit('saved-secrets-hidden', null))
    await until(() => expect(password().value).toBe(''))
    // So does a prompt still open when the window goes: passed afterwards,
    // it shows nothing.
    let pass = () => {}
    prompt = new Promise((resolve) => (pass = resolve))
    await click(labelled(science, 'Show password'))
    await act(async () => mounted.core.emit('saved-secrets-hidden', null))
    await act(async () => pass())
    await until(() => expect(labelled(science, 'Show password').disabled).toBe(false))
    expect(password().value).toBe('')
    await click(labelled(science, 'Show password'))
    await until(() => expect(password().value).toBe('hunter2 saved'))
    // Leaving the page hides it too, though the page itself is kept.
    await mounted.go(paths.home())
    await mounted.go(paths.settings('accounts'))
    expect(password().value).toBe('')
    await click(labelled(science, 'Show password'))
    await until(() => expect(password().value).toBe('hunter2 saved'))
    await click(labelled(science, 'Hide password'))
    expect(password().value).toBe('')
    // Hidden, the copy goes past the page.
    await click(labelled(science, 'Copy') ?? labelled(science, 'Copied'))
    await until(() =>
      expect(mounted.core.commands('copy_saved_secret').at(-1)?.args).toEqual({
        secret: 'science-password',
      })
    )

    // Shown, the saved card fills the grid; one changed letter makes the
    // whole card a new one to connect with.
    const card = matrixCard(mounted)
    const grid = () =>
      [...card.querySelectorAll<HTMLInputElement>('.matrixRow input')].map(
        (input) => input.value
      )
    await click(labelled(card, 'Show'))
    await until(() => expect(grid().join('')).toBe(cells))
    await typeInto(card.querySelector<HTMLInputElement>('.matrixRow input')!, 'Z')
    expect(grid().join('')).toBe(`Z${cells.slice(1)}`)
    await clickButton(card, 'Connect')
    await until(() =>
      expect(sent(mounted.core, 'connect_school')).toMatchObject({
        credentials: { matrix: `Z${cells.slice(1)}` },
      })
    )
    await until(() => expect(grid().join('')).toBe(''))
  })
})

it('virtualizes the application log, pauses following while scrolling back, and exports it', async () => {
  const entries = Array.from({ length: 1500 }, (_, index) => ({
    id: index + 1,
    at: '2026-10-17T01:00:00Z',
    level: 'INFO',
    target: 'cloud-sync',
    message: `Confirmed log ${index + 1}`,
  }))
  app = await mountSettings(paths.settings('diagnostics'), {
    handle: (command, args) => {
      if (command === 'watch_application_logs') {
        ;(args.updates as { onmessage: (page: unknown) => void }).onmessage({
          entries,
          cursor: 1500,
          dropped: false,
        })
        return 1
      }
      if (command === 'export_application_logs') return 'exported log text'
      if (command === 'save_file' || command === 'copy_application_logs') return true
      return undefined
    },
  })
  const pane = await until(() => {
    const current = settingsPane(app!)
    expect(current.querySelectorAll('.diagnosticLogRow').length).toBeGreaterThan(0)
    return current
  })
  // 1500 entries are a scrolled window over the log, not 1500 rows.
  expect(pane.querySelectorAll('.diagnosticLogRow').length).toBeLessThan(40)
  const follow = pane.querySelector<HTMLInputElement>('[role="switch"]')!
  expect(follow.checked).toBe(true)
  await act(async () =>
    pane
      .querySelector('.diagnosticLogs')!
      .dispatchEvent(new WheelEvent('wheel', { deltaY: -100, bubbles: true }))
  )
  expect(follow.checked).toBe(false)
  await click(follow)
  expect(follow.checked).toBe(true)

  await clickButton(pane, 'Save to file')
  await until(() => expect(app!.core.commands('save_file')).toHaveLength(1))
  expect(sent(app.core, 'save_file').contents).toBe('exported log text')
  await clickButton(pane, 'Copy')
  await until(() => expect(app!.core.commands('copy_application_logs')).toHaveLength(1))
})

/* -------------------------------------------------------------------- backup */

const cloudProvider = (
  provider: CloudProviderState['provider'],
  enabled: boolean
): CloudProviderState => ({
  provider,
  enabled,
  lastSyncedAt: enabled ? '2026-10-12T03:00:00Z' : null,
  failure: null,
  syncedVersion: null,
  blocked: null,
})

function cloudState(overrides: Partial<CloudSyncState> = {}): CloudSyncState {
  return {
    syncing: false,
    automatic: false,
    localVersion: '',
    tasks: [],
    uploaded: false,
    providers: [cloudProvider('icloud', true), cloudProvider('google-drive', false)],
    versions: [
      {
        id: 'v1',
        provider: 'icloud',
        savedAt: '2026-10-12T02:00:00Z',
        device: 'MacBook',
        version: '',
      },
    ],
    history: [
      {
        id: 'v1',
        savedAt: '2026-10-12T02:00:00Z',
        device: 'MacBook',
        providers: ['icloud'],
      },
    ],
    ...overrides,
  }
}

const driveToggle = (pane: HTMLElement) =>
  pane.querySelector<HTMLInputElement>('[data-setting="cloud"] [role="switch"]')!

const cloudBackups = (pane: HTMLElement) =>
  pane.querySelector<HTMLButtonElement>('button[data-setting="cloud-backups"]')

async function mountBackup(options: { handle?: Handler } = {}): Promise<MountedApp> {
  const mounted = await mountSettings(paths.settings('backup'), {
    capabilities: { cloudSync: true },
    handle: options.handle,
  })
  app = mounted
  // Both come from Core's sync state: its providers and its kept version.
  await until(() => {
    const pane = settingsPane(mounted)
    if (!driveToggle(pane)) throw new Error('The providers are not ready.')
    if (!cloudBackups(pane)) throw new Error('No kept version is listed.')
  })
  return mounted
}

const autoToggle = (pane: HTMLElement) =>
  pane.querySelector<HTMLInputElement>('[data-setting="sync-automatic"] [role="switch"]')!

describe('Reset', () => {
  const resetRow = (mounted: MountedApp) =>
    until(() => {
      const found = settingsPane(mounted).querySelector<HTMLElement>(
        '[data-setting="full-reset"]'
      )
      if (!found) throw new Error('General has no full reset.')
      return found
    })

  async function openFullReset(handle: Handler): Promise<MountedApp> {
    const mounted = await mountSettings(paths.settings('general'), {
      capabilities: { cloudSync: true },
      handle: (command, ...rest) =>
        command === 'reset_preview'
          ? { removedRows: 1, freedBytes: 1024 }
          : handle(command, ...rest),
    })
    app = mounted
    await clickButton(await resetRow(mounted), 'Reset')
    return mounted
  }

  it('asks about the cloud copy and for a confirmation before a full reset', async () => {
    const mounted = await openFullReset((command) =>
      command === 'cloud_state' ? cloudState() : undefined
    )
    const pane = settingsPane(mounted)
    await until(() =>
      expect(pane.querySelectorAll('input[type="radio"]').length).toBeGreaterThan(0)
    )
    expect(buttonByText(pane, 'Reset this device')?.disabled).toBe(true)
    await click(
      pane.querySelector<HTMLElement>('input[type="checkbox"]:not([role="switch"])')!
    )
    expect(buttonByText(pane, 'Reset this device')?.disabled).toBe(false)
  })

  /** A full reset that restores from Drive, up to turning Drive on again,
   * which Core answers when `answer` is called. */
  async function restoreFromDrive(signedIn: boolean) {
    const clouds = (drive: boolean) =>
      cloudState({
        providers: [cloudProvider('icloud', drive), cloudProvider('google-drive', drive)],
      })
    let answer: ((state: CloudSyncState) => void) | undefined
    const mounted = await openFullReset((command, args) => {
      if (command === 'cloud_state') return clouds(true)
      if (command === 'reset') return { removedRows: 1, freedBytes: 1024 }
      if (command === 'google_drive_signed_in') return signedIn
      if (command === 'sync_cloud') return clouds(false)
      if (command === 'set_cloud_enabled')
        return args.provider === 'google-drive'
          ? new Promise<CloudSyncState>((resolve) => (answer = resolve))
          : clouds(false)
      if (command === 'cancel_cloud_sign_in') {
        // Core answers a cancelled sign-in with Drive off and no failure.
        answer?.(clouds(false))
        return true
      }
      return undefined
    })
    const pane = settingsPane(mounted)
    await until(() => expect(pane.querySelector('input[type="radio"]')).not.toBeNull())
    await click(
      pane.querySelector<HTMLElement>('input[type="checkbox"]:not([role="switch"])')!
    )
    await clickButton(pane, 'Reset this device')
    await until(() => expect(answer).toBeDefined())
    return { mounted, finish: () => answer?.(clouds(true)) }
  }

  it('cancels the Google Drive sign-in of a restore, and pulls from the other clouds', async () => {
    const { mounted } = await restoreFromDrive(false)
    const pane = () => settingsPane(mounted)
    const signIn = () => pane().querySelector<HTMLElement>('[data-setting="cloud"]')
    await until(() => expect(signIn()?.textContent).toContain('in your browser'))

    // Another page and back: the reset still waits, and offers the way out.
    await mounted.go(paths.settings('backup'))
    await mounted.go(paths.settings('general'))
    const reset = await resetRow(mounted)
    expect(buttonIn(reset, 'Reset').disabled).toBe(true)
    await click(await findButton(signIn()!, 'Cancel'))

    await until(() => expect(buttonIn(reset, 'Reset').disabled).toBe(false))
    expect(signIn()).toBeNull()
    expect(sent(mounted.core, 'sync_cloud')).toMatchObject({ direction: 'pull' })
    const notice = document.querySelector('.mantine-Notification-root')
    expect(notice?.textContent).toContain('This device was reset.')
  })

  it('asks for no sign-in when the reset kept what Google Drive allowed', async () => {
    const { mounted, finish } = await restoreFromDrive(true)
    expect(settingsPane(mounted).querySelector('[data-setting="cloud"]')).toBeNull()
    finish()
    await until(() => expect(mounted.core.commands('sync_cloud')).toHaveLength(1))
  })
})

describe('Backup', () => {
  it('sets up, changes and deletes the encrypted credentials once Google Drive is on', async () => {
    let credentials: CredentialBackupState = 'off'
    const mounted = await mountBackup({
      handle: (command, args) => {
        if (command === 'cloud_state') return cloudState()
        if (command === 'set_cloud_enabled') {
          const enabled = args.enabled === true
          return cloudState({
            providers: [
              cloudProvider('icloud', true),
              cloudProvider('google-drive', enabled),
            ],
          })
        }
        if (command === 'google_drive_signed_in') return false
        if (command === 'credential_backup_state') return credentials
        if (command === 'enable_credential_backup') {
          credentials = 'on'
          return true
        }
        if (command === 'change_credential_backup_password') return true
        if (command === 'delete_credential_backup') {
          credentials = 'off'
          return true
        }
        return undefined
      },
    })
    const pane = settingsPane(mounted)
    const credentialSync = () =>
      pane.querySelector<HTMLElement>('[data-setting="credential-sync"]')
    // The credentials go to Drive only, so with Drive off there is no flow.
    expect(credentialSync()).toBeNull()

    await click(driveToggle(pane))
    await until(() => expect(mounted.core.commands('set_cloud_enabled')).toHaveLength(1))
    expect(sent(mounted.core, 'set_cloud_enabled')).toMatchObject({
      provider: 'google-drive',
      enabled: true,
    })

    await click(await findButton(credentialSync()!, 'Set up'))
    const fields = () => [
      ...credentialSync()!.querySelectorAll<HTMLInputElement>('input[type="password"]'),
    ]
    const first = 'correct horse battery'
    const next = 'another long passphrase'
    for (const field of fields()) await typeInto(field, first)
    await clickButton(credentialSync()!, 'Turn on')

    // A new password needs the current one beside it.
    await click(await findButton(credentialSync()!, 'Change password'))
    const [current, ...renewed] = fields()
    for (const field of renewed) await typeInto(field, next)
    expect(buttonIn(credentialSync()!, 'Save').disabled).toBe(true)
    await typeInto(current, first)
    await clickButton(credentialSync()!, 'Save')
    await until(() =>
      expect(
        mounted.core
          .commands('change_credential_backup_password')
          .map((call) => call.args)
      ).toEqual([{ current: first, password: next }])
    )

    const remove = await until(() => {
      const button = buttonIn(credentialSync()!, 'Delete')
      expect(button.disabled).toBe(false)
      return button
    })
    await click(remove)
    const confirm = await until(() => openDialog())
    expect(mounted.core.commands('delete_credential_backup')).toHaveLength(0)
    await clickButton(confirm, 'Delete')
    await findButton(credentialSync()!, 'Set up')
  })

  // Without the state, the password fields would ask for a first password
  // where the saved one is being changed.
  it('keeps the credential state shown before when Drive cannot be reached on return', async () => {
    let reachable = true
    const mounted = await mountBackup({
      handle: (command) => {
        if (command === 'cloud_state')
          return cloudState({
            providers: [
              cloudProvider('icloud', true),
              cloudProvider('google-drive', true),
            ],
          })
        if (command !== 'credential_backup_state') return undefined
        if (!reachable) throw new Error('Drive is unreachable')
        return 'on'
      },
    })
    const row = () =>
      settingsPane(mounted).querySelector<HTMLElement>(
        '[data-setting="credential-sync"]'
      )!
    await click(await findButton(row(), 'Change password'))
    const fields = () => row().querySelectorAll('input[type="password"]').length
    expect(fields()).toBe(3)
    const { pathname } = mounted.router.state.location

    reachable = false
    await mounted.go(paths.home())
    await mounted.go(pathname)
    await until(() =>
      expect(mounted.core.commands('credential_backup_state')).toHaveLength(2)
    )
    expect(fields()).toBe(3)
    expect(buttonIn(row(), 'Save')).toBeTruthy()
  })

  it('cancels a Google Drive sign-in the browser never answers, and can start another', async () => {
    let endSignIn: ((state: CloudSyncState) => void) | undefined
    const mounted = await mountBackup({
      handle: (command) => {
        if (command === 'cloud_state') return cloudState()
        if (command === 'set_cloud_enabled')
          return new Promise<CloudSyncState>((resolve) => (endSignIn = resolve))
        if (command === 'google_drive_signed_in') return false
        if (command === 'cancel_cloud_sign_in') {
          // Core answers a cancelled sign-in with Drive off and no failure.
          endSignIn?.(cloudState())
          return true
        }
        return undefined
      },
    })
    const pane = () => settingsPane(mounted)
    const driveRow = () => pane().querySelector<HTMLElement>('[data-setting="cloud"]')!
    const signIns = () => mounted.core.commands('set_cloud_enabled').length

    await click(driveToggle(pane()))
    await until(() => expect(driveRow().textContent).toContain('in your browser'))
    expect(autoToggle(pane()).disabled).toBe(false)

    // Another page and back: the sign-in is still open, and so is the way out.
    await mounted.go(paths.settings('general'))
    await mounted.go(paths.settings('backup'))
    await until(() => expect(driveRow()).not.toBeNull())
    await click(await findButton(driveRow(), 'Cancel'))
    await until(() => expect(driveToggle(pane()).disabled).toBe(false))
    expect(driveRow().textContent).toBe('Google Drive')
    expect(document.querySelector('.mantine-Notification-root')).toBeNull()

    await click(driveToggle(pane()))
    await until(() => expect(signIns()).toBe(2))
  })

  it('uploads, pulls, and restores a kept version only after confirming', async () => {
    const mounted = await mountBackup({
      handle: (command) => {
        if (command === 'cloud_state') return cloudState()
        if (command === 'sync_cloud') return cloudState()
        if (command === 'preview_cloud_restore')
          return {
            changes: {
              sections: [
                {
                  effect: 'returned',
                  title: { kind: 'label', key: 'restorePreview.returned' },
                  items: [
                    {
                      category: {
                        kind: 'label',
                        key: 'restorePreview.kind.events',
                      },
                      name: { kind: 'text', text: 'Gym' },
                      detail: null,
                      fields: [],
                    },
                  ],
                },
                {
                  effect: 'changed',
                  title: { kind: 'label', key: 'restorePreview.changed' },
                  items: [
                    {
                      category: {
                        kind: 'label',
                        key: 'restorePreview.kind.settings',
                      },
                      name: { kind: 'label', key: 'settings.main.theme' },
                      detail: null,
                      fields: [
                        {
                          name: null,
                          before: [{ kind: 'label', key: 'settings.main.mist' }],
                          after: [{ kind: 'label', key: 'settings.main.warm' }],
                        },
                      ],
                    },
                  ],
                },
              ],
            },
            unsaved: false,
          }
        if (command === 'restore_cloud') return cloudState()
        return undefined
      },
    })
    const pane = settingsPane(mounted)

    await clickButton(pane, 'Upload')
    await until(() => expect(mounted.core.commands('sync_cloud')).toHaveLength(1))
    expect(sent(mounted.core, 'sync_cloud')).toMatchObject({
      direction: 'upload',
    })

    await until(() => expect(buttonIn(pane, 'Download').disabled).toBe(false))
    await clickButton(pane, 'Download')
    await until(() => expect(mounted.core.commands('sync_cloud')).toHaveLength(2))
    expect(sent(mounted.core, 'sync_cloud', 1)).toMatchObject({
      direction: 'pull',
    })

    await click(cloudBackups(pane)!)
    await click(await findButton(settingsPane(mounted), 'Restore'))
    const confirm = await until(() => openDialog())
    expect(confirm.textContent).toContain('Gym')
    expect(confirm.querySelector('del')?.textContent).toBe('Mist')
    expect(confirm.querySelector('ins')?.textContent).toBe('Warm')
    expect(mounted.core.commands('restore_cloud')).toHaveLength(0)

    await clickButton(confirm, 'Restore')
    await until(() => expect(mounted.core.commands('restore_cloud')).toHaveLength(1))
    expect(sent(mounted.core, 'restore_cloud')).toEqual({
      id: 'v1',
    })
  })

  it('switches Auto explicitly and holds Restore only while a transfer runs', async () => {
    const mounted = await mountBackup({
      handle: (command, args) => {
        if (command === 'cloud_state') return cloudState()
        if (command === 'set_cloud_automatic')
          return cloudState({ automatic: args.automatic === true })
        return undefined
      },
    })
    const pane = settingsPane(mounted)

    await click(autoToggle(pane))
    await until(() =>
      expect(mounted.core.commands('set_cloud_automatic')).toHaveLength(1)
    )
    expect(sent(mounted.core, 'set_cloud_automatic')).toEqual({
      automatic: true,
    })

    await click(cloudBackups(pane)!)
    const restore = () => buttonIn(settingsPane(mounted), 'Restore')
    await until(() => expect(restore().disabled).toBe(false))
    // A transfer Core reports as running holds Restore.
    await act(async () =>
      mounted.core.emit(
        'cloud-sync-state',
        cloudState({ automatic: true, syncing: true })
      )
    )
    await until(() => expect(restore().disabled).toBe(true))

    // A restore is an ordinary newest edit: a provider still retrying an
    // upload does not block it.
    await act(async () =>
      mounted.core.emit(
        'cloud-sync-state',
        cloudState({
          automatic: true,
          localVersion: 'v1-new',
          tasks: [
            {
              id: 'task-1',
              direction: 'upload',
              version: 'v1-new',
              createdAt: '2026-10-12T03:00:00Z',
              deliveries: [
                {
                  provider: 'icloud',
                  status: 'pending',
                  attempts: 2,
                  retryAt: 1,
                  failure: null,
                },
                {
                  provider: 'google-drive',
                  status: 'completed',
                  attempts: 1,
                  retryAt: 0,
                  failure: null,
                },
              ],
            },
          ],
        })
      )
    )
    await until(() => expect(restore().disabled).toBe(false))
  })
})

/* ------------------------------------------------------------- study profile */

function enrolled(
  stage: StudyEnrollment['stage'],
  admittedTerm: StudyEnrollment['admittedTerm'],
  entryGrade: number
): StudyEnrollment {
  return { stage, entryKind: 'regular', admittedTerm, entryGrade }
}
function studyWorkspace(): Workspace {
  const workspace = workspaceFixture()
  workspace.academicProfile.admissionYear = 2026
  const enrollments: StudyEnrollment[] = [enrolled('undergraduate', '2026-1Q', 1)]
  workspace.academicProfile.studyEnrollments = enrollments
  return workspace
}

const stageSelect = (pane: HTMLElement) =>
  pane.querySelector<HTMLButtonElement>('[role="combobox"][aria-label="Degree program"]')!

const yearSelect = (pane: HTMLElement) =>
  pane.querySelector<HTMLButtonElement>(
    '[data-setting="admission-year"] [role="combobox"]'
  )!

const departmentSelect = (pane: HTMLElement) =>
  pane.querySelector<HTMLButtonElement>('[data-setting="department"] [role="combobox"]')!

/** The syllabus departments as Core's finder page names them, in English
 * (the suite's content language). */
const finderDepartments = () =>
  (
    JSON.parse(readRepoFile('crates/app-rules/src/school/departments.json')) as {
      id: string
      name: { en: string }
    }[]
  ).map((department) => ({ ...department, name: department.name.en }))

/** Commits the study profile and the settings the way Core stores them. */
const publishEdits: Apply = (intent, core) => {
  applySettings(intent, core)
  if (intent.kind !== 'setStudyProfile') return
  const next = structuredClone(core.workspace)
  next.academicProfile.admissionYear = intent.admissionYear ?? undefined
  next.academicProfile.studyEnrollments = intent.studyEnrollments
  core.publish(next)
}

async function mountStudy(
  workspace: Workspace,
  options: { handle?: Handler; apply?: Apply } = {}
): Promise<MountedApp> {
  const mounted = await mountSettings(paths.settings('study'), {
    workspace,
    handle: options.handle,
    apply: options.apply,
    finder: () => ({
      context: { departments: finderDepartments() },
      reads: ['settings'],
      seq: 0,
    }),
  })
  app = mounted
  await until(() => {
    if (!stageSelect(settingsPane(mounted)))
      throw new Error('The study stages are not ready.')
  })
  return mounted
}

/** Every study-profile write the page sent to Core, accepted or not. */
const writes = (mounted: MountedApp) =>
  mounted.core
    .commands('commit')
    .filter(({ args }) => (args.intent as { kind: string }).kind === 'setStudyProfile')
    .length

/** Chooses once the editor is free again after the previous save. */
async function chooseWhenFree(
  select: () => HTMLButtonElement,
  value: string
): Promise<void> {
  await until(() => expect(select().disabled).toBe(false))
  await chooseOption(select(), value)
}

/** Stores a profile edit made on another device, tells the shell, and waits
 * until it has read the workspace again. */
async function changeElsewhere(
  mounted: MountedApp,
  edit: (workspace: Workspace) => void
): Promise<void> {
  const next = structuredClone(mounted.core.workspace)
  edit(next)
  mounted.core.publish(next)
  const reads = () =>
    mounted.core
      .commands('schedule_query')
      .filter(({ args }) =>
        (args.queries as { kind: string }[]).some((query) => query.kind === 'records')
      ).length
  const before = reads()
  await act(async () =>
    mounted.core.emit('workspace-changed', {
      seq: mounted.core.commit().seq,
      source: 'cloud-sync',
      changes: ['settings'],
    })
  )
  await until(() => expect(reads()).toBeGreaterThan(before))
  // Let the answer reach the page.
  await advance(100)
}

describe('Study profile', () => {
  it('offers the detected entry year without saving it, then saves each choice at once from what is stored', async () => {
    const workspace = studyWorkspace()
    delete workspace.academicProfile.admissionYear
    workspace.academicProfile.studyEnrollments = []
    const mounted = await mountStudy(workspace, {
      apply: publishEdits,
      handle: (command) =>
        command === 'school_credential_status'
          ? {
              science: saved(),
              tokyoTech: notConfigured(),
              suggestedAdmissionYear: 2025,
            }
          : undefined,
    })
    const pane = settingsPane(mounted)
    const profile = () => mounted.core.workspace.academicProfile

    // A detected year is a suggestion: nothing is stored until it is chosen.
    const offer = await until(() => buttonIn(pane, 'Use 2025 from your school account'))
    expect(writes(mounted)).toBe(0)
    await click(offer)
    await until(() => expect(profile().admissionYear).toBe(2025))

    // A programme is admitted in the first quarter of the entry year.
    await chooseWhenFree(() => stageSelect(pane), 'undergraduate')
    await until(() =>
      expect(profile().studyEnrollments).toEqual([
        {
          stage: 'undergraduate',
          entryKind: 'unknown',
          admittedTerm: '2025-1Q',
        },
      ])
    )

    // Each later choice changes only itself.
    await chooseWhenFree(() => yearSelect(pane), '2024')
    await until(() => expect(profile().admissionYear).toBe(2024))
    await chooseWhenFree(() => stageSelect(pane), 'professional')
    await until(() =>
      expect(profile().studyEnrollments).toEqual([
        {
          stage: 'professional',
          entryKind: 'unknown',
          admittedTerm: '2025-1Q',
        },
      ])
    )
    expect(profile().admissionYear).toBe(2024)

    // The department is a setting of its own and keeps the profile.
    await chooseOption(departmentSelect(pane), 'cs')
    await until(() => expect(mounted.core.workspace.settings.departmentId).toBe('cs'))
    expect(profile().admissionYear).toBe(2024)
  })

  it('locks the stage editors while a save is in flight and starts again from what is stored when it is refused', async () => {
    let refuse!: () => void
    let held = true
    const mounted = await mountStudy(studyWorkspace(), {
      apply: publishEdits,
      // The host answers the first save only when the test lets it, which
      // is the only way to observe a real mutation in flight, and then
      // refuses it. Later saves commit.
      handle: (command) => {
        if (command !== 'commit' || !held) return undefined
        held = false
        return new Promise((_, reject) => {
          refuse = () => reject(new Error('duplicate term'))
        })
      },
    })
    const pane = settingsPane(mounted)

    await chooseOption(stageSelect(pane), 'doctoral')
    await until(() => expect(stageSelect(pane).disabled).toBe(true))
    expect(yearSelect(pane).disabled).toBe(true)

    await act(async () => refuse())
    // The refused programme did not stay: the next choice builds on the
    // stored one.
    await chooseWhenFree(() => yearSelect(pane), '2025')
    await until(() => expect(mounted.core.intentsOf('setStudyProfile')).toHaveLength(1))
    expect(mounted.core.intentsOf('setStudyProfile')[0]).toEqual({
      kind: 'setStudyProfile',
      admissionYear: 2025,
      studyEnrollments: [enrolled('undergraduate', '2026-1Q', 1)],
    })
  })

  it('never overwrites a profile changed elsewhere and builds on one that arrives after a save', async () => {
    const initial = studyWorkspace()
    delete initial.academicProfile.admissionYear
    initial.academicProfile.studyEnrollments = []
    const mounted = await mountStudy(initial, { apply: publishEdits })
    const pane = settingsPane(mounted)
    await until(() => expect(mounted.core.listenerCount('workspace-changed')).toBe(1))

    // Without a year the programme cannot be stored yet; it waits.
    await chooseOption(stageSelect(pane), 'doctoral')
    await flush()
    expect(writes(mounted)).toBe(0)

    // Another device changes the profile while the programme waits.
    // Choosing the year then writes nothing; the page takes the newer one.
    await changeElsewhere(mounted, (next) => {
      next.academicProfile.studyEnrollments = [enrolled('master', '2024-1Q', 1)]
    })
    await chooseOption(yearSelect(pane), '2025')
    await flush()
    expect(writes(mounted)).toBe(0)
    await chooseWhenFree(() => yearSelect(pane), '2024')
    await until(() => expect(mounted.core.intentsOf('setStudyProfile')).toHaveLength(1))
    expect(mounted.core.intentsOf('setStudyProfile')[0]).toEqual({
      kind: 'setStudyProfile',
      admissionYear: 2024,
      studyEnrollments: [enrolled('master', '2024-1Q', 1)],
    })

    // A newer profile arriving after that save is what the next choice
    // builds on, not the page's own last save.
    await until(() => expect(stageSelect(pane).disabled).toBe(false))
    await changeElsewhere(mounted, (next) => {
      next.academicProfile.studyEnrollments = [enrolled('doctoral', '2026-1Q', 2)]
    })
    await chooseWhenFree(() => yearSelect(pane), '2023')
    await until(() => expect(mounted.core.intentsOf('setStudyProfile')).toHaveLength(2))
    expect(mounted.core.intentsOf('setStudyProfile')[1]).toEqual({
      kind: 'setStudyProfile',
      admissionYear: 2023,
      studyEnrollments: [enrolled('doctoral', '2026-1Q', 2)],
    })
  })
})

/* ------------------------------------------------------------- agent access */

describe('Agent access', () => {
  it('installs and removes an assistant in one click and keeps the token out of the page', async () => {
    const url = 'http://127.0.0.1:47832/mcp'
    const token = 'private-test-token'
    // jsdom has no clipboard; the desktop webview does.
    const copy = vi.fn(async (_text: string) => undefined)
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: copy },
    })
    const workspace = workspaceFixture()
    workspace.settings.agentAccess = { enabled: true }
    let installed = false
    let refuse = false
    const mounted = await mountSettings(paths.settings('agent'), {
      workspace,
      handle: (command) => {
        if (command === 'agent_connection') return { state: 'listening', url, token }
        if (command === 'agent_clients')
          return [{ client: 'claude-code', installed, removable: true }]
        if (command === 'install_agent_client' || command === 'remove_agent_client') {
          if (refuse) throw { code: 'agent-client-setup', detail: '' }
          installed = command === 'install_agent_client'
          return null
        }
        return undefined
      },
    })
    app = mounted
    const pane = await until(() => settingsPane(mounted))
    const row = (name: string) =>
      [...pane.querySelectorAll<HTMLElement>('.row[role="group"]')].find(
        (row) => row.querySelector('b')?.textContent === name
      )!

    const claudeCode = (label: string) =>
      until(() => {
        const button = buttonIn(row('Claude Code'), label)
        expect(button.disabled).toBe(false)
        return button
      })

    await click(await claudeCode('Install'))
    await until(() => expect(installed).toBe(true))
    expect(sent(mounted.core, 'install_agent_client')).toEqual({
      client: 'claude-code',
    })

    // A refused removal leaves the assistant set up.
    refuse = true
    await click(await claudeCode('Remove'))
    await until(() =>
      expect(sent(mounted.core, 'remove_agent_client')).toEqual({
        client: 'claude-code',
      })
    )
    expect(installed).toBe(true)
    refuse = false
    await click(await claudeCode('Remove'))
    await until(() => expect(installed).toBe(false))

    // Any other assistant takes the address and the whole token.
    await click(buttonIn(pane, 'Copy token'))
    await until(() => expect(copy).toHaveBeenCalledWith(token))
    expect(document.body.innerHTML).not.toContain(token)
  })
})

describe('Academic calendar profile', () => {
  it('saves custom class times, keeps them when the save is refused, and restores official times', async () => {
    const workspace = workspaceFixture()
    workspace.academicProfile.studyEnrollments = [
      { stage: 'master', entryKind: 'regular', admittedTerm: '2026-1Q' },
    ]
    let rejectSave = true
    const mounted = await mountSettings(paths.settings('class-times'), {
      workspace,
      queries: {
        // Native validation is covered in Rust. This host supplies its accepted
        // profile so this case exercises the real form and mutation wiring.
        validateAcademicProfile: (query) =>
          (query as { profile: Workspace['academicProfile'] }).profile,
      },
      handle: (command) => {
        if (command === 'commit' && rejectSave) throw new Error('Cannot save profile')
        return undefined
      },
      apply: (intent, core) => {
        if (intent.kind === 'editAcademicProfile') {
          core.publish({ ...core.workspace, academicProfile: intent.edited })
        }
      },
    })
    app = mounted
    const pane = await until(() => settingsPane(mounted))
    const start = () =>
      pane.querySelector<HTMLInputElement>('[aria-label="Periods 1–2 start time"]')!
    const official = (await until(() => start())).value
    await typeInto(start(), '07:30')
    await clickButton(pane, 'Save')
    // The refusal is reported and the typed time stays for another try.
    await until(() => expect(pane.querySelector('[role="alert"]')).not.toBeNull())
    expect(start().value).toBe('07:30')
    rejectSave = false
    await clickButton(pane, 'Save')
    await until(() =>
      expect(mounted.core.workspace.academicProfile.teachingPeriods?.[0].startTime).toBe(
        '07:30'
      )
    )
    expect(mounted.core.workspace.academicProfile.studyEnrollments).toEqual(
      workspace.academicProfile.studyEnrollments
    )
    // Reopening the editor reads the committed profile, not the previous draft.
    await mounted.go(paths.home())
    await mounted.go(paths.settings('class-times'))
    await until(() => expect(start()?.value).toBe('07:30'))
    await clickButton(pane, 'Use official times')
    expect(start().value).toBe(official)
    await clickButton(pane, 'Save')
    await until(() =>
      expect(mounted.core.workspace.academicProfile.teachingPeriods).toBeNull()
    )
  })

  it('gives one year its own quarter starts and returns it to the official ones', async () => {
    const starts = (year: number, first = `${year}-04-07`) => ({
      '1Q': first,
      '2Q': `${year}-06-10`,
      '3Q': `${year}-10-01`,
      '4Q': `${year}-12-03`,
    })
    const workspace = workspaceFixture()
    const other = {
      academicYear: YEAR + 1,
      quarterStarts: starts(YEAR + 1),
    }
    workspace.academicProfile.years = [other]
    const mounted = await mountSettings(paths.settings('calendar'), {
      workspace,
      queries: {
        academicYears: { currentYear: YEAR, years: [YEAR, YEAR + 1] },
        academicYear: {
          year: YEAR,
          quarters: Object.entries(starts(YEAR)).map(([quarter, from]) => ({
            quarter,
            from,
            to: from,
            origin: 'official',
          })),
          days: [],
          importantDates: [],
          published: true,
        },
        validateAcademicProfile: (query) =>
          (query as { profile: Workspace['academicProfile'] }).profile,
      },
      apply: (intent, core) => {
        if (intent.kind === 'editAcademicProfile') {
          core.publish({ ...core.workspace, academicProfile: intent.edited })
        }
      },
    })
    app = mounted
    const pane = await until(() => settingsPane(mounted))
    const quarter = () =>
      pane.querySelector<HTMLElement>('[data-setting="quarters"] button')
    const openQuarter = async () => {
      await until(() => expect(quarter()).not.toBeNull())
      await click(quarter())
    }
    const years = () => mounted.core.workspace.academicProfile.years
    await openQuarter()
    // The editor starts from the dates in effect.
    const first = pane.querySelector<HTMLInputElement>('input[name="1Q"]')!
    expect(first.value).toBe(`${YEAR}-04-07`)
    await typeInto(first, `${YEAR}-04-14`)
    await clickButton(pane, 'Save')
    await until(() =>
      expect(years()).toEqual([
        other,
        { academicYear: YEAR, quarterStarts: starts(YEAR, `${YEAR}-04-14`) },
      ])
    )
    await openQuarter()
    await clickButton(pane, 'Use official')
    await clickButton(await until(() => openDialog()), 'Use official')
    await until(() => expect(years()).toEqual([other]))
  })
})

describe('Page redesign', () => {
  it("edits the app's own source, keeps a refused edit, and resets to it", async () => {
    const builtIn = { css: '.card {}\n', js: 'boxWideTables();\n' }
    let own = { css: '', js: '' }
    let rejectSave = true
    const mounted = await mountSettings(paths.settings('extensions'), {
      capabilities: { schoolWeb: true },
      queries: {
        preferences: () => ({
          siteStyles: [{ site: 'kyomu', on: false, edited: Boolean(own.css || own.js) }],
        }),
        siteStyleSource: () => ({
          css: own.css || builtIn.css,
          js: own.js || builtIn.js,
        }),
      },
      handle: (command) => {
        if (command === 'commit' && rejectSave) throw new Error('Cannot save styles')
        return undefined
      },
      apply: (intent) => {
        if (intent.kind !== 'setPreferences') return
        for (const change of intent.changes)
          if (change.name === 'siteStyles')
            own = {
              css: change.css === builtIn.css ? '' : change.css,
              js: change.js === builtIn.js ? '' : change.js,
            }
      },
    })
    app = mounted
    const pane = await until(() => settingsPane(mounted))
    const fold = await until(() => {
      const trigger = pane.querySelector('[data-setting="sites"] [aria-expanded]')
      expect(trigger).not.toBeNull()
      return trigger
    })
    await click(fold)
    const css = () => pane.querySelector('textarea')!
    await until(() => expect(css()?.value).toBe(builtIn.css))
    expect(buttonIn(pane, 'Reset').disabled).toBe(true)

    await typeInto(css(), '.card { margin: 0 }')
    await clickButton(pane, 'Save')
    await flush()
    expect(css().value).toBe('.card { margin: 0 }')
    expect(buttonIn(pane, 'Save').disabled).toBe(false)
    // Folding the editors loses no edit either.
    await click(fold)
    await click(fold)
    await until(() => expect(css()?.value).toBe('.card { margin: 0 }'))

    rejectSave = false
    await clickButton(pane, 'Save')
    await until(() => expect(own).toEqual({ css: '.card { margin: 0 }', js: '' }))
    await until(() => expect(buttonIn(pane, 'Save').disabled).toBe(true))
    // Whether it is edited comes from another query than the source.
    await until(() => expect(buttonIn(pane, 'Reset').disabled).toBe(false))
    await clickButton(pane, 'Reset')
    await answerDialog('Reset')
    await until(() => expect(css().value).toBe(builtIn.css))
    expect(own).toEqual({ css: '', js: '' })
    await until(() => expect(buttonIn(pane, 'Reset').disabled).toBe(true))
  })
})

describe('Course files', () => {
  it('removes month-old workspaces only after the in-app confirmation', async () => {
    // The shell's window.confirm is asynchronous, so a `!confirm()` guard
    // never stopped this cleanup; the in-app dialog has to answer first.
    const mounted = await mountSettings(paths.settings('files'), {
      handle: (command) => (command === 'clean_workspaces' ? 2 : undefined),
    })
    app = mounted
    const pane = await until(() => settingsPane(mounted))
    const remove = 'Remove month-old assignment folders'
    await findButton(pane, remove)

    await clickButton(pane, remove)
    const dialog = await until(() => openDialog())
    await clickButton(dialog, 'Cancel')
    await until(() => expect(document.querySelector('[role="dialog"]')).toBeNull())
    expect(mounted.core.commands('clean_workspaces')).toHaveLength(0)

    await clickButton(pane, remove)
    await answerDialog('Remove')
    await until(() => expect(mounted.core.commands('clean_workspaces')).toHaveLength(1))
  })
})

describe('Notification preferences', () => {
  it('persists reminder choices and reconciles notification permission with the OS', async () => {
    const sent: unknown[] = []
    const workspace = workspaceFixture()
    workspace.settings.notifications.localPermission = 'denied'
    let notificationPermission: 'granted' | 'denied' = 'granted'
    app = await mountSettings(paths.settings('notifications'), {
      workspace,
      capabilities: { notifications: true },
      handle: (command, args) => {
        // The system's real answer, which the stored permission must follow.
        if (
          command === 'request_notification_permission' ||
          command === 'notification_permission'
        )
          return notificationPermission
        if (command === 'notify') return (sent.push(args), true)
      },
      apply: applySettings,
    })
    const pane = await until(() => settingsPane(app!))
    // A persisted refusal must not disable reminders after the OS allows them.
    await until(() =>
      expect(app!.core.workspace.settings.notifications.localPermission).toBe('granted')
    )
    const classTime = pane.querySelector<HTMLInputElement>(
      '[data-setting="class-lead"] [role="combobox"]'
    )!
    await chooseOption(classTime, '30')
    await until(() =>
      expect(app!.core.workspace.settings.notifications.classLeadMinutes).toBe(30)
    )
    const examTime = pane.querySelector<HTMLInputElement>(
      '[data-setting="exam-lead"] [role="combobox"]'
    )!
    await chooseOption(examTime, '1440')
    await until(() =>
      expect(app!.core.workspace.settings.notifications.examLeadMinutes).toBe(1440)
    )
    const exams = pane.querySelector('[data-setting="exams"] [role="switch"]')!
    await click(exams)
    await until(() => expect(pane.querySelector('[data-setting="exam-lead"]')).toBeNull())
    expect(app.core.workspace.settings.notifications.classes).toBe(true)
    await click(exams)
    await until(() =>
      expect(pane.querySelector('[data-setting="exam-lead"]')).not.toBeNull()
    )
    expect(app.core.workspace.settings.notifications.examLeadMinutes).toBe(1440)
    const assignmentTime = pane.querySelector<HTMLInputElement>(
      '[aria-label="Assignment reminder times"]'
    )!
    await chooseOption(assignmentTime, '180')
    await until(() =>
      expect(app!.core.workspace.settings.notifications.assignmentLeadMinutes).toEqual([
        1440, 60, 180,
      ])
    )
    const assignments = pane.querySelector(
      '[data-setting="assignments"] [role="switch"]'
    )!
    await click(assignments)
    await until(() =>
      expect(pane.querySelector('[data-setting="assignment-lead"]')).toBeNull()
    )
    await click(assignments)
    await until(() =>
      expect(pane.querySelector('[data-setting="assignment-lead"]')).not.toBeNull()
    )
    expect(app.core.workspace.settings.notifications.assignmentLeadMinutes).toEqual([
      1440, 60, 180,
    ])

    // A test notification asks the system first; a refusal sends nothing.
    notificationPermission = 'denied'
    await click(
      pane.querySelector<HTMLButtonElement>('[data-setting="test-notification"] button')!
    )
    await until(() =>
      expect(app!.core.workspace.settings.notifications.localPermission).toBe('denied')
    )
    expect(sent).toEqual([])
    await until(() =>
      expect(app!.core.commands('open_notification_settings')).toHaveLength(1)
    )

    // Returning from System Settings restores permission without another send.
    notificationPermission = 'granted'
    await act(async () => window.dispatchEvent(new Event('focus')))
    await until(() =>
      expect(app!.core.workspace.settings.notifications.localPermission).toBe('granted')
    )
    expect(sent).toEqual([])
    await click(
      pane.querySelector<HTMLButtonElement>('[data-setting="test-notification"] button')!
    )
    await until(() => expect(sent).toHaveLength(1))
  })
})

describe('About page', () => {
  it('opens each of its links, on the page and in its dialogs, through Core', async () => {
    app = await mountSettings(paths.about())
    const opened = new Set<unknown>()
    // Core keeps the addresses; the page names the link it wants.
    const open = async (button: HTMLButtonElement) => {
      await click(button)
      await until(() =>
        expect(app!.core.commands('open_project_link')).toHaveLength(opened.size + 1)
      )
      opened.add(app!.core.commands('open_project_link').at(-1)!.args.link)
    }
    for (const row of ['website', 'github', 'sponsor'])
      await open(await find<HTMLButtonElement>(app.host, `button[data-setting="${row}"]`))
    for (const [sheet, links] of [
      ['sources', ['data']],
      ['privacy', ['privacy']],
      ['licenses', ['license', 'notice']],
    ] as const) {
      await click(
        await find<HTMLButtonElement>(app.host, `button[data-setting="${sheet}"]`)
      )
      const dialog = await until(() => openDialog())
      for (const link of links)
        await open(await find<HTMLButtonElement>(dialog, `button[data-link="${link}"]`))
      await click(await find<HTMLButtonElement>(dialog, 'button[aria-label]'))
      await until(() => expect(document.querySelector('[role="dialog"]')).toBeNull())
    }
    // Each link has its own destination.
    expect([...opened].sort()).toEqual([
      'data',
      'license',
      'notice',
      'privacy',
      'source',
      'sponsor',
      'website',
    ])
  })
})

describe('Campus VPN', () => {
  const status = { address: null, expiresAt: null }
  const connected = { ...status, state: 'connected', error: null }
  async function mountVpn(error: string, ready?: () => boolean) {
    const failed = { ...status, state: 'error', error }
    const mounted = await mountSettings(paths.tools(), {
      tools: ['campus-vpn'],
      commands: {
        'plugin:campus-vpn|status': () => failed,
        'plugin:campus-vpn|install': () =>
          ready?.() ? { ...status, state: 'disconnected', error: null } : failed,
        'plugin:campus-vpn|connect': () => connected,
      },
    })
    app = mounted
    return {
      pane: await find(mounted.host, '.tools'),
      core: mounted.core,
    }
  }

  it('connects again after a tunnel failed, though the helper still reports it', async () => {
    vi.stubGlobal('__ISCT_COMPANION_NATIVE_OS__', 'windows')
    const { pane, core } = await mountVpn('tunnel_failed')
    await click(await findButton(pane, 'Connect'))
    await until(() => expect(core.commands('plugin:campus-vpn|connect')).toHaveLength(1))
  })

  // A macOS helper waits for the person to allow it in Login Items. Connect
  // must ask for that again rather than spend a one-time APM login on a
  // helper that cannot start the tunnel, and connect once it is allowed.
  it("asks for the helper's approval before it signs in", async () => {
    // Left to the default OS: the page has no platform branch for this,
    // and a macOS binary also starts its widget links, which the scripted
    // host does not serve.

    let allowed = false
    const { pane, core } = await mountVpn('helper_needs_approval', () => allowed)
    await click(await findButton(pane, 'Allow'))
    await until(() => expect(core.commands('plugin:campus-vpn|install')).toHaveLength(1))
    expect(core.commands('plugin:campus-vpn|connect')).toHaveLength(0)
    allowed = true
    await clickButton(pane, 'Allow')
    await click(await findButton(pane, 'Connect'))
    await until(() => expect(core.commands('plugin:campus-vpn|connect')).toHaveLength(1))
  })

  // A macOS daemon registered from a copy of the app that is gone is
  // enabled yet never runs. Repair re-registers it; until the helper is up,
  // no login is spent on Connect.
  it('repairs a helper macOS does not start before it offers Connect', async () => {
    let repaired = false
    const { pane, core } = await mountVpn('helper_not_starting', () => repaired)
    await click(await findButton(pane, 'Repair'))
    await until(() => expect(core.commands('plugin:campus-vpn|install')).toHaveLength(1))
    repaired = true
    await until(() => expect(buttonIn(pane, 'Repair').disabled).toBe(false))
    await clickButton(pane, 'Repair')
    await findButton(pane, 'Connect')
    expect(core.commands('plugin:campus-vpn|install')).toHaveLength(2)
    expect(core.commands('plugin:campus-vpn|connect')).toHaveLength(0)
  })
})
