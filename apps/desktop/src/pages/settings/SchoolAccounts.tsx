import { requestSchoolWeb } from "../../platform/school-web-request";
import { paths } from "../../lib/paths";
import { usePageNavigate } from "../../features/navigation";
import { notify } from "../../stores/notifications";
import { errorText } from "../../lib/error-text";
import {
  sessionDetails,
  retryWaitText,
  sessionText,
  signInReason,
  signInText,
} from "../../features/sync/sync-text";
import { Camera, ImageUp, Undo2 } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  Badge,
  Box,
  Button,
  ColorSwatch,
  FileButton,
  Group,
  Input,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { useForm } from "@mantine/form";
import { focusFirstError } from "../../hooks/use-submission-guard";
import { type BadgeColor, FormActions, IconButton } from "../../components/ui";
import {
  SavedPasswordInput,
  SavedSecretButtons,
  useSavedSecret,
} from "../../features/school-account/saved-secret";
import { OtpSetupInput } from "../../features/school-account/OtpSetupInput";
import { MatrixCamera } from "../../features/school-account/MatrixCamera";
import { useHoldAutomaticDialogs } from "../../components/ui/modal-state";
import { confirmAction } from "../../components/confirm";
import i18n, { t, type MessageKey } from "../../i18n";

import { SyncPrompt } from "../../features/guide/guide";
import { nativeOs } from "../../api/desktop-bridge";
import { desktopBridge } from "../../api/native";
import { errorCode } from "../../api/native-error";
import {
  MATRIX_COLUMNS,
  MATRIX_ROWS,
  MATRIX_SIZE,
  normalizeMatrixText,
  parseMatrixText,
  recognizeMatrixImage,
} from "../../platform/matrix-ocr";
import type {
  MatrixConfidence,
  SchoolAuthProfile,
  SchoolConnectOutcome,
  SchoolCredentialStatus,
  SchoolCredentials,
  SchoolSessionState,
  SchoolSite,
} from "../../generated/persistence";

import { schoolSessions, useSchoolSession } from "../../api/school-session";
import styles from "./settings.module.scss";

const emptyStatus: SchoolCredentialStatus = {
  science: {
    availability: "not-configured",
    saved: false,
    username: "",
    hasOtp: false,
    hasMatrix: false,
  },
  tokyoTech: {
    availability: "not-configured",
    saved: false,
    username: "",
    hasOtp: false,
    hasMatrix: false,
  },
};

type Draft = {
  username: string;
  password: string;
  otpSecret: string;
  matrix: string[];
};

const CONFIDENCE_NOTE = {
  high: "settings.schoolAccounts.confidenceHigh",
  medium: "settings.schoolAccounts.confidenceMedium",
  low: "settings.schoolAccounts.confidenceLow",
} satisfies Record<MatrixConfidence, MessageKey>;

/** What the colours of a scanned grid mean. */
const CONFIDENCE_LEGEND: { color: string; label: MessageKey }[] = [
  { color: "var(--ok)", label: "settings.schoolAccounts.greenHigh" },
  { color: "var(--warn)", label: "settings.schoolAccounts.yellowReview" },
  { color: "var(--danger)", label: "settings.schoolAccounts.redLowUnreadable" },
];

const SESSION_TONE: Record<SchoolSessionState, BadgeColor> = {
  "not-configured": "muted",
  normal: "ok",
  "signing-in": "accent",
  refused: "danger",
  "needs-web": "warn",
  unavailable: "warn",
};

const portal: Record<SchoolAuthProfile, SchoolSite> = {
  science: "science-portal",
  "tokyo-tech": "tokyo-portal",
};

const OUTCOME_COLOR: Record<SchoolConnectOutcome["kind"], BadgeColor> = {
  connected: "ok",
  refused: "danger",
  "needs-web": "warn",
  unreachable: "warn",
  "not-saved": "danger",
  stopped: "muted",
};

/** What the form says about its last Connect. Only `connected` saved the
 * entered credentials; every other outcome says they were not saved. */
function connectOutcomeText(outcome: SchoolConnectOutcome) {
  const reason = signInReason(outcome.presentation, i18n.language);
  const state = signInText(outcome.presentation, i18n.language);
  return outcome.kind === "refused" || outcome.kind === "needs-web"
    ? [reason ?? state, t("schoolSession.connect.notSaved")].join(" ")
    : [state, reason].filter(Boolean).join(" · ");
}

