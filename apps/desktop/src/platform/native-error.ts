import {
  invoke as tauriInvoke,
  type InvokeArgs,
  type InvokeOptions,
} from "@tauri-apps/api/core";
import type { CoreFailure, ErrorCode } from "../generated/persistence";
import { t } from "../i18n";

/** A failure's copy, `error.<code>` in the shared catalogs. Its `detail` is
 * for the log, which native code has already written it to. */
export const failureText = ({ code, params }: CoreFailure) =>
  t(`error.${code}`, params);

/** What a native command rejected with. */
export class NativeError extends Error {
  readonly code: ErrorCode;
  readonly detail: string;

  constructor(failure: CoreFailure) {
    super(failureText(failure));
    this.name = "NativeError";
    this.code = failure.code;
    this.detail = failure.detail;
  }
}

const isFailure = (error: unknown): error is CoreFailure =>
  typeof error === "object" && error !== null && "code" in error;

/** A command rejects with a `CoreFailure`. Anything else comes from Tauri
 * itself (an unknown command, an argument it could not read): a fault in the
 * app, not something to show the person. */
export function nativeError(error: unknown): Error {
  if (error instanceof Error) return error;
  return new NativeError(
    isFailure(error) ? error : { code: "internal", detail: String(error) },
  );
}

/** The code of a rejection, to branch on. */
export const errorCode = (error: unknown): ErrorCode | undefined =>
  error instanceof NativeError ? error.code : undefined;

/** `invoke` whose rejections are `nativeError`s. */
export async function invoke<T>(
  command: string,
  args?: InvokeArgs,
  options?: InvokeOptions,
): Promise<T> {
  try {
    return await tauriInvoke<T>(command, args, options);
  } catch (error) {
    throw nativeError(error);
  }
}
