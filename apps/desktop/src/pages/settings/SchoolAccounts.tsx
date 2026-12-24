import { errorText } from "../../lib/error-text";
import { notify as appNotify } from "../../components/notifications/notify";
import {
  sessionDetails,
  retryWaitText,
  sessionText,
  signInReason,
  signInText,
} from "../../lib/sync-text";
import { Camera, ImageUp, Undo2 } from "lucide-react";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import {
  Badge,
  Button,
  FileButton,
  Group,
  Paper,
  RevealButton,
  Text,
  TextInput,
  Tooltip,
} from "../../components/ui";
import {
  SavedPasswordInput,
  SecretCopyButton,
  useSavedSecret,
} from "../../components/saved-secret";
import { OtpSetupInput } from "../../components/OtpSetupInput";
import { MatrixCamera } from "../../components/MatrixCamera";
import { UiInput } from "../../components/ui";
import { useHoldAutomaticDialogs } from "../../components/ui/modal-state";
import { confirmAction } from "../../components/confirm";
import i18n, { t, type MessageKey } from "../../i18n";

import { SyncPrompt } from "../../components/guide";
import { nativeOs } from "../../platform/desktop-bridge";
import { desktopBridge } from "../../platform/native";
import { errorCode } from "../../platform/native-error";
import {
  MATRIX_COLUMNS,
  MATRIX_ROWS,
  MATRIX_SIZE,
  normalizeMatrixText,
  parseMatrixText,
  recognizeMatrixImage,
} from "../../lib/matrix-ocr";
import { reportAccountSetup } from "../../platform/account-setup";
import type {
  MatrixConfidence,
  MatrixEntry,
  OtpEntry,
  SchoolAuthProfile,
  SchoolConnectOutcome,
  SchoolCredentialStatus,
  SchoolCredentials,
  SchoolSessionState,
  SchoolSite,
  SetupProgress,
  SetupStep,
} from "../../generated/persistence";

import {
  schoolSessions,
  useSchoolSession,
} from "../../platform/school-session";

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

const SESSION_BADGE: Record<SchoolSessionState, string> = {
  "not-configured": "gray",
  normal: "green",
  "signing-in": "campus",
  refused: "red",
  "needs-web": "yellow",
  unavailable: "orange",
};

const portal: Record<SchoolAuthProfile, SchoolSite> = {
  science: "science-portal",
  "tokyo-tech": "tokyo-portal",
};

