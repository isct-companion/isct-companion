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
  TagDetail,
  TeacherBlock,
  YearCount,
} from "../../generated/persistence";

/** Runs one Core review action. A failure goes to the toast, or to `failed`
 * in a dialog, which holds toasts back, and answers `undefined`; a cancelled
 * owner check says nothing. */
export async function reviewCall(
  action: ReviewAction,
  failed: (error: unknown) => void = notify.error,
): Promise<ReviewAnswer | undefined> {
  try {
    const run = desktopBridge?.courseReviews;
    if (!run) throw new Error(t("error.unavailable"));
    return await run(action);
  } catch (error) {
    if (errorCode(error) !== "cancelled") failed(error);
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

/** A block's teachers, or that none was named. */
export const teacherLabel = (block: TeacherBlock) =>
  block.teachers.join("・") || t("courseReviews.noTeacher");

/** Who said it: the count of each year, newest first as Core sends them. */
export const yearText = (years: YearCount[]) =>
  years
    .map(({ year, count }) =>
      year === null
        ? t("courseReviews.noYearCount", { count })
        : t("courseReviews.yearCount", { year, count }),
    )
    .join(" · ");

/** A report's length, or something allowed in the exam, with its
 * count. */
export function detailText(detail: TagDetail) {
  if (detail.kind === "bring") return `${tagLabel(detail.tag)} ${detail.count}`;
  const { report, unit, low, high } = detail;
  const kind = t(`courseReviews.report.${report}`);
  // Answers without a lower and without an upper end say no length together.
  if (low === null && high === null) return `${kind} ${detail.count}`;
  const range =
    low === null
      ? t("courseReviews.range.to", { high })
      : high === null
        ? t("courseReviews.range.from", { low })
        : low === high
          ? String(low)
          : t("courseReviews.range.between", { low, high });
  return `${kind} ${t(`courseReviews.unit.${unit}`, { range })} ${detail.count}`;
}

/** A report or return reason's label. */
export const reasonLabel = (reason: string) =>
  lookup(`courseReviews.reason.${reason}`) ?? reason;
