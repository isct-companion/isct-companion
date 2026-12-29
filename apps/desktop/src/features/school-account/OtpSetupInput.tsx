import { Check, KeyRound, Pencil, QrCode } from 'lucide-react'
import type { ReactNode } from 'react'
import {
  Button,
  FileButton,
  Group,
  Input,
  Paper,
  PasswordInput,
  Radio,
  SegmentedControl,
  Stack,
  Text,
} from '@mantine/core'
import { desktopBridge } from '@app/api/desktop-bridge'
import { confirmAction } from '@app/components/confirm'
import { Modal } from '@app/components/ui'
import { t } from '@app/i18n'
import { OtpGuideButton } from './OtpGuide'
import { QrCamera } from './QrCamera'
import { SchoolOtpCode } from './SchoolOtpCode'
import styles from './otp-setup-input.module.scss'
import { useSavedSecret, useSecretCopy } from './saved-secret'
import { useOtpImport, type OtpBranch, type OtpSource } from './use-otp-import'

type OtpImport = ReturnType<typeof useOtpImport>

interface OtpSetupInputProps {
  value: string
  saved: boolean
  otpOnly: boolean
  canShowCode: boolean
  disabled: boolean
  onChange: (value: string) => void
  onScanState: (scanning: boolean) => void
  openSetup: () => void
}

export function OtpSetupInput({
  value,
  saved,
  otpOnly,
  canShowCode,
  disabled,
  onChange,
  onScanState,
  openSetup,
}: OtpSetupInputProps) {
  // The SVG holds the secret, so it lives only while the dialog is open.
  const qr = useSavedSecret('otp-qr')
  const otp = useOtpImport({ value, onChange, saved, onScanState })
  const busy = disabled || otp.reading || otp.camera

  const startSetup = async () => {
    // Asked once, before the school page opens, whatever the school has: Core
    // then replaces an existing setup without asking again.
    const confirmed = await confirmAction(
      t('otpEnrollment.confirm'),
      t('otpEnrollment.start'),
      { title: t('otpEnrollment.help'), danger: false }
    )
    if (!confirmed) return
    // Back here the saved line shows, not this chooser.
    otp.setChanging(false)
    openSetup()
  }

  const savedText = t(
    otpOnly
      ? 'otpEnrollment.savedOnDevice'
      : 'settings.credentialImport.codesAreFilledInFor'
  )
  const exportButtons = (
    <Group gap="space2" wrap="nowrap" flex="none">
      <Button
        variant="light"
        leftSection={<QrCode size={14} aria-hidden />}
        disabled={busy || qr.busy || otpOnly || !canShowCode}
        title={otpOnly ? t('otpEnrollment.connectBeforeExport') : undefined}
        onClick={() => void qr.show()}
      >
        {t('settings.otp.showQRCode')}
      </Button>
      <CopySetupButton value={value} saved={saved} disabled={busy} />
    </Group>
  )
  return (
    <Input.Wrapper label={t('settings.main.oneTimePassword')} id="school-otp-setup">
      {!otp.choosing ? (
        <Group gap="space4" mih={34}>
          <Check size={16} color="var(--ok)" aria-hidden />
          {saved && !otp.read && canShowCode ? (
            <SchoolOtpCode disabled={busy} />
          ) : (
            <Text size="sm">{otp.read ? otp.readText : savedText}</Text>
          )}
          <Group gap="space5" wrap="nowrap" ml="auto">
            {exportButtons}
            <Button
              variant="subtle"
              disabled={busy}
              leftSection={<Pencil size={14} aria-hidden />}
              onClick={() => otp.setChanging(true)}
            >
              {t('settings.credentialImport.change')}
            </Button>
          </Group>
        </Group>
      ) : (
        <Radio.Group
          aria-label={t('settings.main.oneTimePassword')}
          value={otp.branch}
          onChange={(next) => otp.setBranch(next as OtpBranch)}
        >
          <Stack gap="space3">
            <OtpPath
              value="help"
              current={otp.branch}
              title={t('otpEnrollment.help')}
              hint={t('otpEnrollment.helpHint')}
            >
              <Button variant="light" disabled={busy} onClick={() => void startSetup()}>
                {t('otpEnrollment.start')}
              </Button>
            </OtpPath>
            <OtpPath
              value="import"
              current={otp.branch}
              title={t('otpEnrollment.import')}
              hint={t('otpEnrollment.importHint')}
            >
              <SegmentedControl
                size="xs"
                value={otp.source}
                onChange={(next) => otp.setSource(next as OtpSource)}
                data={[
                  {
                    value: 'export',
                    label: t('settings.credentialImport.sourceAuthenticator'),
                  },
                  {
                    value: 'paste',
                    label: t('settings.credentialImport.sourceTitechApp'),
                  },
                ]}
              />
              {otp.source === 'export' ? (
                <ScanSetup otp={otp} disabled={busy} />
              ) : (
                <PasteSetup
                  otp={otp}
                  value={value}
                  disabled={disabled || otp.reading}
                  exportButtons={exportButtons}
                />
              )}
              <Text size="xs" c="muted">
                {t('settings.credentialImport.readOnThisDevice')}
              </Text>
            </OtpPath>
            {/* Opened with Change: fold back to the setup just read, or drop
              a wrong entry and keep the saved one. */}
            {otp.changing && (otp.read || saved) && (
              <Group gap="space3">
                {otp.read && (
                  <Button variant="subtle" onClick={() => otp.setChanging(false)}>
                    {t('settings.credentialImport.collapse')}
                  </Button>
                )}
                {saved && (
                  <Button variant="subtle" color="muted" onClick={otp.keepSaved}>
                    {t('settings.credentialImport.keepTheSavedSetup')}
                  </Button>
                )}
              </Group>
            )}
          </Stack>
        </Radio.Group>
      )}
      {otp.choosing && otp.read && (
        <Text size="xs" c="ok">
          {otp.readText}
        </Text>
      )}
      {otp.error && (
        <Text size="sm" c="danger" role="alert" mt="space4">
          {otp.error}
        </Text>
      )}
      {otp.camera && (
        <QrCamera
          onClose={() => otp.setCamera(false)}
          onRead={(raw) => {
            otp.setCamera(false)
            otp.scan(raw)
          }}
        />
      )}
      {qr.value && <SetupQrDialog svg={qr.value} close={qr.hide} />}
      {otp.accounts.length > 0 && <AccountDialog otp={otp} />}
    </Input.Wrapper>
  )
}

