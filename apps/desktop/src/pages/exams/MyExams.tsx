import {
  examConflictLabel,
  examKindLabel,
} from "../../components/exams/ExamCards";
import { ExamEditor } from "../../components/exams/ExamEditor";
import { PlaceButton } from "../../components/courses/PlaceButton";
import { QuarterSelect } from "../../components/courses/QuarterSelect";
import { TitleRow } from "../../components/TitleRow";
import { useState, type ReactNode } from "react";
import { BookOpen, CalendarClock, Files } from "lucide-react";
import {
  EmptyState,
  FoldToggle,
  SearchInput,
  Skeleton,
} from "../../components/ui";
import { t } from "../../i18n";
import { shownDate } from "../../lib/civil-date";
import type { TermId } from "../../lib/model";
import { useScheduleQuery, type LectureList } from "../../platform/core-query";
import { useClock } from "../../platform/use-clock";
import type { LectureSearch } from "../../generated/persistence";
import { ExamChrome, Workspace } from "../past-exams/ExamList";
// The list's rows and quarter are the ones Lectures draws.
import "../lectures/lectures.css";

export type ExamEntry = { key: string; term: TermId; request: number };

/** The person's exams of a quarter, and the chosen one's schedule and course
 * link. A search also finds published exams not linked to a course. */
export function MyExams({
  active,
  term,
  entry,
  viewSwitch,
  openExam,
  openLecture,
  openPastExams,
}: {
  active: boolean;
  term: TermId;
  entry: ExamEntry | null;
  /** The switch to past exams, at the head of the list. */
  viewSwitch: ReactNode;
  openExam: (key: string, term: string) => void;
  openLecture: (courseId: string) => void;
  openPastExams?: (courseId: string) => void;
}) {
  const [shownTerm, setShownTerm] = useState(term);
  const [query, setQuery] = useState("");
  const [selection, setSelection] = useState<ExamEntry | null>(null);
  // An exam chosen from this list enters its pane; one opened from another
  // page arrives with that page's transition instead.
  const [entering, setEntering] = useState<string | null>(null);
  // The list follows the current quarter when it changes, then each exam
  // opened, wherever it was opened from.
  const [lastTerm, setLastTerm] = useState(term);
  if (term !== lastTerm) {
    setLastTerm(term);
    setShownTerm(term);
  }
  const [taken, setTaken] = useState<number>();
  if (entry && entry.request !== taken) {
    setTaken(entry.request);
    setSelection(entry);
    setShownTerm(entry.term);
    setQuery("");
  }
  const nowIso = useClock(active);
  const list = useScheduleQuery<LectureList>({
    kind: "lectureList",
    term: shownTerm,
    now: nowIso,
  });
  const search = useScheduleQuery<LectureSearch>(
    { kind: "lectureSearch", term: shownTerm, query },
    Boolean(query.trim()),
  ).value;
  const schedule = list.value;
  const exam = schedule?.exams.find((item) => item.key === selection?.key);
  const courseId = exam?.courseId;
  return (
    <section className="page pastExams" data-active={active || undefined}>
      <ExamChrome.Provider
        value={{
          head: (
            <>
              <TitleRow nav className="examTitleRow">
                <h1>{t("common.exams")}</h1>
              </TitleRow>
              {viewSwitch}
            </>
          ),
          foot: null,
        }}
      >
        <Workspace id="exams">
          <nav className="lectureList" aria-label={t("lectures.myExams")}>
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
              placeholder={t("lectures.filter")}
              value={query}
              onChange={setQuery}
            />
            {list.pending && !schedule ? (
              <Skeleton count={3} />
            ) : (
              <ExamRows
                schedule={schedule}
                query={query}
                search={search}
                selection={selection}
                choose={(key, examTerm) => {
                  setEntering(key);
                  openExam(key, examTerm);
                }}
              />
            )}
          </nav>
          <div
            className={`myExamDetails${exam && entering === exam.key ? " entering" : ""}`}
            onAnimationEnd={(event) => {
              if (event.target === event.currentTarget) setEntering(null);
            }}
          >
            <TitleRow className="myExamHeader">
              {exam && (
                <>
                  <h1>{exam.title || exam.code}</h1>
                  <small>
                    {exam.code} · {exam.term.replace("-", " ")} ·{" "}
                    {examKindLabel(exam)}
                  </small>
                  <span className="titleRowSpacer" />
                  {courseId && (
                    <>
                      <PlaceButton
                        icon={BookOpen}
                        label={t("common.lectures")}
                        title={t("courses.openInLectures")}
                        open={() => openLecture(courseId)}
                      />
                      {openPastExams && (
                        <PlaceButton
                          icon={Files}
                          label={t("examShare.title")}
                          title={t("examShare.openCourse")}
                          open={() => openPastExams(courseId)}
                        />
                      )}
                    </>
                  )}
                </>
              )}
            </TitleRow>
            {exam ? (
              <ExamEditor
                key={exam.key}
                exam={exam}
                onRemoved={() => setSelection(null)}
              />
            ) : (
              <EmptyState icon={CalendarClock}>
                {t("lectures.selectAnExamToEdit")}
              </EmptyState>
            )}
          </div>
        </Workspace>
      </ExamChrome.Provider>
    </section>
  );
}

