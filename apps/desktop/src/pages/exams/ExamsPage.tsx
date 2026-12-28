import {
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { TitleRow } from "../../components/TitleRow";
import { ChevronLeft, Globe, Inbox, Library } from "lucide-react";
import { KeptPage } from "../../components/KeptPage";
import { PlaceButton } from "../../features/courses/PlaceButton";
import {
  ActionIcon,
  Box,
  Button,
  EmptyState,
  Group,
  Loader,
  Menu,
  Space,
  Text,
  Tooltip,
} from "@mantine/core";
import { useEntrance } from "../../hooks/use-entrance";
import { confirmAction } from "../../components/confirm";
import { ExternalLink } from "../../components/ExternalLink";
import { desktopBridge } from "../../api/native";
import { notify } from "../../stores/notifications";
import { errorCode } from "../../api/native-error";
import { useRecords } from "../../api/records";
import { t } from "../../i18n";
import type { TermId } from "../../lib/model";
import type {
  ExamAccount,
  ExamAction,
  ExamChoices,
  ExamDocument,
  ExamLocalDocument,
  ExamSitePages,
  ExamUploadForm,
  ExamUploadPhase,
  ExamUploadStart,
} from "../../generated/persistence";
import { UploadDialog, UploadProgress, UploadRecovery } from "./ExamDialogs";
import { ExamReader } from "./ExamReader";
import {
  forgetExams,
  readExamsAgain,
  refreshLibrary,
  useExamLibrary,
} from "./exam-queries";
import { AccountGate, type GateAction } from "./AccountGate";
import { ExamIndex, type ExamCourseEntry, type ExamEntry } from "./ExamIndex";
import { LibraryList } from "./LibraryList";
import { RequestList } from "./RequestList";
import {
  documentOccasion,
  ExamChrome,
  loadChoices,
  roleName,
  subjectLabel,
  type Call,
} from "./ExamList";
import frame from "../../components/page.module.scss";

/** What the list column shows: the exams with their past papers, or one of
 * the two ScienceTokyoExam lists its foot leads to. */
type Place = "exams" | "requests" | "library";
type AccountAction = GateAction | "disconnect" | "deleteAccount";
/** The upload phases in which a file is on its way; the account stays
 * until it has arrived or stopped. */
const uploading: ExamUploadPhase[] = [
  "preparing",
  "transferring",
  "registering",
  "cleaning",
];
/** The website's page for each place. */
const placePage = {
  exams: "search",
  requests: "requests",
  library: "library",
} as const satisfies Record<Place, keyof ExamSitePages>;

/** Runs one Core action. Failures go to the toast; a lost session reaches
 * the page as an `exam-account` event. Cancelled sign-ins are silent. */
function useExamShare() {
  /** Every call in flight; a foreground refresh waits for none. */
  const inFlight = useRef(0);
  const call = useCallback<Call>(async (action, { quiet } = {}) => {
    const run = desktopBridge?.examShare;
    inFlight.current += 1;
    try {
      if (!run) throw new Error(t("error.unavailable"));
      return await run(action);
    } catch (e) {
      if (!quiet && errorCode(e) !== "cancelled") notify.error(e);
      return undefined;
    } finally {
      inFlight.current -= 1;
    }
  }, []);
  return { call, inFlight };
}

const documentTitle = (document: ExamDocument) =>
  [
    document.subjects.map(subjectLabel).join(" / "),
    document.academicYear,
    documentOccasion(document),
    roleName(document.role, document.roleText),
  ]
    .filter(Boolean)
    .join(" · ");

/** Exams: the person's exams, each with its course's past papers from
 * ScienceTokyoExam under it. One list, so a course is looked for once. */
export function Exams({
  active,
  term,
  examEntry,
  examCourse,
  openExam,
  openLecture,
}: {
  active: boolean;
  /** The current quarter, where the person's exams start. */
  term: TermId;
  /** An exam the address names. */
  examEntry: ExamEntry | null;
  /** A course opened at its past papers, anew for each key. */
  examCourse: ExamCourseEntry | null;
  openExam: (key: string, term: string) => void;
  openLecture: (courseId: string) => void;
}) {
  // A build with no native host shows the exams alone.
  const available = Boolean(desktopBridge?.examShare);
  const { call, inFlight } = useExamShare();
  const [account, setAccount] = useState<ExamAccount>();
  const [site, setSite] = useState<ExamSitePages>();
  const [place, setPlace] = useState<Place>("exams");
  const [pending, setPending] = useState<AccountAction>();
  const [reader, setReader] = useState<ExamLocalDocument>();
  /** The document being opened; only its button spins. */
  const [opening, setOpening] = useState<string>();
  /** Core's address for the subject on screen, once it has loaded. */
  const [viewUrl, setViewUrl] = useState<string>();
  const [upload, setUpload] = useState<{
    form: ExamUploadForm;
    choices: ExamChoices;
  }>();
  const [uploadRunning, setUploadRunning] = useState(false);
  const connected = account?.status === "connected";
  const { library, failed: libraryFailed } = useExamLibrary(
    call,
    active && connected && place === "library",
  );
  // The last document clicked wins: an earlier one still loading is
  // dropped when it arrives, so a slow file cannot replace the new one.
  const openSeq = useRef(0);

  const closeUpload = useCallback(() => {
    setUpload(undefined);
    void desktopBridge?.examUploadClearFiles?.().catch(() => undefined);
  }, []);
  const applyAccount = useCallback(
    (next: ExamAccount) => {
      setAccount(next);
      if (next.status === "connected") return;
      setPlace("exams");
      setViewUrl(undefined);
      openSeq.current += 1;
      setOpening(undefined);
      setReader(undefined);
      forgetExams();
      closeUpload();
    },
    [closeUpload],
  );
  const accountAction = useCallback(
    async (kind: "account" | AccountAction) => {
      setPending(kind === "account" ? undefined : kind);
      const answer = await call({ kind });
      setPending(undefined);
      if (answer?.kind === "account") applyAccount(answer.value);
      return answer?.kind === "account" ? answer.value : undefined;
    },
    [applyAccount, call],
  );
  // Back in the foreground: read the account, then the views again.
  const returnToForeground = useEffectEvent(async () => {
    if (inFlight.current > 0 || document.visibilityState === "hidden") return;
    const was = account?.status;
    // The first look only learns the account; the lists read for themselves.
    if ((await accountAction("account"))?.status === "connected" && was)
      readExamsAgain();
  });
  useEffect(() => {
    if (!active || !available) return;
    const stop = desktopBridge?.onExamAccount?.(applyAccount);
    const refresh = () => void returnToForeground();
    refresh();
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      stop?.();
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [active, available, applyAccount]);
  // Core answers the website's pages locally; the page links to them in
  // every account state. The forms' choices wait for a form to open.
  useEffect(() => {
    if (!active || !available || site) return;
    void call({ kind: "site" }).then((answer) => {
      if (answer?.kind === "site") setSite(answer.value);
    });
  }, [active, available, site, call]);

  const open = useCallback(
    async (id: string) => {
      const seq = ++openSeq.current;
      setOpening(id);
      const answer = await call({ kind: "open", id, download: false });
      if (seq !== openSeq.current) return;
      setOpening(undefined);
      if (answer?.kind === "document") setReader(answer.value);
    },
    [call],
  );
  // Core names subjects in the content language, which these two settings
  // decide (`approach/language-model`). When either changes, every
  // view and the open document are read from Core again; the page keeps what
  // it shows until the new answers arrive.
  const settings = useRecords([])?.settings;
  const language =
    settings && `${settings.contentLanguage ?? "auto"}:${settings.locale}`;
  const shownLanguage = useRef(language);
  const rereadDocument = useEffectEvent(async () => {
    if (!reader) return;
    const seq = ++openSeq.current;
    const answer = await call({
      kind: "open",
      id: reader.document.id,
      download: false,
    });
    if (seq === openSeq.current && answer?.kind === "document")
      setReader(answer.value);
  });
  useEffect(() => {
    if (!language || shownLanguage.current === language) return;
    const first = shownLanguage.current === undefined;
    shownLanguage.current = language;
    if (first || !connected) return;
    readExamsAgain();
    void rereadDocument();
  }, [language, connected]);
  const closeReader = useCallback(() => {
    openSeq.current += 1;
    setOpening(undefined);
    setReader(undefined);
  }, []);
  const go = (next: Place) => {
    closeReader();
    setPlace(next);
  };
  // An exam or course opened from elsewhere shows itself, not what was here.
  useEntrance(examEntry?.request, () => go("exams"));
  useEntrance(examCourse?.key, () => go("exams"));

  const openUpload = useCallback(
    async (start: ExamUploadStart) => {
      // One after the other, so a failure is told once.
      const choices = await loadChoices(call);
      if (!choices) return;
      const answer = await call({ kind: "uploadForm", start });
      if (answer?.kind === "uploadForm")
        setUpload({ form: answer.value, choices });
    },
    [call],
  );
  const cancelUpload = () =>
    void desktopBridge
      ?.examShare?.({ kind: "cancelUpload" })
      .catch((failure) => notify.error(failure));
  const submitUpload = async (action: ExamAction) => {
    setUploadRunning(true);
    try {
      const answer = await call(action);
      if (answer?.kind !== "uploaded" && answer?.kind !== "done") return;
      if (answer.kind === "uploaded") closeUpload();
      // The upload changed what every view lists.
      readExamsAgain();
      notify.info(
        t(
          answer.kind === "uploaded"
            ? "examShare.upload.uploaded"
            : "examShare.upload.cleaned",
        ),
      );
      // The new document, when Core names it, opens straight away.
      if (answer.kind === "uploaded" && answer.value) void open(answer.value);
    } finally {
      setUploadRunning(false);
    }
  };

  // Opening another document shows that it is coming; the one on screen
  // stays while its own tools act on it.
  const readerPane =
    opening && opening !== reader?.document.id ? (
      <>
        <TitleRow />
        <EmptyState
          role="status"
          icon={<Loader size={20} />}
          description={t("examShare.opening")}
        />
      </>
    ) : (
      reader && (
        <ExamReader
          key={reader.document.id}
          file={reader}
          title={documentTitle(reader.document)}
          call={call}
          setFile={(update) =>
            setReader((current) =>
              current?.document.id === reader.document.id
                ? update(current)
                : current,
            )
          }
          onLibraryChanged={refreshLibrary}
          close={closeReader}
        />
      )
    );
  // The object on screen first, else the place's page.
  const webUrl =
    reader?.webUrl ??
    (place === "exams" ? viewUrl : undefined) ??
    site?.[placePage[place]];
  const shared = {
    call,
    open: (id: string) => void open(id),
    opening,
    reading: reader?.document.id,
    pane: readerPane,
  };

  const partner = (
    <Text size="sm" c="muted" mr="auto">
      {t("examShare.partner")}
    </Text>
  );
  const openOnWeb = t("examShare.openOnWeb");
  const siteLink = webUrl && (
    <Tooltip label={openOnWeb}>
      <ActionIcon component={ExternalLink} href={webUrl} aria-label={openOnWeb}>
        <Globe size={16} aria-hidden />
      </ActionIcon>
    </Tooltip>
  );
  const chrome = {
    head: (
      <>
        <TitleRow nav>
          <h1>
            {t(place === "exams" ? "examShare.title" : `examShare.${place}`)}
          </h1>
          <Space flex={1} />
          {siteLink}
        </TitleRow>
        {place !== "exams" && (
          <Button
            variant="subtle"
            mt="space3"
            ml="space4"
            mr="auto"
            leftSection={<ChevronLeft size={14} aria-hidden />}
            onClick={() => go("exams")}
          >
            {t("examShare.title")}
          </Button>
        )}
        {connected &&
          !upload &&
          (uploadRunning ? (
            <Box px="space5" pt="space3">
              <UploadProgress status={account.upload} cancel={cancelUpload} />
            </Box>
          ) : (
            account.upload.phase === "pending" && (
              <Box px="space5" pt="space3">
                <UploadRecovery
                  recover={() => void submitUpload({ kind: "recoverUpload" })}
                />
              </Box>
            )
          ))}
      </>
    ),
    // Before connecting, the way to the past papers stands where the account
    // will be; until Core answers for the account there is nothing to say.
    foot: !account ? null : !connected ? (
      <Group component="footer" variant="foot">
        <Box w="100%">
          <AccountGate
            account={account}
            site={site}
            pending={
              pending === "disconnect" || pending === "deleteAccount"
                ? undefined
                : pending
            }
            run={(action) => void accountAction(action)}
          />
        </Box>
        {partner}
      </Group>
    ) : (
      <Group component="footer" variant="foot">
        {place === "exams" && (
          <Group gap="space2" w="100%">
            <PlaceButton
              icon={Inbox}
              label={t("examShare.requests")}
              open={() => go("requests")}
            />
            <PlaceButton
              icon={Library}
              label={t("examShare.library")}
              open={() => go("library")}
            />
          </Group>
        )}
        {partner}
        <Menu position="top-start">
          <Menu.Target>
            <Button variant="subtle" color="muted" maw={260}>
              {account.email ?? t("examShare.account")}
            </Button>
          </Menu.Target>
          <Menu.Dropdown>
            <Menu.Item
              color="danger"
              onClick={async () => {
                if (
                  await confirmAction(
                    t("examShare.disconnectHint"),
                    t("examShare.disconnect"),
                  )
                )
                  await accountAction("disconnect");
              }}
            >
              {t("examShare.disconnect")}
            </Menu.Item>
            <Menu.Item
              color="danger"
              disabled={uploading.includes(account.upload.phase)}
              onClick={async () => {
                if (
                  (await confirmAction(
                    t("examShare.deleteAccountBody"),
                    t("examShare.deleteAccount"),
                    { title: t("examShare.deleteAccountTitle") },
                  )) &&
                  (await accountAction("deleteAccount"))
                )
                  notify.info(t("examShare.accountDeleted"));
              }}
            >
              {t("examShare.deleteAccount")}
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </Group>
    ),
  };
  return (
    <section
      className={frame.page}
      data-exams
      data-active={active || undefined}
    >
      <ExamChrome.Provider value={chrome}>
        {/* Kept while a list from the foot is shown, with its folds, its
            search and an edit in progress. */}
        <KeptPage visible={place === "exams"}>
          <ExamIndex
            {...shared}
            pane={place === "exams" && readerPane}
            active={active && place === "exams"}
            connected={connected}
            locale={settings?.locale ?? "en"}
            term={term}
            entry={examEntry}
            course={examCourse}
            openExam={openExam}
            openLecture={openLecture}
            openUpload={openUpload}
            closeReader={closeReader}
            setViewUrl={setViewUrl}
          />
        </KeptPage>
        {place === "requests" ? (
          <RequestList
            {...shared}
            closeReader={closeReader}
            openUpload={openUpload}
          />
        ) : place === "library" ? (
          <LibraryList
            {...shared}
            library={library}
            failed={libraryFailed}
            closeReader={(id) => {
              if (reader?.document.id === id) closeReader();
            }}
          />
        ) : null}
      </ExamChrome.Provider>
      {upload && connected && (
        <UploadDialog
          form={upload.form}
          choices={upload.choices}
          running={uploadRunning}
          status={account.upload}
          run={call}
          submit={submitUpload}
          cancel={cancelUpload}
          close={closeUpload}
        />
      )}
    </section>
  );
}
