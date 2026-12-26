import type { HandInAvailability } from "../../generated/persistence";
import { t } from "../../i18n";
import { errorCode, invoke } from "../../platform/native-error";

/** A per-assignment folder (desktop only); see `apps/desktop/src-tauri/src/workspaces.rs`. */
export type AssignmentWorkspace = {
  path: string;
  name: string;
  /** Names directly inside `submit/`. */
  submitFiles: string[];
  zip: boolean;
  zipName: string;
};

/** Core's main action for an assignment: open its LMS page, or upload `submit/` as the draft first. */
export type HandInView = {
  workspace: AssignmentWorkspace | null;
  handIn: HandInAvailability;
};

export const findWorkspace = (assignment: string) =>
  invoke<HandInView>("assignment_workspace", { assignment });

/** The workspace folder was deleted outside the app. */
export const workspaceMissing = (error: unknown) =>
  errorCode(error) === "workspace-folder-missing";

/** An attachment Core could not download into a new workspace. */
export type MissingAttachment = { name: string; reason: string };

/**
 * Core downloads the attachments, writes `ASSIGNMENT.md` and creates the
 * folder once; attachments it could not fetch come back as `missing`.
 */
export const createWorkspace = (assignment: string) =>
  invoke<{ workspace: AssignmentWorkspace; missing: MissingAttachment[] }>(
    "create_assignment_workspace",
    { assignment },
  );

export const openWorkspace = (path: string, target: "finder" | "vscode") =>
  invoke<void>("open_workspace", { path, target });
export const setWorkspaceSubmission = (
  path: string,
  zip: boolean,
  zipName: string,
) =>
  invoke<AssignmentWorkspace>("set_workspace_submission", {
    path,
    zip,
    zipName,
  });
const submissionMessages = () => ({
  waiting: t("failure.preparingYourLMSUpload"),
  queued: t("failure.filesSentToTheUpload"),
  failed: t("failure.theUploadAreaIsNot"),
  refused: t("failure.handInRefused"),
  tooManyFiles: t("failure.handInTooManyFiles"),
  fileTooLarge: t("failure.handInFileTooLarge"),
});

export type HandInLimits = {
  maxFiles: number;
  maxFileBytes: number;
  fileTypes: string[];
};

export const readHandInLimits = (assignment: string) =>
  invoke<HandInLimits>("hand_in_limits", { assignment });

/** Files chosen in the system dialog, on their way to the LMS draft: the page
 * to open, or null when none were chosen. */
export const pickHandInFiles = (assignment: string) =>
  invoke<string | null>("pick_hand_in_files", {
    assignment,
    title: t("handIn.chooseFiles"),
    messages: submissionMessages(),
  });

/** The same for the files just dropped, whose paths the shell keeps. */
export const dropHandInFiles = (assignment: string) =>
  invoke<string>("drop_hand_in_files", {
    assignment,
    messages: submissionMessages(),
  });

/** Queue these files for the assignment's official draft upload area. */
export const prepareSubmission = (path: string, assignment: string) =>
  invoke<{ workspace: AssignmentWorkspace; url: string }>(
    "prepare_workspace_submission",
    {
      path,
      assignment,
      messages: submissionMessages(),
    },
  );
export const deleteWorkspace = (path: string) =>
  invoke<void>("delete_workspace", { path });
