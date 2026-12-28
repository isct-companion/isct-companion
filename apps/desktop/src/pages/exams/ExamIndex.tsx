import {
  useEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { CalendarClock, ChevronDown, ChevronRight } from "lucide-react";
import { QuarterSelect } from "../../features/courses/QuarterSelect";
import { examConflictLabel } from "../../features/exams/ExamCards";
import { useEntrance } from "../../hooks/use-entrance";
import { Badge, Collapse, EmptyState, Group, Stack, Text } from "@mantine/core";
import {
  ErrorBanner,
  ListSection,
  SearchInput,
  Skeleton,
} from "../../components/ui";
import { t } from "../../i18n";
import { formatJst, monthDay } from "../../lib/civil-date";
import type { TermId } from "../../lib/model";
import { useScheduleQuery } from "../../api/core-query";
import { useClock } from "../../hooks/use-clock";
import type { ExamView, LectureCourse } from "../../generated/persistence";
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

/** The page's one list: a quarter's courses, each with its past papers under
 * it. Those with an exam to come lead, its date at the row's end; those known
 * to have no papers wait behind one line. A search also finds published exams
 * not linked to a course, and subjects on ScienceTokyoExam. Right: the chosen
 * exam, or the paper being read. */
export function ExamIndex({
  active,
  connected,
  locale,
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
  locale: string;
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
  const [showWithout, setShowWithout] = useState(false);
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

  // A course from another quarter, opened at its papers, stands above the list.
  const quarterCourses = schedule?.courses ?? [];
  const arrived =
    selection && "course" in selection && !selected
      ? selection.course
      : undefined;
  const elsewhere =
    arrived && schedule && !quarterCourses.some(({ id }) => id === arrived)
      ? arrived
      : undefined;
  // One whose only exam is over is still taken, and its papers still read.
  const withExam = new Set(
    [...upcoming, ...classes].map((exam) => exam.courseId),
  );
  const others = quarterCourses.filter(
    ({ id }) =>
      !withExam.has(id) && (!needle || search?.courseIds.includes(id)),
  );

  const arrivedRow = arrived ? `course:${arrived}` : undefined;
  const isOpen = (row: string) =>
    manual[row] ??
    (row === arrivedRow || (selected && row === examRow(selected.key)));

  // Each row on screen with papers. The quarter's courses are read up front:
  // how many papers each has decides where it stands.
  const rows = new Map<string, RowPapers>();
  if (connected)
    for (const exam of [...upcoming, ...classes, ...(endedOpen ? ended : [])])
      if (exam.courseId)
        rows.set(examRow(exam.key), coursePapers(exam.courseId));
  if (connected)
    for (const id of [elsewhere, ...others.map((course) => course.id)])
      if (id) rows.set(`course:${id}`, coursePapers(id));
  for (const { code } of hits ?? [])
    rows.set(`subject:${code}`, {
      key: `subject:${code}`,
      action: { kind: "subject", code, classId: null },
    });
  const openRows = [...rows.keys()].filter(isOpen);
  const wanted = new Map<string, WantedPapers>();
  for (const courseId of [
    ...coming.map((exam) => exam.courseId),
    ...quarterCourses.map(({ id }) => id),
  ])
    if (courseId) {
      const { key, action } = coursePapers(courseId);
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

  /** How many papers a row has, once its subject has answered. */
  const countOf = (row: string) => {
    const state = papers(rows.get(row)?.key ?? "");
    return state?.subjects?.length === 0 ? 0 : state?.page?.sets.length;
  };
  // Not yet answered, a course stays among the rest. The one opened from
  // elsewhere stays in sight whatever it has.
  const isWithout = ({ id }: { id: string }) =>
    !needle && id !== arrived && countOf(`course:${id}`) === 0;
  const withoutPapers = others.filter(isWithout);
  const withPapers = others.filter((course) => !isWithout(course));

  // A subject whose papers already stand under a course is not found twice.
  const underCourses = new Set(
    [...upcoming, ...classes, ...ended]
      .map((exam) => exam.courseId)
      .concat(others.map(({ id }) => id))
      .map((id) => id && papers(coursePapers(id).key)?.page?.subject.code),
  );
  const subjects = hits?.filter(({ code }) => !underCourses.has(code));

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
  /** One row and what unfolds under it. */
  const item = (
    row: string,
    {
      code,
      detail,
      chip,
      ...props
    }: Omit<ComponentProps<typeof CourseRow>, "kind" | "meta"> & {
      code?: string;
      /** After the number of papers, which a narrow column must not cut. */
      detail?: string;
      chip?: ReactNode;
    },
  ) => {
    const unfolds = rows.has(row);
    const isOpened = openRows.includes(row);
    const Glyph = isOpened ? ChevronDown : ChevronRight;
    const count = countOf(row);
    const papersMeta = count ? `${t("examShare.title")} ${count}` : undefined;
    return (
      <div key={row} data-exam-row={row}>
        <CourseRow
          kind="exam"
          meta={[code, papersMeta, detail].filter(Boolean).join(" · ")}
          trailing={
            <Group gap="space3" wrap="nowrap" c="muted">
              {chip}
              {unfolds && <Glyph size={14} aria-hidden />}
            </Group>
          }
          expanded={unfolds ? isOpened : undefined}
          onOpen={unfolds ? () => toggle(row) : undefined}
          {...props}
        />
        <Collapse expanded={isOpened} pl="space7">
          {content(row)}
        </Collapse>
      </div>
    );
  };
  const examItem = (exam: ExamView) => {
    const row = examRow(exam.key);
    const isSelected = exam.key === selected?.key;
    const quiz = exam.kind === "quiz";
    // An exam's tag is filled, a quiz's outlined (slotledger
    // approach/chip-variants); a cancelled exam or a class is neither.
    const isExam = exam.kind !== "class" && exam.status !== "cancelled";
    const notes = [
      exam.origin === "session"
        ? t("exam.markedOnTheCalendar")
        : !exam.courseId && t("common.notLinked"),
      exam.status === "cancelled" && t("exam.status.cancelled"),
    ].filter(Boolean);
    return item(row, {
      title: exam.title || exam.code,
      code: exam.code,
      detail: [
        quiz && t("common.quiz"),
        exam.startTime && exam.endTime && `${exam.startTime}–${exam.endTime}`,
      ]
        .filter(Boolean)
        .join(" · "),
      chip: (
        <Badge
          color={isExam ? "course" : "muted"}
          variant={!isExam ? "light" : quiz ? "outline" : "filled"}
          component="time"
          title={formatJst(exam.date, locale, { date: true, weekday: "short" })}
          data-exam-date
        >
          {monthDay(exam.date)}{" "}
          {formatJst(exam.date, locale, { weekday: "short" })}
        </Badge>
      ),
      notes: (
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
      ),
      color: exam.color,
      selected: isSelected,
      // A second press folds its papers, as on any other row.
      onOpen: () =>
        isSelected && !pane && rows.has(row) ? toggle(row) : choose(exam),
    });
  };
  const courseItem = (course: LectureCourse) =>
    item(`course:${course.id}`, {
      title: course.title,
      code: course.code || t("examShare.noSubjectCode"),
      detail: course.instructor,
      color: course.color,
    });
  const elsewhereItem = () => {
    if (!connected || !elsewhere) return null;
    const row = `course:${elsewhere}`;
    const subject = papers(row)?.page?.subject;
    return item(row, {
      title: subject ? subjectLabel(subject) : t("common.loading"),
      code: subject?.code,
    });
  };

  const nothing =
    !upcoming.length &&
    !classes.length &&
    !ended.length &&
    !others.length &&
    !elsewhere &&
    !(needle && subjects?.length);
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
                    : "examShare.noCurrentCourses",
                )}
              />
            )}
            {elsewhereItem()}
            {upcoming.map(examItem)}
            {withPapers.map(courseItem)}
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
            {withoutPapers.length > 0 && (
              <ListSection
                heading={`${t("examShare.withoutPapers")} · ${withoutPapers.length}`}
                open={showWithout}
                onToggle={() => setShowWithout(!showWithout)}
              >
                {withoutPapers.map(courseItem)}
              </ListSection>
            )}
            {needle && connected && (searching || !nothing) && (
              <ListSection heading={t("examShare.title")}>
                {subjects?.map((subject) =>
                  item(`subject:${subject.code}`, {
                    title: subjectLabel(subject),
                    code: subject.code,
                  }),
                )}
                {searching ? (
                  <Skeleton count={2} />
                ) : (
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
