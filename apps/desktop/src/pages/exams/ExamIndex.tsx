import { useEffect, useRef, useState, type ReactNode } from "react";
import { Accordion } from "radix-ui";
import { CalendarClock, ChevronDown, ChevronRight } from "lucide-react";
import { useDebounceValue } from "usehooks-ts";
import { QuarterSelect } from "../../components/courses/QuarterSelect";
import { examConflictLabel } from "../../components/exams/ExamCards";
import { useEntrance } from "../../components/use-entrance";
import {
  EmptyState,
  ErrorBanner,
  FoldToggle,
  SearchInput,
  Skeleton,
} from "../../components/ui";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";
import type { TermId } from "../../lib/model";
import { useScheduleQuery, type LectureList } from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import type {
  ExamCourseList,
  ExamSubject,
  ExamView,
  LectureSearch,
} from "../../generated/persistence";
import { ExamDetails } from "./ExamDetails";
import {
  subjectLabel,
  Workspace,
  type OpenUpload,
  type ViewProps,
} from "./ExamList";
import { SubjectPapers } from "./SubjectPapers";
import {
  useSubjectPapers,
  type SubjectAction,
  type WantedPapers,
} from "./useSubjectPapers";
// The list's rows and quarter are the ones Lectures draws.
import "../lectures/lectures.css";

export type ExamEntry = { key: string; term: TermId; request: number };
export type ExamCourseEntry = { courseId: string; key: string };

/** What a row's past papers are read by; the same subject under two rows
 * (a quiz and the final) is read once. */
type RowPapers = { key: string; action: SubjectAction };
const coursePapers = (courseId: string): RowPapers => ({
  key: `course:${courseId}`,
  action: { kind: "courseSubject", courseId },
});
const examRow = (key: string) => `exam:${key}`;

/** The page's one list: a quarter's exams, each with its course's past papers
 * under it, then the quarter's other subjects. A search also finds published
 * exams not linked to a course, and subjects on ScienceTokyoExam. Right: the
 * chosen exam, or the paper being read. */