const emptyDraft = (): Draft => ({
  username: "",
  password: "",
  otpSecret: "",
  matrix: Array.from({ length: MATRIX_SIZE }, () => ""),
});

/** Of the letter grid, whose cells stay near square. */
const GRID_WIDTH = 520;

function MatrixEditor({
  value,
  masked,
  saved,
  onBeginEdit: beginEdit,
  onChange,
  disabled,
  onScanState,
  onKeepSaved,
  error,
}: {
  disabled: boolean;
  error?: ReactNode;
  /** While a saved Matrix is being replaced: drops the new grid and keeps
   * the saved one. */
  onKeepSaved?: () => void;
  onScanState: (scanning: boolean) => void;
  value: string[];
  masked: boolean;
  /** The saved Matrix, while the grid stands for it rather than a new one. */
  saved?: ReturnType<typeof useSavedSecret>;
  onBeginEdit: () => void;
  onChange: (value: string[]) => void;
}) {
  const inputs = useRef<Array<HTMLInputElement | null>>([]);
  const [recognizing, setRecognizing] = useState(false);
  const [cameraOpen, setCameraOpen] = useState(false);
  // A saved card stays one line until it is shown or changed.
  const [changing, setChanging] = useState(false);
  const open = !masked || changing;
  const firstBlank = value.findIndex((letter) => !letter);
  const onBeginEdit = () => {
    setChanging(false);
    beginEdit();
  };
  const scanState = useRef(onScanState);
  scanState.current = onScanState;
  useEffect(() => {
    scanState.current(cameraOpen || recognizing);
    return () => scanState.current(false);
  }, [cameraOpen, recognizing]);
  const [scanProgress, setScanProgress] = useState(0);
  const [confidence, setConfidence] = useState<
    Array<MatrixConfidence | undefined>
  >([]);
  useEffect(() => {
    if (masked || value.every((cell) => !cell)) setConfidence([]);
  }, [masked, value]);
  const markManual = (indexes: number[]) =>
    setConfidence((current) => {
      const next = [...current];
      indexes.forEach((index) => {
        next[index] = undefined;
      });
      return next;
    });
  const write = (start: number, raw: string) => {
    onBeginEdit();
    const letters = normalizeMatrixText(raw);
    if (!letters) return;
    const next = [...value];
    [...letters].forEach((letter, offset) => {
      if (start + offset < MATRIX_SIZE) next[start + offset] = letter;
    });
    markManual([...letters].map((_, offset) => start + offset));
    onChange(next);
    inputs.current[Math.min(MATRIX_SIZE - 1, start + letters.length)]?.focus();
  };
  const load = async (text: string) => {
    try {
      const { cells, fromTitechApp } = await parseMatrixText(text);
      onBeginEdit();
      onChange(cells);
      setConfidence([]);
      notify.info(
        fromTitechApp
          ? t("settings.credentialImport.matrixImportedFromTitechApp")
          : t("settings.schoolAccounts.matrixPastedVerifyItAgainst"),
      );
    } catch (error) {
      notify.error(error);
    }
  };
  const recognize = async (file?: File) => {
    if (!file || recognizing || disabled) return;
    setRecognizing(true);
    onScanState(true);
    setScanProgress(0);
    try {
      const result = await recognizeMatrixImage(file, setScanProgress);
      if (result.every((cell) => !cell.text)) {
        notify.info(t("matrixCamera.noReadableLettersFoundCheck"));
        return;
      }
      onBeginEdit();
      onChange(result.map((cell) => cell.text));
      setConfidence(result.map((cell) => cell.level));
      notify.info(t("settings.schoolAccounts.scanCompleteVerifyAllLetters"));
    } catch (error) {
      notify.error(error);
    } finally {
      setRecognizing(false);
      onScanState(false);
    }
  };
  return (
    <Stack gap="space3">
      {/* As wide as the grid under it: what the saved card offers beside its
          name, the ways to enter it again at the end. */}
      <Group gap="space5" maw={GRID_WIDTH} mih={30}>
        <Text size="sm" fw={600}>
          {t("settings.schoolAccounts.matrix")}
        </Text>
        <Text size="xs" c="muted">
          {masked ? 70 : value.filter(Boolean).length}/70
        </Text>
        {saved && (
          <SavedSecretButtons
            saved={saved}
            show={t("common.show")}
            hide={t("common.hide")}
            disabled={recognizing || disabled || cameraOpen}
          />
        )}
        {/* Where the saved card's eye was, so starting a new one moves nothing. */}
        {onKeepSaved && (
          <IconButton
            label={t("settings.schoolAccounts.keepSavedMatrix")}
            disabled={recognizing || disabled || cameraOpen}
            onClick={onKeepSaved}
          >
            <Undo2 size={16} aria-hidden />
          </IconButton>
        )}
        {masked && (
          <Button
            variant="subtle"
            color={changing ? "muted" : undefined}
            aria-expanded={changing}
            disabled={recognizing || disabled || cameraOpen}
            onClick={() => setChanging(!changing)}
          >
            {t(changing ? "common.cancel" : "settings.credentialImport.change")}
          </Button>
        )}
        {open && (
          <Group gap="space2" wrap="nowrap" ml="auto">
            <Button
              variant="light"
              leftSection={<Camera size={14} aria-hidden />}
              disabled={recognizing || disabled || cameraOpen}
              onClick={() => {
                setCameraOpen(true);
                onScanState(true);
              }}
            >
              {t("settings.schoolAccounts.scanWithCamera")}
            </Button>
            <FileButton
              disabled={recognizing || disabled || cameraOpen}
              onChange={(file) => void recognize(file ?? undefined)}
              accept="image/png,image/jpeg,image/webp,.heic,.heif"
            >
              {(props) => (
                // The label itself shows the progress, so it stays readable
                // instead of giving way to the Button's pending spinner.
                <Button
                  {...props}
                  variant="light"
                  leftSection={<ImageUp size={14} aria-hidden />}
                  aria-busy={recognizing || undefined}
                  disabled={disabled || recognizing}
                >
                  {recognizing
                    ? t("settings.schoolAccounts.readingCount70", {
                        count: scanProgress,
                      })
                    : t("settings.schoolAccounts.scanImage")}
                </Button>
              )}
            </FileButton>
          </Group>
        )}
        {cameraOpen && (
          <MatrixCamera
            onClose={() => {
              setCameraOpen(false);
              onScanState(false);
            }}
            onComplete={(cells) => {
              onBeginEdit();
              onChange(cells.map((cell) => cell.text));
              setConfidence(cells.map((cell) => cell.level));
              setCameraOpen(false);
              onScanState(false);
              notify.info(
                t("settings.schoolAccounts.scanCompleteVerifyAllLetters"),
              );
            }}
          />
        )}
      </Group>
      {/* The colours explain a scan; typed or pasted letters have none. */}
      {!masked && confidence.some((level) => level !== undefined) && (
        <Group
          gap="space6"
          aria-label={t("settings.schoolAccounts.recognitionConfidence")}
        >
          {CONFIDENCE_LEGEND.map(({ color, label }) => (
            <Group key={label} gap="space2">
              <ColorSwatch size={7} color={color} withShadow={false} />
              <Text size="xs" c="muted">
                {t(label)}
              </Text>
            </Group>
          ))}
          <Text size="xs" c="muted">
            {t("settings.schoolAccounts.uncoloredManualEntry")}
          </Text>
        </Group>
      )}
      {/* The saved Matrix keeps its 7×10 shape; typing over a cell replaces it. */}
      {open && (
        <div
          className={styles.matrixGrid}
          style={{ maxWidth: GRID_WIDTH }}
          aria-label={t("settings.schoolAccounts.tokyoTechMatrix")}
        >
          <span />
          {Array.from({ length: MATRIX_COLUMNS }, (_, column) => (
            <b key={column}>{String.fromCharCode(65 + column)}</b>
          ))}
          {Array.from({ length: MATRIX_ROWS }, (_, row) => (
            <div className={styles.matrixRow} key={row}>
              <b>{row + 1}</b>
              {Array.from({ length: MATRIX_COLUMNS }, (_, column) => {
                const index = row * MATRIX_COLUMNS + column;
                return (
                  <TextInput
                    key={column}
                    size="xs"
                    classNames={{ input: styles.matrixCell }}
                    ref={(element) => {
                      inputs.current[index] = element;
                    }}
                    disabled={recognizing || disabled || cameraOpen}
                    aria-label={`${String.fromCharCode(65 + column)}${row + 1}`}
                    data-trace-sensitive
                    // The form focuses the first cell left blank.
                    data-path={index === firstBlank ? "matrix" : undefined}
                    data-confidence={masked ? undefined : confidence[index]}
                    title={
                      masked
                        ? t("settings.schoolAccounts.savedHidden")
                        : confidence[index] === undefined
                          ? t("settings.schoolAccounts.manualEntry")
                          : t(CONFIDENCE_NOTE[confidence[index]])
                    }
                    value={masked ? "" : value[index]}
                    placeholder={masked ? "•" : ""}
                    autoCapitalize="characters"
                    autoComplete="off"
                    spellCheck={false}
                    inputMode="text"
                    maxLength={1}
                    onFocus={(event) => {
                      event.currentTarget.select();
                    }}
                    onChange={(event) => {
                      onBeginEdit();
                      const letter =
                        normalizeMatrixText(event.target.value).at(-1) ?? "";
                      const next = [...value];
                      next[index] = letter;
                      onChange(next);
                      markManual([index]);
                      if (letter) inputs.current[index + 1]?.focus();
                    }}
                    onPaste={(event) => {
                      event.preventDefault();
                      const text = event.clipboardData.getData("text");
                      // A complete Matrix always replaces the grid from A1;
                      // shorter snippets continue from the focused cell.
                      if (text.replace(/\s/g, "").length >= MATRIX_SIZE)
                        void load(text);
                      else write(index, text);
                    }}
                    onKeyDown={(event) => {
                      if (
                        event.key === "Backspace" &&
                        !value[index] &&
                        index > 0
                      ) {
                        event.preventDefault();
                        const next = [...value];
                        next[index - 1] = "";
                        onBeginEdit();
                        markManual([index - 1]);
                        onChange(next);
                        inputs.current[index - 1]?.focus();
                      } else if (event.key === "ArrowLeft" && index > 0) {
                        event.preventDefault();
                        inputs.current[index - 1]?.focus();
                      } else if (
                        event.key === "ArrowRight" &&
                        index + 1 < MATRIX_SIZE
                      ) {
                        event.preventDefault();
                        inputs.current[index + 1]?.focus();
                      } else if (event.key === "ArrowUp" && row > 0) {
                        event.preventDefault();
                        inputs.current[index - MATRIX_COLUMNS]?.focus();
                      } else if (
                        event.key === "ArrowDown" &&
                        row + 1 < MATRIX_ROWS
                      ) {
                        event.preventDefault();
                        inputs.current[index + MATRIX_COLUMNS]?.focus();
                      }
                    }}
                  />
                );
              })}
            </div>
          ))}
        </div>
      )}
      {error && <Input.Error role="alert">{error}</Input.Error>}
    </Stack>
  );
}

