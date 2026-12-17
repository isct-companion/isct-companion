import type {
  EditedRow,
  CourseBatchChanges as GeneratedCourseBatchChanges,
  WorkspaceCommit as GeneratedWorkspaceCommit,
  WorkspaceIntent as GeneratedWorkspaceIntent,
} from "../generated/persistence";

export type CourseBatchChanges = GeneratedCourseBatchChanges;
export type WorkspaceIntent = GeneratedWorkspaceIntent;
/** A committed intent: what it changed and Core's commit sequence. */
export type CoreWorkspaceCommit = GeneratedWorkspaceCommit;

/** What a form that saves its row whole names it by: the row as it showed it. */
export function editedRow(row: {
  id: string;
  editVersion?: string;
}): EditedRow {
  if (!row.editVersion) throw new Error("Editable record has no Core version");
  return { id: row.id, version: row.editVersion };
}
