import { Check, KeyRound, Pencil, QrCode } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  Alert,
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
} from "@mantine/core";
import { Modal } from "../../components/ui";
import { t } from "../../i18n";
import { desktopBridge } from "../../api/native";
import {
  importOtp,
  readOtpImage,
  type OtpImportAccount,
} from "../../platform/otp-import";
import { errorCode } from "../../api/native-error";
import { errorText } from "../../lib/error-text";
import { confirmAction } from "../../components/confirm";
import { OtpGuideButton } from "./OtpGuide";
import { SchoolOtpCode } from "./SchoolOtpCode";
import { useSavedSecret, useSecretCopy } from "./saved-secret";
import { QrCamera } from "./QrCamera";
import styles from "./otp-setup-input.module.scss";

/** How the setup reaches the app: the app sets it up at school, or it is
 * imported from where the person already has it. */
type OtpBranch = "help" | "import";
/** Where an imported setup comes from. */
type OtpSource = "export" | "paste";

/**
 * One of the two ways to get school OTP into the app. They are mutually
 * exclusive, so they read as radio cards; each says what it does, and only
 * the chosen one shows its controls.
 */
function OtpPath({
  value,
  current,
  title,
  hint,
  children,
}: {
  value: OtpBranch;
  current: OtpBranch;
  title: string;
  hint: string;
  children: React.ReactNode;
}) {
  return (
    <Paper
      withBorder
      className={styles.otpPath}
      data-selected={value === current || undefined}
    >
      <Radio.Card
        value={value}
        withBorder={false}
        className={styles.otpPathHead}
      >
        <Radio.Indicator />
        <span>
          <b>{title}</b>
          <small>{hint}</small>
        </span>
      </Radio.Card>
      {value === current && (
        <div className={styles.otpPathBody}>{children}</div>
      )}
    </Paper>
  );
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
}: {
  value: string;
  saved: boolean;
  otpOnly: boolean;
  canShowCode: boolean;
  disabled: boolean;
  onChange: (value: string) => void;
  onScanState: (scanning: boolean) => void;
  openSetup: () => void;
}) {
  const { copied, copy } = useSecretCopy();
  // The SVG holds the secret, so it lives only while the dialog is open.
  const qr = useSavedSecret("otp-qr");
  const [camera, setCamera] = useState(false);
  const [reading, setReading] = useState(false);
  const [accounts, setAccounts] = useState<OtpImportAccount[]>([]);
  const [error, setError] = useState("");
  // What the field holds was read: the account's name, or "" for a bare
  // secret. `null` until something is read.
  const [label, setLabel] = useState<string | null>(null);
  const [changing, setChanging] = useState(false);
  const [branch, setBranch] = useState<OtpBranch>("help");
  const [source, setSource] = useState<OtpSource>("export");
  // A newly saved setup closes the chooser again.
  useEffect(() => setChanging(false), [saved]);
  const generation = useRef(0);
  useEffect(
    () => () => {
      generation.current += 1;
    },
    [],
  );
  useEffect(() => {
    onScanState(camera || reading);
    return () => onScanState(false);
  }, [camera, reading, onScanState]);
  // A good read from a scan, an image or a paste folds the chooser into one
  // line, like a saved setup. A typed entry read as the field loses focus
  // stays open: that blur is often the press on Connect, which must not move
  // away before the pointer comes up.
  const choose = (account: OtpImportAccount, fold = true) => {
    onChange(account.setup);
    // What was read lands in the paste field, so Change shows it there.
    setBranch("import");
    setSource("paste");
    setLabel(account.label || account.issuer);
    setAccounts([]);
    setError("");
    setChanging(!fold);
  };
  // `pasted` text is a setup link or secret, not a QR code, so a payload Core
  // cannot read is worded for what the person gave.
  const load = async (source: string | File, pasted = false, fold = true) => {
    const current = ++generation.current;
    setError("");
    // Only decoding an image takes long enough to hold Connect back; text
    // is read at once, and Connect sends the field as it is anyway.
    if (typeof source !== "string") setReading(true);
    try {
      let payload: string;
      try {
        payload =
          typeof source === "string" ? source : await readOtpImage(source);
      } catch (reason) {
        if (current === generation.current)
          setError(
            reason instanceof Error
              ? reason.message
              : t("settings.otp.noQRCodeFoundChoose"),
          );
        return;
      }
      try {
        const found = await importOtp(payload);
        if (current !== generation.current) return;
        if (found.length === 1) choose(found[0], fold);
        else setAccounts(found);
      } catch (reason) {
        if (current !== generation.current) return;
        setError(
          pasted && errorCode(reason) === "otp-import-invalid"
            ? t("settings.credentialImport.notASetupLinkOrSecret")
            : errorText(reason),
        );
      }
    } finally {
      if (current === generation.current) setReading(false);
    }
  };
  // What the field holds was read and is waiting for Connect.
  const read = label !== null && Boolean(value.trim());
  // The chooser folds to one line once a setup is saved or read; Change
  // opens it again, to fix a wrong image or link.
  const choosing = changing || (value.trim() ? !read : !saved);
  const busy = disabled || reading || camera;
  const readText = t(
    "settings.credentialImport.readAccountReadyOnceConnected",
    {
      account: label || t("settings.credentialImport.otpSecret"),
    },
  );
  const copyButton = (
    <Button
      variant="light"
      size="xs"
      aria-label={t("settings.otp.copyOTPSetup")}
      disabled={busy || (!value.trim() && !saved) || !desktopBridge}
      leftSection={
        copied ? (
          <Check size={14} strokeWidth={1.75} aria-hidden />
        ) : (
          <KeyRound size={14} strokeWidth={1.75} aria-hidden />
        )
      }
      onClick={() =>
        // What is being typed is the person's own; the saved setup is read
        // only after the system's check.
        void copy(() =>
          value.trim()
            ? desktopBridge?.copyOtpDraft(value)
            : desktopBridge?.copySavedSecret("otp-setup"),
        )
      }
    >
      {t(
        copied
          ? "settings.credentialImport.copied"
          : "settings.credentialImport.copySetup",
      )}
    </Button>
  );
  const exportButtons = (
    <Group gap="space2" wrap="nowrap">
      <Button
        variant="light"
        size="xs"
        leftSection={<QrCode size={14} strokeWidth={1.75} aria-hidden />}
        disabled={busy || qr.busy || otpOnly || !canShowCode || !desktopBridge}
        title={otpOnly ? t("otpEnrollment.connectBeforeExport") : undefined}
        onClick={() => void qr.show()}
      >
        {t("settings.otp.showQRCode")}
      </Button>
      {copyButton}
    </Group>
  );
  return (
    <Input.Wrapper
      className={styles.otpSetupField}
      label={t("settings.main.oneTimePassword")}
      id="school-otp-setup"
    >
      {!choosing ? (
        <div className={styles.otpSaved}>
          <Check size={16} strokeWidth={1.75} aria-hidden />
          {saved && !read && canShowCode ? (
            <SchoolOtpCode disabled={busy} />
          ) : (
            <Text size="sm">
              {read
                ? readText
                : t(
                    otpOnly
                      ? "otpEnrollment.savedOnDevice"
                      : "settings.credentialImport.codesAreFilledInFor",
                  )}
            </Text>
          )}
          <Group gap="space5" wrap="nowrap" ml="auto">
            {exportButtons}
            <Button
              variant="subtle"
              size="xs"
              disabled={busy}
              leftSection={<Pencil size={14} strokeWidth={1.75} aria-hidden />}
              onClick={() => setChanging(true)}
            >
              {t("settings.credentialImport.change")}
            </Button>
          </Group>
        </div>
      ) : (
        <Radio.Group
          aria-label={t("settings.main.oneTimePassword")}
          value={branch}
          onChange={(next) => setBranch(next as OtpBranch)}
        >
          <Stack gap="space3">
            <OtpPath
              value="help"
              current={branch}
              title={t("otpEnrollment.help")}
              hint={t("otpEnrollment.helpHint")}
            >
              {/* Asked once, before the school page opens, whatever the school
                has: Core then replaces an existing setup without asking again. */}
              <Button
                variant="light"
                disabled={busy}
                onClick={() =>
                  void confirmAction(
                    t("otpEnrollment.confirm"),
                    t("otpEnrollment.start"),
                    { title: t("otpEnrollment.help"), danger: false },
                  ).then((confirmed) => {
                    if (!confirmed) return;
                    // Back here the saved line shows, not this chooser.
                    setChanging(false);
                    openSetup();
                  })
                }
              >
                {t("otpEnrollment.start")}
              </Button>
            </OtpPath>
            <OtpPath
              value="import"
              current={branch}
              title={t("otpEnrollment.import")}
              hint={t("otpEnrollment.importHint")}
            >
              <SegmentedControl
                size="xs"
                value={source}
                onChange={(next) => setSource(next as OtpSource)}
                data={[
                  {
                    value: "export",
                    label: t("settings.credentialImport.sourceAuthenticator"),
                  },
                  {
                    value: "paste",
                    label: t("settings.credentialImport.sourceTitechApp"),
                  },
                ]}
              />
              {source === "export" ? (
                <>
                  <Text size="xs" c="muted">
                    {t(
                      "settings.credentialImport.exportFromGoogleAuthenticator",
                    )}
                  </Text>
                  <Group gap="space4">
                    <Button
                      size="xs"
                      variant="light"
                      disabled={busy}
                      onClick={() => setCamera(true)}
                    >
                      {t("settings.credentialImport.scanQR")}
                    </Button>
                    <FileButton
                      accept="image/png,image/jpeg,image/webp"
                      onChange={(file) => {
                        if (file) void load(file);
                      }}
                    >
                      {(props) => (
                        <Button
                          {...props}
                          size="xs"
                          variant="light"
                          disabled={busy}
                          loading={reading}
                        >
                          {t("settings.otp.selectImage")}
                        </Button>
                      )}
                    </FileButton>
                    <OtpGuideButton guide="google" />
                  </Group>
                </>
              ) : (
                <>
                  <Text size="xs" c="muted">
                    {t("settings.credentialImport.pasteFromTitechApp")}
                  </Text>
                  <Group
                    gap="space4"
                    wrap="nowrap"
                    className={styles.otpSetupRow}
                  >
                    <PasswordInput
                      id="school-otp-setup"
                      size="xs"
                      aria-label={t(
                        "settings.credentialImport.setupLinkOrSecret",
                      )}
                      value={value}
                      autoCapitalize="none"
                      autoComplete="off"
                      disabled={disabled || reading}
                      placeholder={t(
                        "settings.credentialImport.otpauthOrSecretKey",
                      )}
                      onChange={(event) => {
                        onChange(event.target.value);
                        setLabel(null);
                        setError("");
                      }}
                      // A paste or a finished entry is read at once; Connect is
                      // only for whether the school accepts it.
                      onPaste={(event) => {
                        const text = event.clipboardData.getData("text");
                        if (!text.trim()) return;
                        event.preventDefault();
                        void load(text, true);
                      }}
                      onBlur={() => {
                        if (value.trim() && label === null && !error)
                          void load(value, true, false);
                      }}
                    />
                    {exportButtons}
                  </Group>
                  <OtpGuideButton guide="titechApp" />
                </>
              )}
              <Text size="xs" c="muted">
                {t("settings.credentialImport.readOnThisDevice")}
              </Text>
            </OtpPath>
            {/* Opened with Change: fold back to the setup just read, or drop
              a wrong entry and keep the saved one. */}
            {changing && (read || saved) && (
              <Group gap="space3" className={styles.otpKeep}>
                {read && (
                  <Button
                    variant="subtle"
                    size="xs"
                    onClick={() => setChanging(false)}
                  >
                    {t("settings.credentialImport.collapse")}
                  </Button>
                )}
                {saved && (
                  <Button
                    variant="subtle"
                    size="xs"
                    color="muted"
                    onClick={() => {
                      generation.current += 1;
                      onChange("");
                      setLabel(null);
                      setError("");
                      setChanging(false);
                    }}
                  >
                    {t("settings.credentialImport.keepTheSavedSetup")}
                  </Button>
                )}
              </Group>
            )}
          </Stack>
        </Radio.Group>
      )}
      {choosing && read && (
        <Text size="xs" c="ok">
          {readText}
        </Text>
      )}
      {error && (
        <Alert color="danger" role="alert" mt="space4">
          {error}
        </Alert>
      )}
      {camera && (
        <QrCamera
          onClose={() => setCamera(false)}
          onRead={(raw) => {
            setCamera(false);
            void load(raw);
          }}
        />
      )}
      {qr.value && (
        <Modal
          opened
          centered
          onClose={qr.hide}
          title={t("settings.otp.addToAnotherAuthenticator")}
        >
          <Stack gap="space5" align="center">
            <img
              className={styles.otpQr}
              alt={t("settings.otp.otpSetupQRCode")}
              src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(qr.value)}`}
            />
            <Text size="sm">
              {t("settings.otp.scanThisWithAnyAuthenticator")}
            </Text>
            <Text size="xs" c="muted">
              {t("settings.otp.anyoneWhoSeesThisQR")}
            </Text>
          </Stack>
        </Modal>
      )}
      {!!accounts.length && (
        <Modal
          opened
          onClose={() => setAccounts([])}
          title={t("settings.otp.chooseYourSchoolAccount")}
        >
          <Stack gap="space4" mah={360} style={{ overflowY: "auto" }}>
            {accounts.map((account, index) => (
              <Button
                key={index}
                variant="light"
                onClick={() => choose(account)}
              >
                {[account.issuer, account.label].filter(Boolean).join(" · ") ||
                  t("settings.otp.accountNumber", { number: index + 1 })}
              </Button>
            ))}
          </Stack>
        </Modal>
      )}
    </Input.Wrapper>
  );
}