const OUTCOME_COLOR: Record<SchoolConnectOutcome["kind"], string> = {
  connected: "green",
  refused: "red",
  "needs-web": "yellow",
  unreachable: "orange",
  "not-saved": "red",
  stopped: "dimmed",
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
  onBeginEdit,
  onChange,
  notify,
  disabled,
  onScanState,
  onEntry,
  scan,
  onKeepSaved,
}: {
  disabled: boolean;
  onEntry: (entry: MatrixEntry) => void;
  /** Opens the camera once, then calls it. */
  scan?: () => void;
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
  const scanState = useRef(onScanState);
  scanState.current = onScanState;
  useEffect(() => {
    scanState.current(cameraOpen || recognizing);
    return () => scanState.current(false);
  }, [cameraOpen, recognizing]);
  const openScan = useEffectEvent(() => {
    scan?.();
    setCameraOpen(true);
    onScanState(true);
  });
  // It waits while a Connect or an image read runs.
  const scanAsked = Boolean(scan) && !disabled && !recognizing;
  useEffect(() => {
    if (scanAsked) openScan();
  }, [scanAsked]);
  const resetScanInput = useRef<(() => void) | null>(null);
  const [camera, setCamera] = useState({ cells: 0, processing: false });
  const [scanProgress, setScanProgress] = useState(0);
  const [confidence, setConfidence] = useState<
    Array<MatrixConfidence | undefined>
  >([]);
  useEffect(() => {
    if (masked || value.every((cell) => !cell)) setConfidence([]);
  }, [masked, value]);
  const entry: MatrixEntry = cameraOpen
    ? {
        stage: camera.processing ? "processing" : "scanning",
        cells: camera.cells,
        unsure: [],
      }
    : recognizing
      ? { stage: "processing", cells: scanProgress, unsure: [] }
      : {
          stage: "idle",
          cells: saved || masked ? 0 : value.filter(Boolean).length,
          unsure: confidence.flatMap((level, index) =>
            level && level !== "high" ? [index] : [],
          ),
        };
  const entryKey = JSON.stringify(entry);
  const tellEntry = useEffectEvent(() => onEntry(entry));
  useEffect(() => tellEntry(), [entryKey]);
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
      resetScanInput.current?.();
      setRecognizing(false);
      onScanState(false);
    }
  };
  return (
    <div className="matrixEditor">
      <div className="matrixTools">
        <b>{t("settings.schoolAccounts.matrix")}</b>
        <span>{masked ? 70 : value.filter(Boolean).length}/70</span>
        {saved && (
          <div className="matrixSaved">
            <RevealButton
              shown={saved.value !== null}
              label={t(saved.value === null ? "common.show" : "common.hide")}
              disabled={saved.busy || recognizing || disabled || cameraOpen}
              onToggle={() =>
                saved.value === null ? void saved.show() : saved.hide()
              }
            />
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
            <Button
              variant="subtle"
              color="gray"
              className="uiInputAction"
              aria-label={t("settings.schoolAccounts.keepSavedMatrix")}
              disabled={recognizing || disabled || cameraOpen}
              onClick={onKeepSaved}
            >
              <Undo2 size={16} strokeWidth={1.75} aria-hidden />
            </Button>
          </Tooltip>
        )}
        <div className="matrixSources">
          <Button
            variant="default"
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
            resetRef={resetScanInput}
            disabled={recognizing || disabled || cameraOpen}
            onChange={(file) => void recognize(file ?? undefined)}
            accept="image/png,image/jpeg,image/webp,.heic,.heif"
          >
            {(props) => (
              // The label itself shows the progress, so it stays readable
              // instead of giving way to the Button's pending spinner.
              <Button
                {...props}
                variant="default"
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
        {cameraOpen && (
          <MatrixCamera
            onProgress={setCamera}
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
          className="matrixConfidenceLegend"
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
      <div
        className="matrixGrid"
        aria-label={t("settings.schoolAccounts.tokyoTechMatrix")}
      >
        <span />
        {Array.from({ length: MATRIX_COLUMNS }, (_, column) => (
          <b key={column}>{String.fromCharCode(65 + column)}</b>
        ))}
        {Array.from({ length: MATRIX_ROWS }, (_, row) => (
          <div className="matrixRow" key={row}>
            <b>{row + 1}</b>
            {Array.from({ length: MATRIX_COLUMNS }, (_, column) => {
              const index = row * MATRIX_COLUMNS + column;
              return (
                <UiInput
                  key={column}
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
  step,
  onStep,
}: {
  /** The step an agent asked for, of this account; `onStep` once it opened. */
  step?: AccountStep;
  onStep: () => void;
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
  const [scanning, setScanning] = useState(false);
  const [otp, setOtp] = useState<OtpEntry>("empty");
  const [matrixEntry, setMatrixEntry] = useState<MatrixEntry>({
    stage: "idle",
    cells: 0,
    unsure: [],
  });
  const progress: SetupProgress = {
    username: Boolean(draft.username.trim()),
    password: Boolean(draft.password),
    otp,
    matrix: matrixEntry,
  };
  const progressKey = JSON.stringify(progress);
  const tellProgress = useEffectEvent(() =>
    reportAccountSetup(profile, progress),
  );
  useEffect(() => tellProgress(), [progressKey]);
  const openOtpSetup = () => {
    edit({ ...draft, otpSecret: "" });
    showLoginPage("science-portal", { otpUsername: draft.username });
  };
  // The form is on screen already; the other steps open inside its fields.
  const openable = busy || scanning ? undefined : step;
  const openStep = useEffectEvent(() => {
    if (openable === "otp-reset") openOtpSetup();
    if (
      openable === "otp-reset" ||
      openable === "science-account" ||
      openable === "tokyo-tech-account"
    )
      onStep();
  });
  useEffect(() => openStep(), [openable]);
  // Core's session read model; nothing while the first snapshot is out.
  const session = useSchoolSession(desktopBridge, profile);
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
    <Paper
      component="section"
      className="schoolAccount"
      data-setting={profile === "science" ? "science" : "tokyo-tech"}
      p="card"
      withBorder
    >
      <Group component="header" justify="space-between" wrap="nowrap">
        <Text fw={700}>{title}</Text>
        {session && (
          <Badge
            color={
              session.signOutPending ? "orange" : SESSION_BADGE[session.state]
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
            className="schoolConnection"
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
        <div className="schoolConnection" data-state="sign-out-pending">
          <span>{t("settings.schoolAccounts.signOutUnfinished")}</span>
          <Button
            variant="subtle"
            size="compact-xs"
            color="red"
            disabled={busy || scanning}
            onClick={() => void forget(false)}
          >
            {t("settings.schoolAccounts.finishSignOut")}
          </Button>
        </div>
      )}
      {session?.state === "refused" && (
        <Text size="xs" c="dimmed" className="schoolRetryHint">
          {t("schoolSession.retry.otherDevice")}
        </Text>
      )}
      {error && (
        <Text c="red" size="sm" role="alert">
          {error}
        </Text>
      )}
      {summary.availability === "missing" && (
        <Text c="red" size="sm">
          {t("settings.schoolAccounts.savedCredentialsAreMissingFrom")}
        </Text>
      )}
      {summary.availability === "access-denied" && (
        <Text c="orange" size="sm">
          {t("settings.schoolAccounts.theSystemCredentialVaultIs")}
        </Text>
      )}
      {/* A form, so Enter in any field connects. */}
      <form
        className="schoolAccountForm"
        onSubmit={(event) => {
          event.preventDefault();
          if (!busy && !scanning && !session?.signOutPending) void connect();
        }}
      >
        <div className="credentialFields">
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
              openSetup={openOtpSetup}
              step={
                step === "otp-scan" || step === "otp-import" ? step : undefined
              }
              onStep={onStep}
              onEntry={setOtp}
              onChange={(otpSecret) => edit({ ...draft, otpSecret })}
            />
          )}
        </div>
        {profile === "tokyo-tech" && (
          <MatrixEditor
            disabled={busy}
            onScanState={setScanning}
            onEntry={setMatrixEntry}
            scan={step === "matrix-scan" ? onStep : undefined}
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
        <div className="actions schoolAccountActions">
          {(summary.saved || summary.hasOtp) && !session?.signOutPending && (
            <Button
              variant="subtle"
              color="red"
              disabled={busy || scanning}
              onClick={() => void forget()}
            >
              {t("settings.schoolAccounts.forget")}
            </Button>
          )}
          <Button
            type="submit"
            disabled={
              busy ||
              scanning ||
              session?.signOutPending ||
              (summary.saved && !changed)
            }
            loading={busy}
          >
            {t("tools.campusWifi.connect")}
          </Button>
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
    </Paper>
  );
}

/** A step of the form, or replacing the school's OTP setup from it. */
export type AccountStep = SetupStep | "otp-reset";

export type AccountSetup = {
  /** The step an agent asked for, until the form opened it. */
  step: AccountStep | undefined;
  taken: () => void;
};

const STEP_ACCOUNT: Record<AccountStep, SchoolAuthProfile> = {
  "science-account": "science",
  "otp-scan": "science",
  "otp-import": "science",
  "otp-reset": "science",
  "tokyo-tech-account": "tokyo-tech",
  "matrix-scan": "tokyo-tech",
};

export function SchoolAccounts({
  notify,
  showLoginPage,
  openSync,
  setup,
  show,
}: {
  setup: AccountSetup;
  /** Scrolls to an account's card. */
  show: (id: SchoolAuthProfile) => void;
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const saved = Boolean(status?.science.saved || status?.tokyoTech.saved);
  // A step waits for the saved usernames, which the OTP setup starts with.
  const step = status ? setup.step : undefined;
  const showStep = useEffectEvent(() => {
    if (step) show(STEP_ACCOUNT[step]);
  });
  useEffect(() => showStep(), [step]);
  const stepOf = (profile: SchoolAuthProfile) =>
    step && STEP_ACCOUNT[step] === profile ? step : undefined;
  if (!desktopBridge)
    return (
      <p className="settingsNote">
        {t("settings.schoolAccounts.schoolSignInNeedsThe")}
      </p>
    );
  return (
    <div className="schoolAccounts">
      {/* Before the fields, so nobody types what sync would have brought. */}
      {status && !saved && <SyncPrompt onClick={openSync} />}
      <Account
        profile="science"
        step={stepOf("science")}
        onStep={setup.taken}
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
        step={stepOf("tokyo-tech")}
        onStep={setup.taken}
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