export function ExamIndex({
  active,
  connected,
  term,
  entry,
  course,
  openExam,
  openLecture,
  openUpload,
  closeReader,
  setViewUrl,
  call,
  open,
  opening,
  reading,
  pane,
  generation,
}: ViewProps & {
  active: boolean;
  /** Past papers show only with a ScienceTokyoExam account. */
  connected: boolean;
  /** The current quarter, where the list starts. */
  term: TermId;
  /** An exam the address names. */
  entry: ExamEntry | null;
  /** A course opened at its past papers, anew for each key. */
  course: ExamCourseEntry | null;
  openExam: (key: string, term: string) => void;
  openLecture: (courseId: string) => void;
  openUpload: OpenUpload;
  closeReader: () => void;
  /** Names the subject opened last on the website. */
  setViewUrl: (url: string | undefined) => void;
}) {
  const [shownTerm, setShownTerm] = useState(term);
  const [query, setQuery] = useState("");
  // Nothing chosen yet shows the next exam.
  const [selection, setSelection] = useState<
    { exam: string } | { course: string } | undefined
  >();
  // An exam chosen from this list enters its pane; one opened from another
  // page arrives with that page's transition instead.
  const [entering, setEntering] = useState<string>();
  const chosenHere = useRef(false);
  // The person's own fold of a row, which outranks the default.
  const [manual, setManual] = useState<Record<string, boolean>>({});
  // Showing the kept page again restarts its CSS animations; a row unfolds
  // with motion only when the person just opened it.
  const [unfolding, setUnfolding] = useState(false);
  /** The papers opened last, which "Open on web" follows. */
  const [latest, setLatest] = useState<string>();
  const [showEnded, setShowEnded] = useState(false);
  const [showOthers, setShowOthers] = useState(false);
  // An ended exam opened from elsewhere unfolds its group once.
  const [reveal, setReveal] = useState(false);

  // The list follows the current quarter when it changes, then each exam
  // or course opened, wherever it was opened from.
  const [lastTerm, setLastTerm] = useState(term);
  if (term !== lastTerm) {
    setLastTerm(term);
    setShownTerm(term);
  }
  const arrive = (next: typeof selection, nextTerm: TermId) => {
    setSelection(next);
    setShownTerm(nextTerm);
    setQuery("");
    setReveal(true);
    setLatest(undefined);
  };
  useEntrance(entry?.request, () => {
    if (!entry) return;
    // The list already shows what was chosen in it.
    if (chosenHere.current) setSelection({ exam: entry.key });
    else arrive({ exam: entry.key }, entry.term);
    chosenHere.current = false;
  });
  useEntrance(course?.key, () => {
    if (course) arrive({ course: course.courseId }, term);
  });

  const nowIso = useClock(active);
  const list = useScheduleQuery<LectureList>({
    kind: "lectureList",
    term: shownTerm,
    now: nowIso,
  });
  const schedule = list.value;
  const needle = query.trim();
  const search = useScheduleQuery<LectureSearch>(
    { kind: "lectureSearch", term: shownTerm, query },
    Boolean(needle),
  ).value;
  // Core lists the subjects of the current quarter only.
  const taken = useScheduleQuery<ExamCourseList>(
    { kind: "examCourses" },
    active && connected && shownTerm === term,
  ).value?.courses;
  const hits = useSubjectSearch(needle, connected, call);

  const byKey = new Map(
    (schedule?.exams ?? []).map((exam) => [exam.key, exam]),
  );
  const groups = schedule?.examGroups;
  // Core's groups in their order: exams to come, exam-week classes to come,
  // then what is over, the latest first.
  const examsOf = (keys: string[] | undefined) =>
    (keys ?? []).flatMap((key) => byKey.get(key) ?? []);
  const linked = (exam: ExamView) => Boolean(exam.courseId);
  const coming = examsOf(groups?.upcomingKeys).filter(linked);
  const listed = [
    ...coming,
    ...examsOf(groups?.endedKeys).filter(linked),
    // Classes the timetable lists in exam week are not exams.
    ...examsOf(groups?.classKeys).filter(linked),
  ];
  const selected = !selection
    ? coming[0]
    : "exam" in selection
      ? byKey.get(selection.exam)
      : listed.find((exam) => exam.courseId === selection.course);
  const shown = (keys: string[] | undefined) =>
    examsOf(keys).filter((exam) =>
      needle
        ? search?.examKeys.includes(exam.key)
        : linked(exam) || exam.key === selected?.key,
    );
  const upcoming = shown(groups?.upcomingKeys);
  const classes = shown(groups?.classKeys);
  const ended = shown(groups?.endedKeys);
  if (reveal && ended.some((exam) => exam.key === selected?.key)) {
    setReveal(false);
    setShowEnded(true);
  }
  // A search shows every match.
  const endedOpen = showEnded || Boolean(needle);

  // Subjects with no exam in the list wait behind one line. One opened from
  // its course page stands above it, whatever quarter it is from.
  const arrived =
    selection && "course" in selection && !selected
      ? selection.course
      : undefined;
  const others = (taken ?? []).filter(
    (item) =>
      item.courseId !== arrived &&
      !listed.some((exam) => exam.courseId === item.courseId) &&
      (!needle || search?.courseIds.includes(item.courseId)),
  );
  const othersOpen = showOthers || Boolean(needle);
  const listedCodes = new Set(others.flatMap((item) => item.subjectCodes));
  const found = hits?.filter((subject) => !listedCodes.has(subject.code));

  const arrivedRow = arrived ? `course:${arrived}` : undefined;
  const isOpen = (row: string) =>
    manual[row] ??
    (row === arrivedRow || (selected && row === examRow(selected.key)));

  // Each row on screen with papers. The exams to come are read up front, to
  // tell how many papers each has; the others when they open.
  const rows = new Map<string, RowPapers>();
  const examPapers = (exam: ExamView) => {
    if (!connected || !exam.courseId) return undefined;
    const papers = coursePapers(exam.courseId);
    rows.set(examRow(exam.key), papers);
    return papers;
  };
  for (const exam of [...upcoming, ...classes, ...(endedOpen ? ended : [])])
    examPapers(exam);
  if (connected && arrived)
    rows.set(`course:${arrived}`, coursePapers(arrived));
  if (othersOpen)
    for (const item of others)
      if (item.subjectCodes.length)
        rows.set(`course:${item.courseId}`, coursePapers(item.courseId));
  for (const { code } of found ?? [])
    rows.set(`subject:${code}`, {
      key: `subject:${code}`,
      action: { kind: "subject", code, classId: null },
    });
  const openRows = [...rows.keys()].filter(isOpen);
  const wanted = new Map<string, WantedPapers>();
  for (const exam of coming)
    if (exam.courseId) {
      const { key, action } = coursePapers(exam.courseId);
      wanted.set(key, { action, open: false });
    }
  for (const row of openRows) {
    const { key, action } = rows.get(row)!;
    wanted.set(key, { action, open: true });
  }
  const { papers, load, reload } = useSubjectPapers(
    call,
    active,
    connected,
    generation,
    wanted,
  );

  // A subject whose papers already stand under an exam is not found twice.
  const underExams = new Set(
    [...upcoming, ...classes, ...ended].map(
      (exam) =>
        exam.courseId &&
        papers[coursePapers(exam.courseId).key]?.page?.subject.code,
    ),
  );
  const subjects = found?.filter(({ code }) => !underExams.has(code));

  const current =
    latest ??
    arrivedRow ??
    (selected?.courseId ? coursePapers(selected.courseId).key : undefined);
  const viewUrl = current ? papers[current]?.page?.webUrl : undefined;
  useEffect(() => setViewUrl(viewUrl), [viewUrl, setViewUrl]);

  const choose = (exam: ExamView) => {
    closeReader();
    setLatest(undefined);
    setUnfolding(true);
    const row = examRow(exam.key);
    if (exam.key === selected?.key) {
      setManual((all) => ({ ...all, [row]: true }));
      return;
    }
    // The papers open until now stay, so the list does not move under the
    // pointer.
    setManual((all) => ({
      ...all,
      ...Object.fromEntries(openRows.map((open) => [open, true])),
      [row]: true,
    }));
    chosenHere.current = true;
    setReveal(false);
    setEntering(exam.key);
    openExam(exam.key, exam.term);
  };

  const content = (row: string) => {
    const item = rows.get(row);
    if (!item) return null;
    return (
      <Accordion.Content className="examPanelContent uiFoldContent">
        <SubjectPapers
          state={papers[item.key]}
          call={call}
          open={open}
          opening={opening}
          reading={reading}
          retry={() => void reload(item.key, item.action)}
          choose={(code) =>
            void load(item.key, { kind: "subject", code, classId: null })
          }
          openUpload={openUpload}
        />
      </Accordion.Content>
    );
  };
  const examItem = (exam: ExamView) => {
    const row = examRow(exam.key);
    const item = rows.get(row);
    const count = item && papers[item.key]?.page?.sets.length;
    const isSelected = exam.key === selected?.key;
    const notes = [
      exam.kind === "quiz" && t("common.quiz"),
      exam.origin === "session"
        ? t("exam.markedOnTheCalendar")
        : !exam.courseId && t("common.notLinked"),
      exam.status === "cancelled" && t("exam.status.cancelled"),
    ].filter(Boolean);
    return (
      <Accordion.Item key={row} value={row}>
        <div
          className={`lectureRow exam${exam.kind === "class" ? " examWeekClass" : ""}${isSelected ? " selected" : ""}`}
          style={{ "--course": exam.color } as React.CSSProperties}
        >
          <button
            type="button"
            className="lectureRowMain"
            aria-current={isSelected ? "true" : undefined}
            onClick={() => choose(exam)}
          >
            <b>{exam.title || exam.code}</b>
            <small>
              {exam.code} · {shownDate(exam.date)}
              {exam.startTime && exam.endTime
                ? ` · ${exam.startTime}–${exam.endTime}`
                : ""}
            </small>
            {notes.length > 0 && <small>{notes.join(" · ")}</small>}
            {exam.conflict && (
              <small className="examConflictTag">
                {examConflictLabel(exam)}
              </small>
            )}
          </button>
          {item && (
            <Accordion.Trigger
              className="examPapersToggle"
              data-empty={count === 0 || undefined}
            >
              <ChevronRight size={12} strokeWidth={2} aria-hidden />
              {t("examShare.title")}
              {count !== undefined && <span>{count}</span>}
            </Accordion.Trigger>
          )}
        </div>
        {content(row)}
      </Accordion.Item>
    );
  };
  const subjectItem = (row: string, title: string, meta: string) => (
    <Accordion.Item
      key={row}
      value={row}
      disabled={!rows.has(row)}
      className="examPanel"
    >
      <Accordion.Header asChild>
        <h3>
          <Accordion.Trigger className="examPanelTrigger">
            <span>
              <strong>{title}</strong>
              <small>{meta}</small>
            </span>
            <ChevronDown size={16} strokeWidth={1.75} aria-hidden />
          </Accordion.Trigger>
        </h3>
      </Accordion.Header>
      {content(row)}
    </Accordion.Item>
  );
  const arrivedItem = () => {
    if (!connected || !arrived) return null;
    const subject = papers[`course:${arrived}`]?.page?.subject;
    const known = taken?.find((item) => item.courseId === arrived);
    return subjectItem(
      `course:${arrived}`,
      known?.title ?? (subject ? subjectLabel(subject) : t("common.loading")),
      known?.subjectCodes.join(" / ") || (subject?.code ?? ""),
    );
  };
  const otherItems = () =>
    others.map((item) =>
      subjectItem(
        `course:${item.courseId}`,
        item.title,
        [item.subjectCodes.join(" / "), item.instructor]
          .filter(Boolean)
          .join(" · ") || t("examShare.noSubjectCode"),
      ),
    );

  const nothing =
    !upcoming.length &&
    !classes.length &&
    !ended.length &&
    !(needle && (others.length || subjects?.length));
  // A search on ScienceTokyoExam still on its way is not "nothing".
  const searching = Boolean(needle) && connected && !hits;
  return (
    <Workspace>
      <nav className="examPane" aria-label={t("examShare.title")}>
        <div className="examFilters">
          <QuarterSelect
            value={shownTerm}
            terms={schedule?.allTerms.length ? schedule.allTerms : [term]}
            onChange={(value) => {
              setQuery("");
              setShownTerm(value as TermId);
            }}
          />
          <SearchInput
            className="lectureFilter"
            aria-label={t("common.filter")}
            placeholder={t(
              connected ? "examShare.searchAll" : "lectures.filter",
            )}
            value={query}
            onChange={setQuery}
          />
        </div>
        <div className="scroll">
          {list.error && !schedule ? (
            <ErrorBanner onRetry={list.retry}>{list.error}</ErrorBanner>
          ) : !schedule ? (
            <Skeleton count={3} />
          ) : (
            <Accordion.Root
              type="multiple"
              className="examFolds"
              value={openRows}
              data-unfolding={unfolding || undefined}
              onAnimationEnd={() => setUnfolding(false)}
              onValueChange={(next) => {
                setUnfolding(true);
                const opened = next.find((row) => !openRows.includes(row));
                if (opened) setLatest(rows.get(opened)?.key);
                setManual((all) => ({
                  ...all,
                  ...Object.fromEntries(
                    [...rows.keys()]
                      .filter(
                        (row) => next.includes(row) !== openRows.includes(row),
                      )
                      .map((row) => [row, next.includes(row)]),
                  ),
                }));
              }}
            >
              {nothing && !searching && (
                <EmptyState compact icon={CalendarClock}>
                  {t(
                    needle
                      ? "lectures.noMatchingExams"
                      : "lectures.noLinkedExamsThisQuarter",
                  )}
                </EmptyState>
              )}
              {arrivedItem()}
              {upcoming.map(examItem)}
              {classes.length > 0 && (
                <ListGroup heading={t("lectures.classesInExamWeek")}>
                  {classes.map(examItem)}
                </ListGroup>
              )}
              {ended.length > 0 && (
                <ListGroup
                  heading={`${t("lectures.endedExams")} · ${ended.length}`}
                  open={endedOpen}
                  toggle={needle ? undefined : () => setShowEnded(!showEnded)}
                >
                  {ended.map(examItem)}
                </ListGroup>
              )}
              {!needle && others.length > 0 && (
                <ListGroup
                  heading={t("examShare.withoutExams", {
                    count: others.length,
                  })}
                  open={othersOpen}
                  toggle={() => setShowOthers(!showOthers)}
                >
                  {otherItems()}
                </ListGroup>
              )}
              {needle && connected && (searching || !nothing) && (
                <ListGroup heading={t("examShare.title")}>
                  {otherItems()}
                  {subjects?.map((subject) =>
                    subjectItem(
                      `subject:${subject.code}`,
                      subjectLabel(subject),
                      subject.code,
                    ),
                  )}
                  {searching ? (
                    <Skeleton count={2} />
                  ) : (
                    !others.length &&
                    !subjects?.length && (
                      <p className="examQuiet">{t("examShare.noSubjects")}</p>
                    )
                  )}
                </ListGroup>
              )}
            </Accordion.Root>
          )}
        </div>
      </nav>
      <>
        {pane && <div className="examPane examDetail">{pane}</div>}
        <ExamDetails
          exam={selected}
          hidden={Boolean(pane)}
          entering={Boolean(selected && entering === selected.key)}
          onEntered={() => setEntering(undefined)}
          onRemoved={() => setSelection(undefined)}
          openLecture={openLecture}
        />
      </>
    </Workspace>
  );
}