interface OtpPathProps {
  value: OtpBranch
  current: OtpBranch
  title: string
  hint: string
  children: ReactNode
}

/**
 * One of the two ways to get school OTP into the app. They are mutually
 * exclusive, so they read as radio cards; each says what it does, and only
 * the chosen one shows its controls.
 */
function OtpPath({ value, current, title, hint, children }: OtpPathProps) {
  return (
    <Paper
      withBorder
      radius="sm"
      className={styles.otpPath}
      data-selected={value === current || undefined}
    >
      <Radio.Card value={value} withBorder={false} px="space6" py="space5">
        <Group gap="space5" align="flex-start" wrap="nowrap">
          <Radio.Indicator />
          <div>
            <Text fw={500}>{title}</Text>
            <Text size="sm" c="muted">
              {hint}
            </Text>
          </div>
        </Group>
      </Radio.Card>
      {/* Under the title, past the radio mark. */}
      {value === current && (
        <Stack
          gap="space4"
          align="flex-start"
          pt="space1"
          pe="space6"
          pb="space6"
          ps={36}
        >
          {children}
        </Stack>
      )}
    </Paper>
  )
}

interface ScanSetupProps {
  otp: OtpImport
  disabled: boolean
}

/** From an authenticator's export: its QR code, by camera or as an image. */
function ScanSetup({ otp, disabled }: ScanSetupProps) {
  return (
    <>
      <Text size="xs" c="muted">
        {t('settings.credentialImport.exportFromGoogleAuthenticator')}
      </Text>
      <Group gap="space4">
        <Button variant="light" disabled={disabled} onClick={() => otp.setCamera(true)}>
          {t('settings.credentialImport.scanQR')}
        </Button>
        <FileButton
          accept="image/png,image/jpeg,image/webp"
          onChange={(file) => file && otp.loadImage(file)}
        >
          {(props) => (
            <Button {...props} variant="light" disabled={disabled} loading={otp.reading}>
              {t('settings.otp.selectImage')}
            </Button>
          )}
        </FileButton>
        <OtpGuideButton guide="google" />
      </Group>
    </>
  )
}

