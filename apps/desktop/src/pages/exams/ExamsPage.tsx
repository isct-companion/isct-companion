import {
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { TitleRow } from "../../components/TitleRow";
import { ChevronLeft, Globe, Inbox, Library, LoaderCircle } from "lucide-react";
import { KeptPage } from "../../app/KeptPage";
import { PlaceButton } from "../../components/courses/PlaceButton";
import { Button, Menu, UiButton } from "../../components/ui";
import { useEntrance } from "../../components/use-entrance";
import { confirmAction } from "../../components/confirm";
import { ExternalLink } from "../../components/ExternalLink";
import { desktopBridge } from "../../platform/native";
import { notify } from "../../components/notifications/notify";
import { errorCode } from "../../platform/native-error";
import { useRecords } from "../../platform/records";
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
import { useExamLibrary } from "./useExamLibrary";
import "./exams-page.css";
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
  useReload,
  type Call,
} from "./ExamList";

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
  /** Bumped when every view should read Core again: back in the
   * foreground, or after an upload changed what the site lists. */
  const [generation, setGeneration] = useState(0);
  /** Core's address for the subject on screen, once it has loaded. */
  const [viewUrl, setViewUrl] = useState<string>();
  const [upload, setUpload] = useState<{
    form: ExamUploadForm;
    choices: ExamChoices;
  }>();
  const [uploadRunning, setUploadRunning] = useState(false);
  const connected = account?.status === "connected";
  const {
    library,
    failed: libraryFailed,
    refresh: refreshLibrary,
    replace: replaceLibrary,
  } = useExamLibrary(call, active && connected && place === "library");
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
      replaceLibrary(undefined);
      closeUpload();
    },
    [closeUpload, replaceLibrary],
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
  // Every bump of `generation` reads the library again too. The first
  // activation bumps nothing, so the library's own first read is the only one.
  useReload(generation, refreshLibrary);
  // Back in the foreground: read the account, then the views again.
  const returnToForeground = useEffectEvent(async () => {
    if (inFlight.current > 0 || document.visibilityState === "hidden") return;
    const was = account?.status;
    if ((await accountAction("account"))?.status === "connected" && was)
      setGeneration((value) => value + 1);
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
    setGeneration((value) => value + 1);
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
      setGeneration((value) => value + 1);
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
      <div className="examOpening" role="status">
        <LoaderCircle
          size={20}
          strokeWidth={1.75}
          className="examSpin"
          aria-hidden
        />
        {t("examShare.opening")}
      </div>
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
    generation,
  };

  const partner = <span className="examPartner">{t("examShare.partner")}</span>;
  const siteLink = webUrl && (
    <ExternalLink
      className="examSiteLink"
      href={webUrl}
      aria-label={t("examShare.openOnWeb")}
      title={t("examShare.openOnWeb")}
    >
      <Globe size={14} strokeWidth={1.75} aria-hidden />
      <span>{t("examShare.openOnWeb")}</span>
    </ExternalLink>
  );
  const chrome = {
    head: (
      <>
        <TitleRow nav className="examTitleRow">
          <h1>
            {t(place === "exams" ? "examShare.title" : `examShare.${place}`)}
          </h1>
          <span className="titleRowSpacer" />
          {siteLink}
        </TitleRow>
        {place !== "exams" && (
          <UiButton
            type="button"
            className="textButton examBack"
            onClick={() => go("exams")}
          >
            <ChevronLeft size={14} strokeWidth={1.75} aria-hidden />
            {t("examShare.title")}
          </UiButton>
        )}
        {connected &&
          !upload &&
          (uploadRunning ? (
            <UploadProgress status={account.upload} cancel={cancelUpload} />
          ) : (
            account.upload.phase === "pending" && (
              <UploadRecovery
                recover={() => void submitUpload({ kind: "recoverUpload" })}
              />
            )
          ))}
      </>
    ),
    // Before connecting, the way to the past papers stands where the account
    // will be; until Core answers for the account there is nothing to say.
    foot: !account ? null : !connected ? (
      <footer className="examFooter">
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
        {partner}
      </footer>
    ) : (
      <footer className="examFooter">
        {place === "exams" && (
          <div className="examPlaces">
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
          </div>
        )}
        {partner}
        <Menu position="top-start">
          <Menu.Target>
            <Button variant="subtle" color="gray" className="examAccount">
              {account.email ?? t("examShare.account")}
            </Button>
          </Menu.Target>
          <Menu.Dropdown>
            <Menu.Item
              className="examDanger"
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
              className="examDanger"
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
      </footer>
    ),
  };
  return (
    <section className="page pastExams" data-active={active || undefined}>
      <ExamChrome.Provider value={chrome}>
        {/* Kept while a list from the foot is shown, with its folds, its
            search and an edit in progress. */}
        <KeptPage visible={place === "exams"}>
          <ExamIndex
            {...shared}
            pane={place === "exams" && readerPane}
            active={active && place === "exams"}
            connected={connected}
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
            refresh={refreshLibrary}
            replace={replaceLibrary}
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