/** Shows a school site on the Web page; `unsigned` opens its start page
 * without signing in. */
function useShowLoginPage() {
  const navigate = usePageNavigate();
  return (
    site: SchoolSite,
    options?: { unsigned: true } | { otpUsername: string },
  ) => {
    requestSchoolWeb({
      site,
      entry:
        options &&
        ("otpUsername" in options
          ? { kind: "otpSetup", username: options.otpUsername }
          : { kind: "unsigned" }),
    });
    void navigate(paths.web());
  };
}

function Account({
  profile,
  title,
  summary,
  refresh,
}: {
  profile: SchoolAuthProfile;
  title: string;
  summary: SchoolCredentialStatus["science"];
  refresh: () => Promise<void>;
}) {
  const showLoginPage = useShowLoginPage();
  const [retrying, setRetrying] = useState(false);
  // The update prompt and other automatic dialogs never cover the form while
  // the person signs in.
  useHoldAutomaticDialogs();
  // The last Connect's outcome, until the next edit or Connect.
  const [outcome, setOutcome] = useState<SchoolConnectOutcome | null>(null);
  const [matrixReplacing, setMatrixReplacing] = useState(false);
  // Its `root` error is a save that could not run at all (the vault, the
  // command); the session snapshot says nothing about it. An edit leaves it.
  // The secrets are never its initial values, so emptying the form keeps none.
  const form = useForm<Draft, SchoolCredentials>({
    initialValues: emptyDraft(),
    clearInputErrorOnChange: false,
    validate: {
      matrix: (cells) => {
        const count = cells.filter(Boolean).length;
        return (
          profile === "tokyo-tech" &&
          ((count > 0 && count < MATRIX_SIZE) ||
            (matrixReplacing && count === 0)) &&
          t("settings.schoolAccounts.fillAll70MatrixCells")
        );
      },
    },
    transformValues: ({ matrix, ...values }) => ({
      ...values,
      matrix: matrix.join(""),
    }),
  });
  const { values: draft, submitting: busy, setValues } = form;
  const edit = (next: Partial<Draft>) => {
    setOutcome(null);
    if (next.matrix) form.clearFieldError("matrix");
    setValues(next);
  };
  // Each status read fills in the saved ID where the field is empty.
  useEffect(
    () =>
      setValues((current) => ({
        username: current.username || summary.username,
      })),
    [setValues, summary],
  );
  const password = useSavedSecret(
    profile === "science" ? "science-password" : "tokyo-tech-password",
  );
  const matrix = useSavedSecret("matrix");
  const hideSaved = () => {
    password.hide();
    matrix.hide();
  };
  // Signed in, Connect only has something to do once an entry changed.
  const changed =
    Boolean(draft.password || draft.otpSecret) ||
    draft.matrix.some(Boolean) ||
    draft.username.trim() !== (summary.username ?? "");
  const offersConnect = busy || !summary.saved || changed;
  const [scanning, setScanning] = useState(false);
  // Core's session read model; nothing while the first snapshot is out.
  const session = useSchoolSession(desktopBridge, profile);
  const canConnect =
    offersConnect && !busy && !scanning && !session?.signOutPending;
  const retryWait = session
    ? retryWaitText(session.presentation, i18n.language)
    : undefined;
  const details = session
    ? sessionDetails(profile, session, i18n.language)
    : [];
  const recovery = session?.presentation.recovery ?? [];
  const retryOffered = recovery.includes("retry");
  const openPageActions = (actions: readonly string[]) => (
    <>
      {actions.includes("set-up-otp-on-portal") && (
        <Button
          variant="subtle"
          size="compact-xs"
          onClick={() => showLoginPage("science-portal", { unsigned: true })}
        >
          {t("schoolSession.openPortal")}
        </Button>
      )}
      {actions.includes("open-school-page") && (
        <Button
          variant="subtle"
          size="compact-xs"
          onClick={() => showLoginPage(portal[profile])}
        >
          {t("settings.schoolAccounts.showPage")}
        </Button>
      )}
      {actions.includes("open-lms") && (
        <Button
          variant="subtle"
          size="compact-xs"
          onClick={() => showLoginPage("science-lms")}
        >
          {t("settings.schoolAccounts.showPage")}
        </Button>
      )}
    </>
  );
  const savedCells = matrix.value ? [...matrix.value.replace(/\s/g, "")] : null;
  const connect = async (credentials: SchoolCredentials) => {
    if (!desktopBridge || !canConnect) return;
    setOutcome(null);
    try {
      const next = await desktopBridge.connectSchool(profile, credentials);
      // Only a connection saved the draft. Any other outcome keeps it, so
      // the person can correct it (or add the OTP setup) and connect again.
      if (next.kind === "connected") {
        setValues({
          ...emptyDraft(),
          username: credentials.username.trim(),
        });
        setMatrixReplacing(false);
        hideSaved();
      }
      // The card follows Core's session; the form says what this click did.
      setOutcome(next);
      await refresh();
    } catch (reason) {
      form.setFieldError("root", errorText(reason));
      await refresh().catch(() => undefined);
    }
  };
  const retry = async () => {
    if (!desktopBridge) return;
    setRetrying(true);
    try {
      await schoolSessions.retry(desktopBridge, profile);
    } catch (error) {
      notify.error(error);
    } finally {
      setRetrying(false);
    }
  };
  // Finishing an unfinished sign-out asks nothing: the person already
  // chose to sign out.
  const forget = async (confirm = true) => {
    if (
      !desktopBridge ||
      (confirm &&
        !(await confirmAction(
          t("settings.schoolAccounts.forgetSavedTitleCredentialsOn", { title }),
          t("settings.schoolAccounts.forget"),
        )))
    )
      return;
    form.setSubmitting(true);
    try {
      await desktopBridge.deleteSchoolCredentials(profile);
      setOutcome(null);
      // Not `form.reset`, which would also end the busy state too early.
      setValues(emptyDraft());
      form.clearFieldError("root");
      setMatrixReplacing(false);
      hideSaved();
      await refresh();
      notify.info(
        t("settings.schoolAccounts.accountForgotten", { account: title }),
      );
    } catch (reason) {
      // Signing out did not finish: Core marks the account, and its row
      // says so and offers to forget again (every step is redone). Any
      // other failure shows here.
      if (!(errorCode(reason) === "sign-out-incomplete"))
        form.setFieldError("root", errorText(reason));
      await refresh().catch(() => undefined);
    } finally {
      form.setSubmitting(false);
    }
  };
  return (
    <Box
      component="section"
      className={styles.schoolAccount}
      pt="space6"
      pb="space8"
      data-setting={profile === "science" ? "science" : "tokyo-tech"}
    >
      <Group component="header" justify="space-between" wrap="nowrap">
        <Text fw={700}>{title}</Text>
        {session && (
          <Badge
            color={
              session.signOutPending ? "warn" : SESSION_TONE[session.state]
            }
            title={session.problem?.message}
          >
            {sessionText(session, i18n.language)}
          </Badge>
        )}
      </Group>
      {session &&
        (details.length > 0 ||
          recovery.some((action) => action !== "finish-sign-out")) && (
          <Group gap="space3" mt="space4">
            <Text
              size="xs"
              flex={1}
              c={
                session.state === "refused"
                  ? "danger"
                  : session.maintenance ||
                      SESSION_TONE[session.state] === "warn"
                    ? "warn"
                    : "muted"
              }
            >
              {details.join(" ")}
            </Text>
            {openPageActions(recovery)}
            {retryOffered && !session.signOutPending && (
              <Button
                variant="subtle"
                size="compact-xs"
                disabled={busy || retrying || Boolean(retryWait)}
                loading={retrying}
                onClick={() => void retry()}
              >
                {retryWait ?? t("common.retry")}
              </Button>
            )}
          </Group>
        )}
      {recovery.includes("finish-sign-out") && (
        <Group gap="space3" mt="space4">
          <Text size="xs" c="warn" flex={1}>
            {t("settings.schoolAccounts.signOutUnfinished")}
          </Text>
          <Button
            variant="subtle"
            size="compact-xs"
            color="danger"
            disabled={busy || scanning}
            onClick={() => void forget(false)}
          >
            {t("settings.schoolAccounts.finishSignOut")}
          </Button>
        </Group>
      )}
      {/* Under Retry: why a refused account may only need it once. */}
      {session?.state === "refused" && (
        <Text size="xs" c="muted" ta="end" mt="space1">
          {t("schoolSession.retry.otherDevice")}
        </Text>
      )}
      {form.errors.root && (
        <Text c="danger" size="sm" role="alert">
          {form.errors.root}
        </Text>
      )}
      {summary.availability === "missing" && (
        <Text c="danger" size="sm">
          {t("settings.schoolAccounts.savedCredentialsAreMissingFrom")}
        </Text>
      )}
      {summary.availability === "access-denied" && (
        <Text c="warn" size="sm">
          {t("settings.schoolAccounts.theSystemCredentialVaultIs")}
        </Text>
      )}
      {/* A form, so Enter in any field connects. */}
      <form onSubmit={form.onSubmit(connect, focusFirstError)}>
        <Stack mt="space6">
          <SimpleGrid cols={2} spacing="space5">
            <TextInput
              label={t("settings.schoolAccounts.id")}
              value={draft.username}
              autoCapitalize="none"
              autoComplete="username"
              onChange={(event) => edit({ username: event.target.value })}
            />
            {/* A saved secret shows as fixed dots; typing replaces it, blank keeps it. */}
            <SavedPasswordInput
              label={t("settings.main.password")}
              saved={password}
              kept={summary.saved}
              value={draft.password}
              autoComplete="current-password"
              onEdit={(password) => edit({ password })}
            />
          </SimpleGrid>
          {profile === "science" && (
            <OtpSetupInput
              value={draft.otpSecret}
              saved={summary.hasOtp}
              otpOnly={!summary.saved}
              canShowCode={!session?.signOutPending}
              disabled={busy}
              onScanState={setScanning}
              openSetup={() => {
                edit({ otpSecret: "" });
                showLoginPage("science-portal", {
                  otpUsername: draft.username,
                });
              }}
              onChange={(otpSecret) => edit({ otpSecret })}
            />
          )}
          {profile === "tokyo-tech" && (
            <MatrixEditor
              disabled={busy}
              onScanState={setScanning}
              value={matrixReplacing || !savedCells ? draft.matrix : savedCells}
              error={form.errors.matrix}
              masked={summary.hasMatrix && !matrixReplacing && !savedCells}
              saved={summary.hasMatrix && !matrixReplacing ? matrix : undefined}
              onBeginEdit={() => {
                setMatrixReplacing(true);
                matrix.hide();
              }}
              onChange={(matrix) => edit({ matrix })}
              onKeepSaved={
                summary.hasMatrix && matrixReplacing
                  ? () => {
                      setMatrixReplacing(false);
                      edit({ matrix: emptyDraft().matrix });
                    }
                  : undefined
              }
            />
          )}
          <FormActions
            start={
              (summary.saved || summary.hasOtp) &&
              !session?.signOutPending && (
                <Button
                  variant="subtle"
                  color="danger"
                  ml="-space6"
                  disabled={busy || scanning}
                  onClick={() => void forget()}
                >
                  {t("settings.schoolAccounts.forget")}
                </Button>
              )
            }
            submit={offersConnect && t("tools.campusWifi.connect")}
            submitProps={{ disabled: !canConnect, loading: busy }}
          />
        </Stack>
      </form>
      {outcome && (
        <div>
          <Text size="sm" c={OUTCOME_COLOR[outcome.kind]} role="status">
            {connectOutcomeText(outcome)}
          </Text>
          {!outcome.presentation.recovery.every((action) =>
            recovery.includes(action),
          ) && openPageActions(outcome.presentation.recovery)}
        </div>
      )}
    </Box>
  );
}