interface PasteSetupProps {
  otp: OtpImport
  value: string
  disabled: boolean
  exportButtons: ReactNode
}

/** From the setup link or secret another app shows. */
function PasteSetup({ otp, value, disabled, exportButtons }: PasteSetupProps) {
  return (
    <>
      <Text size="xs" c="muted">
        {t('settings.credentialImport.pasteFromTitechApp')}
      </Text>
      <Group gap="space4" wrap="nowrap" w="100%">
        <PasswordInput
          id="school-otp-setup"
          size="xs"
          flex={1}
          miw={0}
          aria-label={t('settings.credentialImport.setupLinkOrSecret')}
          value={value}
          autoCapitalize="none"
          autoComplete="off"
          disabled={disabled}
          placeholder={t('settings.credentialImport.otpauthOrSecretKey')}
          onChange={(event) => otp.type(event.target.value)}
          onPaste={(event) => {
            const text = event.clipboardData.getData('text')
            if (!text.trim()) return
            event.preventDefault()
            otp.paste(text)
          }}
          onBlur={otp.readTyped}
        />
        {exportButtons}
      </Group>
      <OtpGuideButton guide="titechApp" />
    </>
  )
}

interface CopySetupButtonProps {
  value: string
  saved: boolean
  disabled: boolean
}

function CopySetupButton({ value, saved, disabled }: CopySetupButtonProps) {
  const { copied, copy } = useSecretCopy()
  const typed = Boolean(value.trim())
  // What is being typed is the person's own; the saved setup is read only
  // after the system's check.
  const copySetup = () =>
    void copy(() =>
      typed
        ? desktopBridge.copyOtpDraft(value)
        : desktopBridge.copySavedSecret('otp-setup')
    )
  const Glyph = copied ? Check : KeyRound
  return (
    <Button
      variant="light"
      aria-label={t('settings.otp.copyOTPSetup')}
      disabled={disabled || (!typed && !saved)}
      leftSection={<Glyph size={14} aria-hidden />}
      onClick={copySetup}
    >
      {t(
        copied
          ? 'settings.credentialImport.copied'
          : 'settings.credentialImport.copySetup'
      )}
    </Button>
  )
}

interface SetupQrDialogProps {
  svg: string
  close: () => void
}

/** The saved setup as a QR code another authenticator scans. */
function SetupQrDialog({ svg, close }: SetupQrDialogProps) {
  return (
    <Modal
      opened
      centered
      onClose={close}
      title={t('settings.otp.addToAnotherAuthenticator')}
    >
      <Stack gap="space5" align="center">
        <img
          className={styles.otpQr}
          alt={t('settings.otp.otpSetupQRCode')}
          src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`}
        />
        <Text size="sm">{t('settings.otp.scanThisWithAnyAuthenticator')}</Text>
        <Text size="xs" c="muted">
          {t('settings.otp.anyoneWhoSeesThisQR')}
        </Text>
      </Stack>
    </Modal>
  )
}

interface AccountDialogProps {
  otp: OtpImport
}

/** An export may hold several accounts; the person names the school's. */
function AccountDialog({ otp }: AccountDialogProps) {
  return (
    <Modal
      opened
      onClose={otp.dropAccounts}
      title={t('settings.otp.chooseYourSchoolAccount')}
    >
      <Stack gap="space4" mah={360} style={{ overflowY: 'auto' }}>
        {otp.accounts.map((account, index) => (
          <Button key={index} variant="light" onClick={() => otp.choose(account)}>
            {[account.issuer, account.label].filter(Boolean).join(' · ') ||
              t('settings.otp.accountNumber', { number: index + 1 })}
          </Button>
        ))}
      </Stack>
    </Modal>
  )
}
