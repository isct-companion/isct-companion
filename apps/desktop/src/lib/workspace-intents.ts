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

/** An editable read carries Core's baseline for the actual stored row. */
export function editedRow(row: {
  id: string;
  editVersion?: string;
}): EditedRow {
  if (!row.editVersion) throw new Error("Editable record has no Core version");
  return { id: row.id, version: row.editVersion };
}
