import type { LocalFile } from "../../generated/persistence";
import { errorText } from "../../lib/error-text";
import { useCallback, useEffect, useRef, useState } from "react";
import { t } from "../../i18n";
import { listNotes, saveNote, type CourseFolder } from "./files";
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
  const [deletedNote, setDeletedNote] = useState<{
    id: string;
    section: string;
    title: string;
  } | null>(null);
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
    setNoteError,
    deletedNote,
    setDeletedNote,
    creatingNote,
    refreshNotes,
    newNote,
  };
}
