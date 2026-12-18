import { useCallback, useEffect, useState } from "react";
import { notify } from "../../components/notifications/notify";
import { lookup, t } from "../../i18n";
import { desktopBridge } from "../../platform/native";
import { errorCode } from "../../platform/native-error";
import type {
  IdentityAction,
  IdentityAnswer,
  IdentityStatus,
  ReviewAction,
  ReviewAnswer,
} from "../../generated/persistence";

/** Runs one Core review action. A failure goes to the toast and answers
 * `undefined`; a cancelled owner check says nothing. */
export async function reviewCall(
  action: ReviewAction,
): Promise<ReviewAnswer | undefined> {
  try {
    const run = desktopBridge?.courseReviews;
    if (!run) throw new Error(t("error.unavailable"));
    return await run(action);
  } catch (error) {
    if (errorCode(error) !== "cancelled") notify.error(error);
    return undefined;
  }
}

/** As `reviewCall`, for the anonymous identity. */
export async function identityCall(
  action: IdentityAction,
): Promise<IdentityAnswer | undefined> {
  try {
    const run = desktopBridge?.identity;
    if (!run) throw new Error(t("error.unavailable"));
    return await run(action);
  } catch (error) {
    if (errorCode(error) !== "cancelled") notify.error(error);
    return undefined;
  }
}

/** This device's identity as Core reports it, read when `active` turns on;
 * `refresh` reads it again. */
export function useIdentityStatus(active: boolean) {
  const [status, setStatus] = useState<IdentityStatus>();
  const refresh = useCallback(async () => {
    const answer = await identityCall({ kind: "status" });
    if (answer?.kind === "status") setStatus(answer.status);
  }, []);
  useEffect(() => {
    if (active) void refresh();
  }, [active, refresh]);
  return { status, setStatus, refresh };
}

/** A tag's label from the shared catalog. A tag this build does not know
 * shows its id. */
export const tagLabel = (tag: string) =>
  lookup(`courseReviews.tag.${tag}`) ?? tag;
export const rowLabel = (row: string) =>
  lookup(`courseReviews.row.${row}`) ?? row;
/** A report or return reason's label. */
export const reasonLabel = (reason: string) =>
  lookup(`courseReviews.reason.${reason}`) ?? reason;