/** The subjects ScienceTokyoExam finds; undefined until it has answered for
 * this text. */
function useSubjectSearch(
  needle: string,
  connected: boolean,
  call: ViewProps["call"],
) {
  const [debounced] = useDebounceValue(needle, 300);
  const [hits, setHits] = useState<{ query: string; items: ExamSubject[] }>();
  const sequence = useRef(0);
  useEffect(() => {
    const asked = ++sequence.current;
    if (!debounced || !connected) return setHits(undefined);
    void call({ kind: "search", query: debounced }).then((answer) => {
      if (asked !== sequence.current) return;
      setHits({
        query: debounced,
        items: answer?.kind === "subjects" ? answer.value : [],
      });
    });
  }, [debounced, connected, call]);
  return needle && hits?.query === needle ? hits.items : undefined;
}

/** A named part of the list, foldable when it has a `toggle`. */
function ListGroup({
  heading,
  open = true,
  toggle,
  children,
}: {
  heading: string;
  open?: boolean;
  toggle?: () => void;
  children: ReactNode;
}) {
  return (
    <div className="dueGroup">
      {toggle ? (
        <FoldToggle open={open} onToggle={toggle}>
          {heading}
        </FoldToggle>
      ) : (
        <small>{heading}</small>
      )}
      {open && children}
    </div>
  );
}
