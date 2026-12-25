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
export const submissionMessages = () => ({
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

export type PreparedHandIn = {
  id: string;
  url: string;
};

export const readHandInLimits = (assignment: string) =>
  invoke<HandInLimits>("hand_in_limits", { assignment });

export const pickHandInFiles = (assignment: string, title: string) =>
  invoke<PreparedHandIn | null>("pick_hand_in_files", {
    assignment,
    title,
    messages: submissionMessages(),
  });

export const beginHandIn = (files: { name: string; bytes: number }[]) =>
  invoke<string>("begin_hand_in", { files });

export const appendHandIn = (
  id: string,
  index: number,
  offset: number,
  bytes: Uint8Array,
) =>
  invoke<void>("append_hand_in", bytes, {
    headers: {
      "x-hand-in-id": id,
      "x-hand-in-index": String(index),
      "x-hand-in-offset": String(offset),
    },
  });

export const finishHandIn = (id: string, assignment: string) =>
  invoke<PreparedHandIn>("finish_hand_in", {
    id,
    assignment,
    messages: submissionMessages(),
  });

export const discardHandIn = (id: string) =>
  invoke<void>("discard_hand_in", { id });

export const cancelHandIn = (id: string) =>
  invoke<void>("cancel_hand_in", { id });

/** Opens a prepared draft upload, or cancels it if the signal aborted meanwhile. */
export function openPreparedHandIn(
  prepared: PreparedHandIn | null | undefined,
  signal: AbortSignal,
  submit: (url: string) => void,
) {
  if (!prepared) return;
  if (signal.aborted) {
    void cancelHandIn(prepared.id).catch(() => undefined);
    return;
  }
  submit(prepared.url);
}

const CHUNK_BYTES = 4 * 1024 * 1024;

/** Stages dropped files in chunks and prepares the LMS draft. Aborting or any
 * failure discards the staged copy; an abort answers `undefined` unless
 * `finishHandIn` already answered a prepared upload for the caller to cancel. */
export async function handInDropped(
  assignment: string,
  files: File[],
  signal: AbortSignal,
  onProgress: (percent: number) => void,
): Promise<PreparedHandIn | undefined> {
  if (signal.aborted) return undefined;
  const totalBytes = files.reduce((sum, file) => sum + file.size, 0);
  let sentBytes = 0;
  const id = await beginHandIn(
    files.map((file) => ({ name: file.name, bytes: file.size })),
  );
  try {
    for (let index = 0; index < files.length; index++) {
      const file = files[index];
      let offset = 0;
      while (offset < file.size) {
        signal.throwIfAborted();
        let buffer: ArrayBuffer;
        try {
          buffer = await file.slice(offset, offset + CHUNK_BYTES).arrayBuffer();
        } catch {
          throw new Error(t("handIn.fileUnreadable", { file: file.name }));
        }
        if (buffer.byteLength === 0) {
          throw new Error(t("handIn.fileUnreadable", { file: file.name }));
        }
        signal.throwIfAborted();
        await appendHandIn(id, index, offset, new Uint8Array(buffer));
        offset += buffer.byteLength;
        sentBytes += buffer.byteLength;
        if (!signal.aborted) {
          onProgress(
            totalBytes > 0 ? Math.round((sentBytes / totalBytes) * 100) : 100,
          );
        }
      }
    }
    signal.throwIfAborted();
    return await finishHandIn(id, assignment);
  } catch (cause) {
    await discardHandIn(id).catch(() => undefined);
    if (signal.aborted) return undefined;
    throw cause;
  }
}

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
