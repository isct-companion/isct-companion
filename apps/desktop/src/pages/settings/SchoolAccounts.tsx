import { errorText } from "../../lib/error-text";
import { notify as appNotify } from "../../stores/notifications";
import {
  sessionDetails,
  retryWaitText,
  sessionText,
  signInReason,
  signInText,
} from "../../features/sync/sync-text";
import { Camera, Eye, EyeOff, ImageUp, Undo2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  ActionIcon,
  Button,
  FileButton,
  Group,
  Badge,
  Text,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { type BadgeColor, IconButton } from "../../components/ui";
import {
  SavedPasswordInput,
  SecretCopyButton,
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
import clsx from "clsx";
import forms from "../../components/forms.module.scss";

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

function MatrixEditor({
  value,
  masked,
  saved,
  onBeginEdit: beginEdit,
  onChange,
  notify,
  disabled,
  onScanState,
  onKeepSaved,
}: {
  disabled: boolean;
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
  notify: (message: string) => void;
}) {
  const inputs = useRef<Array<HTMLInputElement | null>>([]);
  const [recognizing, setRecognizing] = useState(false);
  const [cameraOpen, setCameraOpen] = useState(false);
  // A saved card stays one line until it is shown or changed.
  const [changing, setChanging] = useState(false);
  const open = !masked || changing;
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
      notify(
        fromTitechApp
          ? t("settings.credentialImport.matrixImportedFromTitechApp")
          : t("settings.schoolAccounts.matrixPastedVerifyItAgainst"),
      );
    } catch (error) {
      appNotify.error(error);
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
        notify(t("matrixCamera.noReadableLettersFoundCheck"));
        return;
      }
      onBeginEdit();
      onChange(result.map((cell) => cell.text));
      setConfidence(result.map((cell) => cell.level));
      notify(t("settings.schoolAccounts.scanCompleteVerifyAllLetters"));
    } catch (error) {
      appNotify.error(error);
    } finally {
      setRecognizing(false);
      onScanState(false);
    }
  };
  return (
    <div className={styles.matrixEditor}>
      <div className={styles.matrixTools}>
        <b>{t("settings.schoolAccounts.matrix")}</b>
        <span>{masked ? 70 : value.filter(Boolean).length}/70</span>
        {saved && (
          <div className={styles.matrixSaved}>
            <IconButton
              size="sm"
              label={t(saved.value === null ? "common.show" : "common.hide")}
              aria-pressed={saved.value !== null}
              disabled={saved.busy || recognizing || disabled || cameraOpen}
              onClick={() =>
                saved.value === null ? void saved.show() : saved.hide()
              }
            >
              {saved.value === null ? (
                <Eye size={16} strokeWidth={1.75} aria-hidden />
              ) : (
                <EyeOff size={16} strokeWidth={1.75} aria-hidden />
              )}
            </IconButton>
            <SecretCopyButton
              copied={saved.copied}
              disabled={saved.busy || recognizing || disabled || cameraOpen}
              onCopy={() => void saved.copy()}
            />
          </div>
        )}
        {/* Where the saved card's eye was, so starting a new one moves nothing. */}
        {onKeepSaved && (
          <Tooltip label={t("settings.schoolAccounts.keepSavedMatrix")}>
            <ActionIcon
              aria-label={t("settings.schoolAccounts.keepSavedMatrix")}
              disabled={recognizing || disabled || cameraOpen}
              onClick={onKeepSaved}
            >
              <Undo2 size={16} strokeWidth={1.75} aria-hidden />
            </ActionIcon>
          </Tooltip>
        )}
        {masked && (
          <Button
            variant="subtle"
            size="xs"
            aria-expanded={changing}
            disabled={recognizing || disabled || cameraOpen}
            onClick={() => setChanging(!changing)}
          >
            {t(changing ? "common.cancel" : "settings.credentialImport.change")}
          </Button>
        )}
        {open && (
          <div className={styles.matrixSources}>
            <Button
              variant="light"
              size="xs"
              leftSection={<Camera size={14} strokeWidth={1.75} aria-hidden />}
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
                  size="xs"
                  leftSection={
                    <ImageUp size={14} strokeWidth={1.75} aria-hidden />
                  }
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
          </div>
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
              notify(t("settings.schoolAccounts.scanCompleteVerifyAllLetters"));
            }}
          />
        )}
      </div>
      {/* The colours explain a scan; typed or pasted letters have none. */}
      {!masked && confidence.some((level) => level !== undefined) && (
        <div
          className={styles.matrixConfidenceLegend}
          aria-label={t("settings.schoolAccounts.recognitionConfidence")}
        >
          <span data-confidence="high">
            {t("settings.schoolAccounts.greenHigh")}
          </span>
          <span data-confidence="medium">
            {t("settings.schoolAccounts.yellowReview")}
          </span>
          <span data-confidence="low">
            {t("settings.schoolAccounts.redLowUnreadable")}
          </span>
          <span>{t("settings.schoolAccounts.uncoloredManualEntry")}</span>
        </div>
      )}
      {/* The saved Matrix keeps its 7×10 shape; typing over a cell replaces it. */}
      {open && (
        <div
          className={styles.matrixGrid}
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
                    classNames={{ input: styles.matrixCell }}
                    ref={(element) => {
                      inputs.current[index] = element;
                    }}
                    disabled={recognizing || disabled || cameraOpen}
                    aria-label={`${String.fromCharCode(65 + column)}${row + 1}`}
                    data-trace-sensitive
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
    </div>
  );
}

