import { errorText } from "../../lib/error-text";
import { downloadLimit } from "../../lib/course-file-policy";
import { formatJst } from "../../lib/civil-date";
import { ExamCards } from "../../components/exams/ExamCards";
import { useResizeObserver } from "usehooks-ts";
import { LmsHeader } from "./LmsHeader";
import { LessonRail, SectionTabs } from "./LmsOutlineNav";
import { LmsReader } from "./LmsReader";
import { LmsSection } from "./LmsSection";
import { useCourseView } from "./useCourseView";
import { ResizableWorkspace } from "../../components/ResizableWorkspace";
import { type OpenedContent } from "./reading-state";
import { useCourseNotes } from "./useCourseNotes";
import type { LinkedFolders } from "./RichContent";
import { openedPost } from "./ForumActivity";
import { FolderRow } from "./FolderRow";
import "./lms.css";
import {
  lazy,
  Suspense,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import type { Assignment, Course, Workspace } from "../../lib/model";
import { t } from "../../i18n";
import { detectPlatform } from "../../platform/capabilities";
import type { PageProgress } from "../../platform/sync";
import type { CustomDeadlineActions } from "../../components/assignments/custom-deadlines";
import { listsAsFolder } from "../../lib/file-types";
import { withRecords } from "../../platform/records";
import { moveNote } from "./files";
import {
  useOutlineReadingState,
  useOutlineReading,
  useOutlineEntrance,
  type Section,
} from "./useOutlineReading";
import { resourceFile, useLmsReader } from "./useLmsReader";
import { LmsAssignmentCard } from "./LmsAssignmentCard";
import {
  ClassDatePicker,
  LessonDatesDialog,
  lessonEdits,
  type EditLessons,
} from "./LessonDates";

const FilePopover = lazy(() =>
  import("./FilePreview").then((m) => ({ default: m.FilePopover })),
);

export type CourseEntry = {
  /** Null opens the all-quarter archive. Omitted uses the course’s own quarter. */
  term?: string | null;
  courseId: string;
  request: number;
  date?: string;
  startTime?: string;
  endTime?: string;
  assignmentId?: string;
};

export function LmsWorkspaceBody({
  course,
  data,
  entry,
  active,
  schoolWebAvailable,
  refresh,
  progress,
  updatedAt,
  editLessons,
  headerStart,
  openPastExams,
  restoreTimetable,
  openWeb,
  openAccounts,
  deadlines,
}: {
  course: Course;
  data: Workspace;
  entry: CourseEntry;
  active: boolean;
  schoolWebAvailable: boolean;
  headerStart?: ReactNode;
  openPastExams?: () => void;
  restoreTimetable?: () => void;
  /** Opens a school page on the Web page. */
  openWeb?: (url: string) => void;
  openAccounts?: () => void;
  /** Asks Core to refresh this course now (`Refresh { course }`). */
  refresh?: () => void;
  /** Core's runs for this course; null while nothing reads it. */
  progress?: PageProgress;
  /** When this course's content was last read completely. */
  updatedAt?: string | null;
  /** Sends a change to which lesson each class is, confirmed with Undo. */
  editLessons?: EditLessons;
  /** The person's own deadlines; absent where nothing may change. */
  deadlines?: CustomDeadlineActions;
}) {
  const key = `${data.deviceId}:${course.id}`;
  const outlineState = useOutlineReadingState(key);
  const {
    saved,
    expanded,
    setExpanded,
    readingSection,
    query,
    setQuery,
    outline,
  } = outlineState;
  const [opened, setOpened] = useState<OpenedContent | undefined>(
    saved?.opened,
  );
  const [openFolders, setOpenFolders] = useState<string[]>([]);
  /** Items Core answered as a ZIP though their address did not say so. */
  const [archiveItems, setArchiveItems] = useState<string[]>([]);
  const [openDetails, setOpenDetails] = useState<string[]>([]);
  const flip = (list: string[], id: string) =>
    list.includes(id) ? list.filter((item) => item !== id) : [...list, id];
  const [original, setOriginal] = useState(false);
  // Outline and viewer take turns when the workspace pane is narrow. A saved
  // reader restored into a narrow pane starts on the viewer, not hidden.
  const [viewing, setViewing] = useState(Boolean(saved?.opened));
  const workspaceRef = useRef<HTMLDivElement>(null!);
  const workspaceSize = useResizeObserver({ ref: workspaceRef });
  const narrow =
    (workspaceSize.width ?? 0) > 0 && (workspaceSize.width ?? 0) < 640;
  const readerOnly = narrow && viewing;
  const viewerActive = active && (!narrow || viewing);

  const limit = downloadLimit(data.settings);
  /** Assignment workspaces are a desktop feature (folders, VS Code). */
  const workspaces = detectPlatform() === "native-desktop";
  const view = useCourseView(course, data, { active, original, query });
  const {
    now: timelineNow,
    courseDetail,
    materials,
    assignments,
    assignmentsIn,
    shownAssignments,
    details,
    content,
    contentRead,
    sections,
    lessons,
    taskView,
    pendingAssignmentIds,
    searching,
    hits,
  } = view;
  const syllabus = courseDetail?.syllabusUrl;
  const lmsPage = courseDetail?.lmsUrl;
  // Exams first; the timetable's exam-week classes follow as their own group.
  const courseExams = [
    ...(courseDetail?.exams ?? []),
    ...(courseDetail?.examClasses ?? []),
  ];
  // The course's own syllabus reads as it is now: Core's address follows the
  // content language and its title the UI language. What was saved when it
  // opened is only the fallback until the course detail arrives.
  const shown =
    opened?.id === "syllabus"
      ? { ...opened, title: t("common.syllabus"), url: syllabus ?? opened.url }
      : opened;
  const announcement = openedPost(sections, opened);
  const classAt = content?.classAt ?? undefined;
  /** The lesson the course is at, for marking rows of schedule tables. */
  const atIndex = lessons.findIndex(
    (lesson) => lesson.section === content?.currentSection,
  );
  const at = lessons[atIndex];
  const reading = useOutlineReading(
    outlineState,
    sections,
    lessons,
    at,
    opened,
  );
  const {
    pinned,
    paged,
    shownId,
    lessonId,
    rail,
    goLesson,
    revealAssignment,
    recordPosition,
    followScroll,
    restAfterScroll,
  } = reading;
  const locale = data.settings.locale;
  const edits =
    editLessons && content
      ? lessonEdits(course.id, content, locale, editLessons)
      : undefined;
  const [aligning, setAligning] = useState(false);
  const [picking, setPicking] = useState<Section | null>(null);
  /** The shortcut: this lesson is the class `classAt` names. */
  const markThisClass = (sectionId: number) => {
    const lesson = lessons.find((l) => l.id === sectionId);
    if (edits && classAt && lesson) edits.set(classAt, sectionId, lesson);
  };
  const lessonActions = (lesson: Section) =>
    edits
      ? [
          ...(classAt
            ? [
                {
                  label: t("course.makeThisTheDayClass", {
                    day: formatJst(classAt, locale, {
                      date: true,
                      weekday: "short",
                    }),
                  }),
                  run: () => markThisClass(lesson.id),
                },
              ]
            : []),
          {
            label: t("lessonDates.chooseClassDate"),
            run: () => setPicking(lesson),
          },
        ]
      : [];
  const pendingIn = (section: Section) =>
    section.assignmentIds.some((id) => pendingAssignmentIds.has(id));
  // Assignments outside any section get one rail entry of their own.
  const otherAssignments = assignmentsIn(content?.otherAssignmentIds ?? []);
  const hasActivities = otherAssignments.length > 0;
  const nothingFound = Boolean(
    hits && !hits.sections.size && !hits.assignments.size,
  );
  const reader = useLmsReader({
    data,
    query,
    outline,
    recordPosition,
    setOpened,
    setViewing,
    revealAssignment,
    openWeb,
    setArchiveItems,
    setOpenFolders,
    opened,
    materials,
    content,
    sections,
    original,
  });
  const {
    open,
    openPage,
    materialAt,
    openLink,
    fileMenu,
    closeFileMenu,
    material,
    materialBody,
  } = reader;
  // Notes are listed again only when the sections change, not with every
  // answer Core gives as the clock moves.
  const noteKey = sections.map((s) => `${s.id}:${s.title}`).join("\n");
  const noteSections = useMemo(
    () => sections.map(({ id, title }) => ({ id, title })),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [noteKey],
  );
  const courseNotes = useCourseNotes(course.id, noteSections, active, open);
  const { noteError, setNoteError, deletedNote, setDeletedNote, refreshNotes } =
    courseNotes;
  /**
   * A link in course text that is an LMS ZIP (its own address, or the file of
   * the resource it points at) is that ZIP's folder row, in place of its card.
   */
  const linkedFolders: LinkedFolders = {
    of: (url, lmsFile) => {
      const zip = lmsFile ? url : resourceFile(materialAt(url));
      return zip && listsAsFolder(zip) ? zip : undefined;
    },
    render: (url, title) => (
      <FolderRow
        title={title}
        url={url}
        archive
        courseId={course.id}
        limit={limit}
        openFile={(fileUrl, name, anchor) => openLink(fileUrl, name, anchor)}
        openPage={(page) => openPage(page, title)}
      />
    ),
  };
  useOutlineEntrance({
    key,
    deviceId: data.deviceId,
    state: outlineState,
    reading,
    contentRead,
    entry,
    assignments,
    sections,
    lessons,
    at,
    opened,
    setOpenDetails,
    setViewing,
  });
  const toggle = (id: string) =>
    setExpanded((previous) =>
      previous.includes(id)
        ? previous.filter((item) => item !== id)
        : [...previous, id],
    );
  const assignmentContent = (a: Assignment) => {
    const detail = details.get(a.id);
    const assignmentState = taskView?.states?.[a.id] ?? detail?.state;
    const availability =
      taskView?.handInAvailability?.[a.id] ?? detail?.handInAvailability;
    const deadline = detail?.deadline ?? taskView?.deadlines?.[a.id];
    const showBody = openDetails.includes(a.id) || Boolean(query.trim());
    return (
      <LmsAssignmentCard
        key={a.id}
        assignment={a}
        detail={detail}
        assignmentState={assignmentState}
        availability={availability}
        deadline={deadline}
        original={original}
        showBody={showBody}
        query={query}
        toggleDetails={() => setOpenDetails((list) => flip(list, a.id))}
        locale={data.settings.locale}
        open={open}
        openLink={openLink}
        linkedFolders={linkedFolders}
        workspaces={workspaces}
        deadlines={deadlines}
      />
    );
  };

  return (
    <div
      className={`lmsWorkspace${narrow ? " narrowReader" : ""}${opened ? " hasViewer" : ""}${viewing ? " viewing" : ""}`}
    >
      <div className="lmsWorkspaceBody" ref={workspaceRef}>
        <ResizableWorkspace
          id={`reading-${course.id}`}
          enabled={!narrow && Boolean(opened)}
          firstSize="44%"
          firstMin={220}
          secondMin={260}
        >
          <aside className="lmsOutline">
            <LmsHeader
              course={course}
              entry={entry}
              start={readerOnly ? undefined : headerStart}
              lmsPage={lmsPage}
              syllabus={syllabus}
              opened={opened}
              reader={reader}
              aligning={aligning}
              alignDates={edits && (() => setAligning(true))}
              openPastExams={openPastExams}
              restoreTimetable={restoreTimetable}
              progress={progress}
              refresh={refresh}
              updatedAt={updatedAt}
              now={timelineNow}
              locale={locale}
            />
            {/* The lessons run down the outline's left edge: a narrow
                column of numbers instead of a full-width rail. */}
            <div className="lmsOutlineBody">
              {lessons.length > 0 && !query.trim() && (
                <LessonRail
                  lessons={lessons}
                  atIndex={atIndex}
                  current={paged ? lessonId : undefined}
                  due={pendingIn}
                  actions={lessonActions}
                  goLesson={goLesson}
                  rail={rail}
                />
              )}
              <div className="lmsOutlineMain">
                <div className="lmsOutlineTools">
                  <input
                    aria-label={t("lms.searchCourseContent")}
                    placeholder={t("lms.searchThisCourse")}
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                  />
                  {lessons.length ? null : (
                    <button
                      type="button"
                      onClick={() =>
                        setExpanded(
                          expanded.length
                            ? []
                            : sections.map((s) => `section:${s.id}`),
                        )
                      }
                    >
                      {expanded.length
                        ? t("lms.expandAll")
                        : t("lms.collapseAll")}
                    </button>
                  )}
                  {deadlines && (
                    <button
                      type="button"
                      onClick={() => deadlines.add(course.id)}
                    >
                      + {t("assignments.addAssignment")}
                    </button>
                  )}
                </div>
                {/* Sections without a number (一般, 連絡先 …) and the
                    course's activities: a row of tabs over the outline; the
                    rail beside it holds only the numbered lessons. */}
                {lessons.length > 0 &&
                  !query.trim() &&
                  (pinned.length > 0 || hasActivities) && (
                    <SectionTabs
                      sections={pinned}
                      hasActivities={hasActivities}
                      current={paged ? shownId : undefined}
                      goLesson={goLesson}
                    />
                  )}

                <div
                  className={`lmsOutlineScroll${query ? " searching" : ""}`}
                  ref={outline}
                  onScroll={(event) => {
                    recordPosition(event.currentTarget);
                    followScroll(event.currentTarget);
                    restAfterScroll(event.currentTarget);
                  }}
                >
                  {fileMenu && (
                    <Suspense fallback={null}>
                      <FilePopover
                        key={fileMenu.url}
                        url={fileMenu.url}
                        title={fileMenu.title}
                        courseId={course.id}
                        limit={limit}
                        anchor={fileMenu.anchor}
                        onClose={closeFileMenu}
                        openPage={(page) => openPage(page, fileMenu.title)}
                      />
                    </Suspense>
                  )}
                  {noteError && <p role="alert">{noteError}</p>}
                  {deletedNote && (
                    <div className="lmsNoteUndo" role="status">
                      <span>{t("lms.noteDeleted")}</span>
                      <button
                        type="button"
                        onClick={() => {
                          const note = deletedNote;
                          void moveNote(
                            { courseId: course.id, section: note.section },
                            note.id,
                            true,
                          )
                            .then(() => {
                              setDeletedNote(null);
                              refreshNotes();
                              open({ ...note, kind: "note" });
                            })
                            .catch((error) => setNoteError(errorText(error)));
                        }}
                      >
                        {t("common.undo")}
                      </button>
                    </div>
                  )}
                  {courseExams.length > 0 && (
                    <section
                      className="lmsCourseExams"
                      aria-label={t("common.exams")}
                    >
                      <h2>{t("common.exams")}</h2>
                      <ExamCards exams={courseExams} />
                    </section>
                  )}
                  {!paged && <h2>{t("syncStatus.dataset.courseContent")}</h2>}
                  {sections
                    .filter(
                      (section) => !hits || hits.sections.has(section.section),
                    )
                    .map((section) => {
                      const id = `section:${section.id}`;
                      return (
                        <LmsSection
                          key={section.id}
                          section={section}
                          isOpen={
                            paged || !expanded.includes(id) || Boolean(query)
                          }
                          toggle={() => toggle(id)}
                          paged={paged}
                          reading={readingSection === id}
                          hits={hits}
                          materials={materials}
                          searchText={view.searchText}
                          selected={opened?.id}
                          archiveItems={archiveItems}
                          openFolders={openFolders}
                          toggleFolder={(folder) =>
                            setOpenFolders((list) => flip(list, folder))
                          }
                          courseId={course.id}
                          limit={limit}
                          locale={locale}
                          notes={courseNotes}
                          reader={reader}
                          folders={linkedFolders}
                        >
                          {shownAssignments(section.assignmentIds).map(
                            assignmentContent,
                          )}
                        </LmsSection>
                      );
                    })}
                  {!sections.length && (
                    <p className="lmsQuiet">
                      {t("lms.noCourseContentSyncedYet")}
                    </p>
                  )}
                  {sections.length > 0 && nothingFound && (
                    <p className="lmsQuiet" role="status">
                      {t("lms.nothingInThisCourseMatches", {
                        query: searching,
                      })}
                    </p>
                  )}
                  <div data-page={paged ? "activities" : undefined}>
                    {/* Only assignments outside any section; the rest sit in their lesson. */}
                    {(() => {
                      const loose = shownAssignments(
                        content?.otherAssignmentIds ?? [],
                      );
                      return loose.length ? (
                        <section
                          data-reading-section="assignments"
                          className={`lmsActivityGroup${readingSection === "assignments" ? " reading" : ""}`}
                        >
                          <h2>{t("common.assignments")}</h2>
                          {loose.map(assignmentContent)}
                        </section>
                      ) : null;
                    })()}
                  </div>
                </div>
                {data.settings.lmsBilingualFilter && (
                  <button
                    type="button"
                    className="lmsOriginal"
                    onClick={() => setOriginal((value) => !value)}
                  >
                    {original
                      ? t("lms.usePreferredLanguage")
                      : t("lms.showOriginal")}
                  </button>
                )}
              </div>
            </div>
          </aside>
          {opened && shown && (
            <LmsReader
              opened={opened}
              shown={shown}
              titleStart={readerOnly ? headerStart : undefined}
              viewerActive={viewerActive}
              course={course}
              locale={data.settings.locale}
              announcement={
                announcement && {
                  postedAt: announcement.postedAt,
                  html:
                    (original ? announcement.body.original : null) ??
                    announcement.body.preferred,
                }
              }
              linkedFolders={linkedFolders}
              material={material}
              materialBody={materialBody}
              limit={limit}
              schoolWebAvailable={schoolWebAvailable}
              openAccounts={openAccounts}
              refreshNotes={refreshNotes}
              setDeletedNote={setDeletedNote}
              reader={reader}
            />
          )}
        </ResizableWorkspace>
      </div>
      {edits && content && (
        <>
          <LessonDatesDialog
            opened={aligning}
            onClose={() => setAligning(false)}
            courseId={course.id}
            now={timelineNow}
            edits={edits}
            locale={locale}
          />
          <ClassDatePicker
            lesson={picking}
            onClose={() => setPicking(null)}
            classes={content.classes}
            edits={edits}
            locale={locale}
          />
        </>
      )}
    </div>
  );
}

/** LmsWorkspace with the records it shows (`platform/records`). */
export const LmsWorkspace = withRecords(
  [
    "assignments",
    "courses",
    "materials",
    "memberships",
    "planItems",
    "academicProfile",
    "lmsCourses",
  ],
  LmsWorkspaceBody,
);
