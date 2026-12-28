import { useEffect, useRef, useState } from "react";
import { CalendarClock, ChevronDown, ChevronRight } from "lucide-react";
import { QuarterSelect } from "../../features/courses/QuarterSelect";
import { examConflictLabel } from "../../features/exams/ExamCards";
import { useEntrance } from "../../hooks/use-entrance";
import {
  Accordion,
  Button,
  Collapse,
  EmptyState,
  Stack,
  Text,
} from "@mantine/core";
import {
  ErrorBanner,
  ListSection,
  SearchInput,
  Skeleton,
} from "../../components/ui";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";
import type { TermId } from "../../lib/model";
import { useScheduleQuery } from "../../api/core-query";
import { useClock } from "../../hooks/use-clock";
import type { ExamView } from "../../generated/persistence";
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
  useSubjectSearch,
} from "./exam-queries";
// The list's rows and quarter are the ones Lectures draws.
import { CourseRow } from "../../features/courses/CourseRow";
import styles from "./exams-page.module.scss";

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
  const list = useScheduleQuery({
    kind: "lectureList",
    term: shownTerm,
    now: nowIso,
  });
  const schedule = list.value;
  const needle = query.trim();
  const search = useScheduleQuery(
    { kind: "lectureSearch", term: shownTerm, query },
    Boolean(needle),
  ).value;
  // Core lists the subjects of the current quarter only.
  const taken = useScheduleQuery(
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
  const {
    papers,
    reload,
    choose: chooseSubject,
  } = useSubjectPapers(call, active && connected, wanted);

  // A subject whose papers already stand under an exam is not found twice.
  const underExams = new Set(
    [...upcoming, ...classes, ...ended].map(
      (exam) =>
        exam.courseId &&
        papers(coursePapers(exam.courseId).key)?.page?.subject.code,
    ),
  );
  const subjects = found?.filter(({ code }) => !underExams.has(code));

  const current =
    latest ??
    arrivedRow ??
    (selected?.courseId ? coursePapers(selected.courseId).key : undefined);
  const viewUrl = current ? papers(current)?.page?.webUrl : undefined;
  useEffect(() => setViewUrl(viewUrl), [viewUrl, setViewUrl]);

  const choose = (exam: ExamView) => {
    closeReader();
    setLatest(undefined);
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

  const toggle = (row: string) => {
    const opens = !openRows.includes(row);
    if (opens) setLatest(rows.get(row)?.key);
    setManual((all) => ({ ...all, [row]: opens }));
  };
  const content = (row: string) => {
    const item = rows.get(row);
    return (
      item && (
        <SubjectPapers
          state={papers(item.key)}
          call={call}
          open={open}
          opening={opening}
          reading={reading}
          retry={() => reload(item.key)}
          choose={(code) => void chooseSubject(item.key, code)}
          openUpload={openUpload}
        />
      )
    );
  };
  const examItem = (exam: ExamView) => {
    const row = examRow(exam.key);
    const item = rows.get(row);
    const count = item && papers(item.key)?.page?.sets.length;
    const isSelected = exam.key === selected?.key;
    const isOpened = openRows.includes(row);
    const Glyph = isOpened ? ChevronDown : ChevronRight;
    const notes = [
      exam.kind === "quiz" && t("common.quiz"),
      exam.origin === "session"
        ? t("exam.markedOnTheCalendar")
        : !exam.courseId && t("common.notLinked"),
      exam.status === "cancelled" && t("exam.status.cancelled"),
    ].filter(Boolean);
    return (
      <div key={row}>
        <CourseRow
          kind="exam"
          title={exam.title || exam.code}
          meta={
            <>
              {exam.code} · {shownDate(exam.date)}
              {exam.startTime && exam.endTime
                ? ` · ${exam.startTime}–${exam.endTime}`
                : ""}
            </>
          }
          notes={
            <>
              {notes.length > 0 && (
                <Text inherit truncate>
                  {notes.join(" · ")}
                </Text>
              )}
              {exam.conflict && (
                <Text inherit truncate c="warn" fw={700}>
                  {examConflictLabel(exam)}
                </Text>
              )}
            </>
          }
          color={exam.color}
          selected={isSelected}
          below={
            item && (
              <Button
                size="compact-xs"
                variant="subtle"
                color={count === 0 ? "muted" : "accent"}
                leftSection={<Glyph size={14} aria-hidden />}
                aria-expanded={isOpened}
                px={0}
                aria-controls={`papers-${row}`}
                data-papers-toggle
                onClick={() => toggle(row)}
              >
                {t("examShare.title")}
                {count !== undefined && (
                  <Text component="span" inherit ml="space2" data-papers-count>
                    {count}
                  </Text>
                )}
              </Button>
            )
          }
          onOpen={() => choose(exam)}
        />
        <Collapse id={`papers-${row}`} expanded={isOpened} pl="space7">
          {content(row)}
        </Collapse>
      </div>
    );
  };
  type SubjectRow = { row: string; title: string; meta: string };
  const subjectList = (items: SubjectRow[]) =>
    items.length > 0 && (
      <Accordion
        multiple
        order={3}
        value={openRows}
        chevronSize={14}
        classNames={{
          item: styles.subject,
          control: styles.subjectControl,
          label: styles.subjectLabel,
          chevron: styles.subjectChevron,
          content: styles.subjectPapers,
        }}
      >
        {items.map(({ row, title, meta }) => (
          <Accordion.Item key={row} value={row} data-subject>
            <Accordion.Control
              disabled={!rows.has(row)}
              onClick={() => toggle(row)}
            >
              <Text fw={600} truncate>
                {title}
              </Text>
              <Text size="xs" c="muted" truncate>
                {meta}
              </Text>
            </Accordion.Control>
            <Accordion.Panel>{content(row)}</Accordion.Panel>
          </Accordion.Item>
        ))}
      </Accordion>
    );
  const arrivedItems = (): SubjectRow[] => {
    if (!connected || !arrived) return [];
    const subject = papers(`course:${arrived}`)?.page?.subject;
    const known = taken?.find((item) => item.courseId === arrived);
    return [
      {
        row: `course:${arrived}`,
        title:
          known?.title ??
          (subject ? subjectLabel(subject) : t("common.loading")),
        meta: known?.subjectCodes.join(" / ") || (subject?.code ?? ""),
      },
    ];
  };
  const otherItems = others.map((item) => ({
    row: `course:${item.courseId}`,
    title: item.title,
    meta:
      [item.subjectCodes.join(" / "), item.instructor]
        .filter(Boolean)
        .join(" · ") || t("examShare.noSubjectCode"),
  }));
  const foundItems = (subjects ?? []).map((subject) => ({
    row: `subject:${subject.code}`,
    title: subjectLabel(subject),
    meta: subject.code,
  }));

  const nothing =
    !upcoming.length &&
    !classes.length &&
    !ended.length &&
    !(needle && (others.length || subjects?.length));
  // A search on ScienceTokyoExam still on its way is not "nothing".
  const searching = Boolean(needle) && connected && !hits;
  return (
    <Workspace
      label={t("examShare.title")}
      top={
        <Stack gap="space3">
          <QuarterSelect
            value={shownTerm}
            terms={schedule?.allTerms.length ? schedule.allTerms : [term]}
            onChange={(value) => {
              setQuery("");
              setShownTerm(value as TermId);
            }}
          />
          <SearchInput
            aria-label={t("common.filter")}
            placeholder={t(
              connected ? "examShare.searchAll" : "lectures.filter",
            )}
            value={query}
            onChange={setQuery}
          />
        </Stack>
      }
      list={
        list.error && !schedule ? (
          <ErrorBanner onRetry={list.retry}>{list.error}</ErrorBanner>
        ) : !schedule ? (
          <Skeleton count={3} />
        ) : (
          <>
            {nothing && !searching && (
              <EmptyState
                size="sm"
                icon={<CalendarClock />}
                description={t(
                  needle
                    ? "lectures.noMatchingExams"
                    : "lectures.noLinkedExamsThisQuarter",
                )}
              />
            )}
            {subjectList(arrivedItems())}
            {upcoming.map(examItem)}
            {classes.length > 0 && (
              <ListSection heading={t("lectures.classesInExamWeek")}>
                {classes.map(examItem)}
              </ListSection>
            )}
            {ended.length > 0 && (
              <ListSection
                heading={`${t("lectures.endedExams")} · ${ended.length}`}
                open={endedOpen}
                onToggle={needle ? undefined : () => setShowEnded(!showEnded)}
              >
                {ended.map(examItem)}
              </ListSection>
            )}
            {!needle && others.length > 0 && (
              <ListSection
                heading={t("examShare.withoutExams", {
                  count: others.length,
                })}
                open={othersOpen}
                onToggle={() => setShowOthers(!showOthers)}
              >
                {subjectList(otherItems)}
              </ListSection>
            )}
            {needle && connected && (searching || !nothing) && (
              <ListSection heading={t("examShare.title")}>
                {subjectList([...otherItems, ...foundItems])}
                {searching ? (
                  <Skeleton count={2} />
                ) : (
                  !others.length &&
                  !subjects?.length && (
                    <Text size="sm" c="muted" px="space6" py="space4">
                      {t("examShare.noSubjects")}
                    </Text>
                  )
                )}
              </ListSection>
            )}
          </>
        )
      }
      detail={
        <>
          {pane}
          <ExamDetails
            exam={selected}
            hidden={Boolean(pane)}
            entering={Boolean(selected && entering === selected.key)}
            onEntered={() => setEntering(undefined)}
            onRemoved={() => setSelection(undefined)}
            openLecture={openLecture}
          />
        </>
      }
    />
  );
}