function ExamRows({
  schedule,
  query,
  search,
  selection,
  choose,
}: {
  schedule?: LectureList;
  query: string;
  search?: LectureSearch;
  selection: ExamEntry | null;
  choose: (key: string, term: string) => void;
}) {
  const [showEnded, setShowEnded] = useState(false);
  const examKey = selection?.key;
  const needle = query.trim().toLowerCase();
  const byKey = new Map(
    (schedule?.exams ?? []).map((exam) => [exam.key, exam]),
  );
  const groups = schedule?.examGroups;
  // Core's groups in their order: exams to come, exam-week classes to come,
  // then what is over, the latest first.
  const pick = (keys: string[] | undefined) =>
    (keys ?? []).flatMap((key) => {
      const exam = byKey.get(key);
      const shown =
        exam &&
        (needle
          ? Boolean(search?.examKeys.includes(exam.key))
          : Boolean(exam.courseId) || exam.key === examKey);
      return shown ? [exam] : [];
    });
  const upcoming = pick(groups?.upcomingKeys);
  // Classes the timetable lists in exam week are not exams.
  const classes = pick(groups?.classKeys);
  const ended = pick(groups?.endedKeys);
  // An ended exam opened from elsewhere unfolds its group once, so the
  // selected row shows; the person can fold it again.
  const [unfoldedFor, setUnfoldedFor] = useState<number | undefined>(undefined);
  if (
    selection &&
    selection.request !== unfoldedFor &&
    ended.some((exam) => exam.key === selection.key)
  ) {
    setUnfoldedFor(selection.request);
    setShowEnded(true);
  }
  // A search shows every match.
  const endedOpen = showEnded || Boolean(needle);
  const row = (exam: LectureList["exams"][number]) => (
    <button
      type="button"
      key={exam.key}
      className={`lectureRow exam${exam.kind === "class" ? " examWeekClass" : ""}${examKey === exam.key ? " selected" : ""}`}
      aria-current={examKey === exam.key ? "true" : undefined}
      style={{ "--course": exam.color } as React.CSSProperties}
      onClick={() => choose(exam.key, exam.term)}
    >
      <b>{exam.title || exam.code}</b>
      <small>
        {exam.code} · {shownDate(exam.date)}
        {exam.startTime && exam.endTime
          ? ` · ${exam.startTime}–${exam.endTime}`
          : ""}
      </small>
      <small>
        {exam.kind === "quiz" ? `${t("common.quiz")} · ` : ""}
        {exam.origin === "session"
          ? t("exam.markedOnTheCalendar")
          : exam.courseId
            ? t("lectures.linked")
            : t("common.notLinked")}
        {exam.status === "cancelled" ? ` · ${t("exam.status.cancelled")}` : ""}
      </small>
      {exam.conflict && (
        <small className="examConflictTag">{examConflictLabel(exam)}</small>
      )}
    </button>
  );
  const nothing = !upcoming.length && !classes.length && !ended.length;
  return (
    <>
      {needle && (
        <div className="myExamScope">
          <small>{t("lectures.searchPublishedExams")}</small>
        </div>
      )}
      {nothing && (
        <EmptyState compact icon={CalendarClock}>
          {t(
            needle
              ? "lectures.noMatchingExams"
              : "lectures.noLinkedExamsThisQuarter",
          )}
        </EmptyState>
      )}
      {upcoming.map(row)}
      {classes.length > 0 && (
        <div className="myExamScope">
          <small>{t("lectures.classesInExamWeek")}</small>
        </div>
      )}
      {classes.map(row)}
      {ended.length > 0 && (
        <div className="dueGroup">
          {needle ? (
            <small>
              {t("lectures.endedExams")} · {ended.length}
            </small>
          ) : (
            <FoldToggle
              open={showEnded}
              onToggle={() => setShowEnded((value) => !value)}
            >
              {t("lectures.endedExams")} · {ended.length}
            </FoldToggle>
          )}
          {endedOpen && ended.map(row)}
        </div>
      )}
    </>
  );
}
