import type {
  SavedSecret,
  SchoolAuthProfile,
  SchoolConnectOutcome,
  SchoolCredentialStatus,
  SchoolCredentials,
  SchoolOtpCode,
  SchoolSessionSnapshot,
  SchoolSessionState,
} from "../../generated/persistence";

import {
  quietly,
  requireString,
  subscribe,
  type BridgeCommands,
  type ListenNative,
} from "./helpers";

const SCHOOL_SESSION_STATES = {
  "not-configured": true,
  normal: true,
  "signing-in": true,
  refused: true,
  "needs-web": true,
  unavailable: true,
} satisfies Record<SchoolSessionState, true>;

const isSchoolSessionState = (value: unknown) =>
  typeof value === "string" && Object.hasOwn(SCHOOL_SESSION_STATES, value);

const isSchoolSessionSnapshot = (
  value: unknown,
): value is SchoolSessionSnapshot => {
  if (!value || typeof value !== "object") return false;
  const { revision, profiles } = value as Partial<SchoolSessionSnapshot>;
  return (
    Number.isSafeInteger(revision) &&
    (revision as number) >= 0 &&
    Boolean(profiles) &&
    Array.isArray(profiles?.science?.presentation?.recovery) &&
    Array.isArray(profiles?.tokyoTech?.presentation?.recovery) &&
    isSchoolSessionState(profiles?.science?.state) &&
    isSchoolSessionState(profiles?.tokyoTech?.state)
  );
};
export interface SchoolSessionBridge {
  schoolCredentialStatus(): Promise<SchoolCredentialStatus>;
  /** Signs in with the entered credentials; saves them only when the school
   * accepts them. */
  connectSchool(
    profile: SchoolAuthProfile,
    credentials: SchoolCredentials,
  ): Promise<SchoolConnectOutcome>;
  deleteSchoolCredentials(profile: SchoolAuthProfile): Promise<boolean>;
  /** A saved secret in plain text, once the system confirmed the device's
   * owner; rejects with `cancelled` when the person closed its prompt. */
  readSavedSecret(secret: SavedSecret): Promise<string>;
  /** Copies a saved secret after the same check, without it reaching the page. */
  copySavedSecret(secret: SavedSecret): Promise<void>;
  /** Copies what the page already shows. It leaves the clipboard at
   * `expiresAt` (Unix seconds), or after Core's time for a secret. */
  copyShownSecret(secret: string, expiresAt?: number): Promise<void>;
  /** The window was closed or minimized: hide what is shown. */
  onSavedSecretsHidden(callback: () => void): () => void;
  /** Copies the OTP setup being typed, once Core accepts it as one. */
  copyOtpDraft(otpSetup: string): Promise<void>;
  schoolOtpCode(): Promise<SchoolOtpCode | null>;
  schoolSessionSnapshot(): Promise<SchoolSessionSnapshot>;
  /** One foreground sign-in with the saved credentials, read again from the
   * synced store; the credentials themselves do not change. */
  retrySchool(profile: SchoolAuthProfile): Promise<SchoolSessionSnapshot>;
  onSchoolSession(
    callback: (snapshot: SchoolSessionSnapshot) => void,
  ): Promise<() => void> | (() => void);
}

export function schoolSessionCommands(
  { result, invokeCommand, booleanCommand }: BridgeCommands,
  listen: ListenNative,
): SchoolSessionBridge {
  return {
    schoolCredentialStatus: () => result("school_credential_status"),
    connectSchool: (profile, credentials) =>
      result("connect_school", { profile, credentials }),
    deleteSchoolCredentials: (profile) =>
      booleanCommand("delete_school_credentials", { profile }),
    readSavedSecret: async (secret) => {
      const shown = await result<{ secret: unknown }>("read_saved_secret", {
        secret,
      });
      return requireString("read_saved_secret", shown.secret);
    },
    copySavedSecret: (secret) =>
      invokeCommand<void>("copy_saved_secret", { secret }),
    copyShownSecret: (secret, expiresAt) =>
      invokeCommand<void>("copy_shown_secret", { secret, expiresAt }),
    onSavedSecretsHidden: (callback) =>
      subscribe<null>(listen, "saved-secrets-hidden", () => null, callback),
    copyOtpDraft: (otpSetup) =>
      invokeCommand<void>("copy_otp_draft", { otpSetup }),
    schoolOtpCode: () => invokeCommand<SchoolOtpCode | null>("school_otp_code"),
    schoolSessionSnapshot: async () => {
      const snapshot = await invokeCommand("school_session_snapshot");
      if (!isSchoolSessionSnapshot(snapshot))
        throw new Error("school_session_snapshot returned an invalid result.");
      return snapshot;
    },
    retrySchool: async (profile) => {
      const snapshot = await invokeCommand("retry_school", { profile });
      if (!isSchoolSessionSnapshot(snapshot))
        throw new Error("retry_school returned an invalid result.");
      return snapshot;
    },
    onSchoolSession: async (callback) => {
      let disposed = false;
      const unlisten = await listen<unknown>("school-session", (payload) => {
        if (!disposed && isSchoolSessionSnapshot(payload)) callback(payload);
      });
      return () => {
        disposed = true;
        quietly(unlisten);
      };
    },
  };
}