function Account({
  profile,
  title,
  summary,
  draft,
  setDraft,
  refresh,
  notify,
  showLoginPage,
}: {
  profile: SchoolAuthProfile;
  title: string;
  summary: SchoolCredentialStatus["science"];
  draft: Draft;
  setDraft: (draft: Draft) => void;
  refresh: () => Promise<void>;
  notify: (message: string) => void;
  showLoginPage: (
    site: SchoolSite,
    options?: { unsigned: true } | { otpUsername: string },
  ) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [retrying, setRetrying] = useState(false);
  // The update prompt and other automatic dialogs never cover the form while
  // the person signs in.
  useHoldAutomaticDialogs();
  // A save that could not run at all (the vault, the command); the session
  // snapshot says nothing about it.
  const [error, setError] = useState("");
  // The last Connect's outcome, until the next edit or Connect.
  const [outcome, setOutcome] = useState<SchoolConnectOutcome | null>(null);
  const edit = (next: Draft) => {
    setOutcome(null);
    setDraft(next);
  };
  const [matrixReplacing, setMatrixReplacing] = useState(false);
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
  const credentials = (): SchoolCredentials => ({
    username: draft.username,
    password: draft.password,
    otpSecret: draft.otpSecret,
    matrix: draft.matrix.join(""),
  });
  const validateMatrix = () => {
    const count = draft.matrix.filter(Boolean).length;
    if (
      profile === "tokyo-tech" &&
      ((count > 0 && count < MATRIX_SIZE) || (matrixReplacing && count === 0))
    ) {
      notify(t("settings.schoolAccounts.fillAll70MatrixCells"));
      return false;
    }
    return true;
  };
  const connect = async () => {
    if (!desktopBridge || scanning || !validateMatrix()) return;
    setBusy(true);
    setError("");
    setOutcome(null);
    try {
      const next = await desktopBridge.connectSchool(profile, credentials());
      // Only a connection saved the draft. Any other outcome keeps it, so
      // the person can correct it (or add the OTP setup) and connect again.
      if (next.kind === "connected") {
        setDraft({ ...emptyDraft(), username: draft.username.trim() });
        setMatrixReplacing(false);
        hideSaved();
      }
      // The card follows Core's session; the form says what this click did.
      setOutcome(next);
      await refresh();
    } catch (reason) {
      setError(errorText(reason));
      await refresh().catch(() => undefined);
    } finally {
      setBusy(false);
    }
  };
  const retry = async () => {
    if (!desktopBridge) return;
    setRetrying(true);
    try {
      await schoolSessions.retry(desktopBridge, profile);
    } catch (error) {
      appNotify.error(error);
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
    setBusy(true);
    try {
      await desktopBridge.deleteSchoolCredentials(profile);
      setError("");
      setOutcome(null);
      setDraft(emptyDraft());
      setMatrixReplacing(false);
      hideSaved();
      await refresh();
      notify(t("settings.schoolAccounts.accountForgotten", { account: title }));
    } catch (reason) {
      // Signing out did not finish: Core marks the account, and its row
      // says so and offers to forget again (every step is redone). Any
      // other failure shows here.
      if (!(errorCode(reason) === "sign-out-incomplete"))
        setError(errorText(reason));
      await refresh().catch(() => undefined);
    } finally {
      setBusy(false);
    }
  };
  return (
    <section
      className={styles.schoolAccount}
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
          <div
            className={styles.schoolConnection}
            data-state={session.state}
            data-maintenance={session.maintenance ? "" : undefined}
          >
            <span>{details.join(" ")}</span>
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
          </div>
        )}
      {recovery.includes("finish-sign-out") && (
        <div className={styles.schoolConnection} data-state="sign-out-pending">
          <span>{t("settings.schoolAccounts.signOutUnfinished")}</span>
          <Button
            variant="subtle"
            size="compact-xs"
            color="danger"
            disabled={busy || scanning}
            onClick={() => void forget(false)}
          >
            {t("settings.schoolAccounts.finishSignOut")}
          </Button>
        </div>
      )}
      {session?.state === "refused" && (
        <Text size="xs" c="muted" className={styles.schoolRetryHint}>
          {t("schoolSession.retry.otherDevice")}
        </Text>
      )}
      {error && (
        <Text c="danger" size="sm" role="alert">
          {error}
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
      <form
        className={styles.schoolAccountForm}
        onSubmit={(event) => {
          event.preventDefault();
          if (canConnect) void connect();
        }}
      >
        <div className={styles.credentialFields}>
          <TextInput
            label={t("settings.schoolAccounts.id")}
            value={draft.username}
            autoCapitalize="none"
            autoComplete="username"
            onChange={(event) =>
              edit({ ...draft, username: event.target.value })
            }
          />
          {/* A saved secret shows as fixed dots; typing replaces it, blank keeps it. */}
          <SavedPasswordInput
            label={t("settings.main.password")}
            saved={password}
            kept={summary.saved}
            value={draft.password}
            autoComplete="current-password"
            onEdit={(next) => edit({ ...draft, password: next })}
          />
          {profile === "science" && (
            <OtpSetupInput
              value={draft.otpSecret}
              saved={summary.hasOtp}
              otpOnly={!summary.saved}
              canShowCode={!session?.signOutPending}
              disabled={busy}
              onScanState={setScanning}
              openSetup={() => {
                edit({ ...draft, otpSecret: "" });
                showLoginPage("science-portal", {
                  otpUsername: draft.username,
                });
              }}
              onChange={(otpSecret) => edit({ ...draft, otpSecret })}
            />
          )}
        </div>
        {profile === "tokyo-tech" && (
          <MatrixEditor
            disabled={busy}
            onScanState={setScanning}
            value={matrixReplacing || !savedCells ? draft.matrix : savedCells}
            masked={summary.hasMatrix && !matrixReplacing && !savedCells}
            saved={summary.hasMatrix && !matrixReplacing ? matrix : undefined}
            onBeginEdit={() => {
              setMatrixReplacing(true);
              matrix.hide();
            }}
            onChange={(matrix) => edit({ ...draft, matrix })}
            notify={notify}
            onKeepSaved={
              summary.hasMatrix && matrixReplacing
                ? () => {
                    setMatrixReplacing(false);
                    edit({ ...draft, matrix: emptyDraft().matrix });
                  }
                : undefined
            }
          />
        )}
        <div className={clsx(forms.actions, styles.schoolAccountActions)}>
          {(summary.saved || summary.hasOtp) && !session?.signOutPending && (
            <Button
              variant="subtle"
              color="danger"
              disabled={busy || scanning}
              onClick={() => void forget()}
            >
              {t("settings.schoolAccounts.forget")}
            </Button>
          )}
          {offersConnect && (
            <Button type="submit" disabled={!canConnect} loading={busy}>
              {t("tools.campusWifi.connect")}
            </Button>
          )}
        </div>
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
    </section>
  );
}

export function SchoolAccounts({
  notify,
  showLoginPage,
  openSync,
}: {
  notify: (message: string) => void;
  showLoginPage: (
    site: SchoolSite,
    options?: { unsigned: true } | { otpUsername: string },
  ) => void;
  openSync: () => void;
}) {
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
  const [science, setScience] = useState(emptyDraft);
  const [tokyoTech, setTokyoTech] = useState(emptyDraft);
  const refresh = async () => {
    if (!desktopBridge) return;
    const next = await desktopBridge.schoolCredentialStatus();
    setStatus(next);
    setScience((current) => ({
      ...current,
      username: current.username || next.science.username,
    }));
    setTokyoTech((current) => ({
      ...current,
      username: current.username || next.tokyoTech.username,
    }));
  };
  useEffect(() => {
    const read = () => void refresh().catch((error) => appNotify.error(error));
    read();
    return schoolSessions.subscribe(read);
  }, []);
  const saved = Boolean(status?.science.saved || status?.tokyoTech.saved);
  if (!desktopBridge)
    return (
      <p className={styles.settingsNote}>
        {t("settings.schoolAccounts.schoolSignInNeedsThe")}
      </p>
    );
  return (
    <div className={styles.schoolAccounts}>
      {/* Before the fields, so nobody types what sync would have brought. */}
      {status && !saved && <SyncPrompt onClick={openSync} />}
      <Account
        profile="science"
        title={t("web.site.sciencePortal")}
        summary={(status ?? emptyStatus).science}
        draft={science}
        setDraft={setScience}
        refresh={refresh}
        notify={notify}
        showLoginPage={showLoginPage}
      />
      <Account
        profile="tokyo-tech"
        title={t("webRouter.tokyoTechPortal")}
        summary={(status ?? emptyStatus).tokyoTech}
        draft={tokyoTech}
        setDraft={setTokyoTech}
        refresh={refresh}
        notify={notify}
        showLoginPage={showLoginPage}
      />
      {saved && unsynced && <SyncPrompt saved onClick={openSync} />}
    </div>
  );
}