export function SchoolAccounts({ openSync }: { openSync: () => void }) {
  const [status, setStatus] = useState<typeof emptyStatus>();
  // Whether saved logins still have no way to another device. iCloud
  // Keychain takes them from a Mac on its own.
  const [unsynced, setUnsynced] = useState(false);
  useEffect(() => {
    if (nativeOs() !== "windows") return;
    let disposed = false;
    // Without Drive there is no state to read, and no way either.
    void desktopBridge
      ?.cloudCredentialSyncState()
      .catch(() => null)
      .then((state) => {
        if (!disposed) setUnsynced(state !== "on");
      });
    return () => {
      disposed = true;
    };
  }, []);
  const refresh = async () => {
    if (desktopBridge) setStatus(await desktopBridge.schoolCredentialStatus());
  };
  useEffect(() => {
    const read = () => void refresh().catch((error) => notify.error(error));
    read();
    return schoolSessions.subscribe(read);
  }, []);
  const saved = Boolean(status?.science.saved || status?.tokyoTech.saved);
  if (!desktopBridge)
    return (
      <Text size="sm" c="muted">
        {t("settings.schoolAccounts.schoolSignInNeedsThe")}
      </Text>
    );
  return (
    <Stack gap="space8">
      {/* Before the fields, so nobody types what sync would have brought. */}
      {status && !saved && <SyncPrompt onClick={openSync} />}
      <Account
        profile="science"
        title={t("web.site.sciencePortal")}
        summary={(status ?? emptyStatus).science}
        refresh={refresh}
      />
      <Account
        profile="tokyo-tech"
        title={t("webRouter.tokyoTechPortal")}
        summary={(status ?? emptyStatus).tokyoTech}
        refresh={refresh}
      />
      {saved && unsynced && <SyncPrompt saved onClick={openSync} />}
    </Stack>
  );
}
