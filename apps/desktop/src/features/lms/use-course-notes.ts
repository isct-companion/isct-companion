import type { LocalFile } from "../../generated/persistence";
import { errorText } from "../../lib/error-text";
import { useCallback, useEffect, useRef, useState } from "react";
import { t } from "../../i18n";
import { notify } from "../../stores/notifications";
import { listNotes, moveNote, saveNote, type CourseFolder } from "./files";
import type { OpenedContent } from "./reading-state";

/** A course section notes are kept under. */
type NoteSection = { id: number; title: string };

export function useCourseNotes(
  courseId: string,
  sections: NoteSection[],
  active: boolean,
  open: (content: OpenedContent) => void,
) {
  const [notes, setNotes] = useState<LocalFile[]>([]);
  const [noteError, setNoteError] = useState("");
  const noteCreation = useRef(false);
  const [creatingNote, setCreatingNote] = useState(false);
  const refreshNotes = useCallback(
    () =>
      void listNotes(
        courseId,
        sections.map((s) => `section-${s.id}`),
      )
        .then((value) =>
          setNotes(value.sort((a, b) => a.id.localeCompare(b.id))),
        )
        .catch((error) => setNoteError(errorText(error))),
    [courseId, sections],
  );
  useEffect(() => {
    if (!active) return;
    refreshNotes();
    window.addEventListener("course-storage-changed", refreshNotes);
    return () =>
      window.removeEventListener("course-storage-changed", refreshNotes);
  }, [active, refreshNotes]);
  /** Says that a note is gone; Undo puts it back and opens it. */
  const noteDeleted = (note: OpenedContent) => {
    refreshNotes();
    notify.undoable(
      t("lms.noteDeleted"),
      () =>
        void moveNote({ courseId, section: note.section! }, note.id, true).then(
          () => {
            refreshNotes();
            open(note);
          },
          notify.error,
        ),
    );
  };
  const newNote = async (section: NoteSection) => {
    if (noteCreation.current) return;
    noteCreation.current = true;
    setCreatingNote(true);
    setNoteError("");
    const context: CourseFolder = {
      courseId,
      section: `section-${section.id}`,
    };
    try {
      const existing = (await listNotes(courseId, [context.section])).sort(
        (a, b) => a.id.localeCompare(b.id),
      )[0];
      let id = existing?.id;
      if (!existing)
        id = (
          await saveNote(
            context,
            "",
            `# ${section.title}

`,
          )
        ).id;
      refreshNotes();
      open({
        id: id!,
        title: existing?.name.trim() || `${section.title} · ${t("lms.note")}`,
        kind: "note",
        section: context.section,
      });
    } catch (error) {
      setNoteError(errorText(error));
    } finally {
      noteCreation.current = false;
      setCreatingNote(false);
    }
  };

  return {
    notes,
    noteError,
    noteDeleted,
    creatingNote,
    refreshNotes,
    newNote,
  };
}
