import { TriangleAlert } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Alert, Button, Group, Modal, Stack, Tag, Text } from "./ui";
import { ConflictChoice } from "./ConflictChoice";
import { confirmAction } from "./confirm";
import { useSubmissionGuard } from "./use-submission-guard";
import type {
  ReviewLesson,
  SessionDecision,
  SessionField,
  SessionIssue,
  SessionMark,
  SessionReview,
} from "../generated/persistence";
import { t, type MessageKey } from "../i18n";
import { formatDay } from "../lib/civil-date";
import { useScheduleQuery } from "../platform/core-query";
import { errorCode } from "../platform/native-error";
import { workspaceActions } from "../store/workspace";

const issueText = {
  fields: "sessionReview.fields",
  missing: "sessionReview.missing",
  occupied: "sessionReview.occupied",
  ambiguous: "sessionReview.ambiguous",
} as const satisfies Record<SessionIssue, MessageKey>;

const fieldLabel = {
  when: "sessionReview.time",
  room: "common.room",
  mark: "sessionReview.kind",
  title: "courses.title",
  exam: "common.exam",
} as const satisfies Record<SessionField, MessageKey>;

const markLabel = {
  class: "sessionReview.class",
  exam: "common.exam",
  quiz: "common.quiz",
  cancelled: "common.noClass",
} as const satisfies Record<SessionMark, MessageKey>;

const fieldValue = (field: SessionField, value: string | null) =>
  !value
    ? t("courses.none")
    : field === "mark"
      ? t(markLabel[value as SessionMark])
      : value;

const lessonText = (lesson: ReviewLesson, locale: string) =>
  [
    `${formatDay(lesson.date, locale, { weekday: "short" })} ${lesson.startTime}–${lesson.endTime}`,
    lesson.room,
    lesson.mark !== "class" && t(markLabel[lesson.mark]),
  ]
    .filter(Boolean)
    .join(" · ");

const sameLesson = (a: ReviewLesson, b: ReviewLesson | null) =>
  a.date === b?.date && a.startTime === b.startTime && a.endTime === b.endTime;

/** The class changes that wait for the person, for a page that shows or
 * makes them: a line to place while any waits, the dialog that settles them,
 * and `open` for the one a timetable block names. */
export function useSessionReviews(enabled: boolean, locale: string) {
  const waiting = useScheduleQuery<SessionReview[]>(
    { kind: "sessionReviews" },
    enabled,
  );
  // The review being decided: one a block opened by its id, or the list.
  const [reviewing, setReviewing] = useState<{ id?: string }>();
  const close = useCallback(() => setReviewing(undefined), []);
  const reviews = waiting.value;
  return {
    open: (id: string) => setReviewing({ id }),
    notice: reviews?.length ? (
      <SessionReviewNotice
        count={reviews.length}
        open={() => setReviewing({})}
      />
    ) : undefined,
    dialog: reviewing && reviews && (
      <SessionReviewDialog
        reviews={reviews}
        opened={reviewing.id}
        locale={locale}
        pending={waiting.pending}
        close={close}
      />
    ),
  };
}

/** The line while class changes wait for the person; it leaves with the
 * last of them, so it has no close button. */
function SessionReviewNotice({
  count,
  open,
}: {
  count: number;
  open: () => void;
}) {
  return (
    <Alert
      role="status"
      tone="warn"
      icon={<TriangleAlert size={18} strokeWidth={1.75} />}
      title={t("sessionReview.waiting", { count })}
      end={
        <Button variant="default" onClick={open}>
          {t("sessionReview.open")}
        </Button>
      }
    />
  );
}

/** The changes that wait, and the one chosen. `opened` names the review a
 * timetable block opened; the dialog then closes once that one is settled. */
function SessionReviewDialog({
  reviews,
  opened,
  locale,
  pending,
  close,
}: {
  reviews: SessionReview[];
  opened?: string;
  locale: string;
  /** The list is being read again: what it shows may be settled already. */
  pending: boolean;
  close: () => void;
}) {
  const [chosen, setChosen] = useState(
    opened ?? (reviews.length === 1 ? reviews[0]!.id : undefined),
  );
  const [changed, setChanged] = useState(false);
  const { busy: saving, error, run } = useSubmissionGuard();
  const busy = saving || pending;
  const review = reviews.find((row) => row.id === chosen);
  const finished =
    !busy && (!reviews.length || (opened !== undefined && !review));
  useEffect(() => {
    if (finished) close();
  }, [finished, close]);
  if (finished) return null;
  const decide = (row: SessionReview, decision: SessionDecision) =>
    void run(async () => {
      setChanged(false);
      try {
        await workspaceActions.mutate({
          kind: "decideSession",
          review: row.id,
          version: row.version,
          decision,
        });
      } catch (error) {
        // Settled or changed since it was shown: a refused write has every
        // view read again, and the person is asked again.
        if (errorCode(error) !== "conflict") throw error;
        setChanged(true);
      }
    });
  return (
    <Modal
      opened
      onClose={() => !saving && close()}
      closeOnClickOutside={!saving}
      closeOnEscape={!saving}
      title={review?.title ?? t("sessionReview.title")}
      size="md"
    >
      <Stack aria-busy={busy}>
        {changed && (
          <Text role="status" fw={600}>
            {t("sessionReview.changed")}
          </Text>
        )}
        {review ? (
          <ReviewDetail
            key={review.id}
            review={review}
            locale={locale}
            busy={busy}
            decide={(decision) => decide(review, decision)}
            back={
              opened === undefined && reviews.length > 1
                ? () => setChosen(undefined)
                : undefined
            }
          />
        ) : (
          reviews.map((row) => (
            <Group key={row.id} justify="space-between" wrap="nowrap">
              <div>
                <Text fw={600}>{row.title}</Text>
                <Text size="sm">{lessonText(row.changed, locale)}</Text>
              </div>
              <Button variant="default" onClick={() => setChosen(row.id)}>
                {t("sessionReview.open")}
              </Button>
            </Group>
          ))
        )}
        {error && (
          <p className="formError" role="alert">
            {error}
          </p>
        )}
      </Stack>
    </Modal>
  );
}

function ReviewDetail({
  review,
  locale,
  busy,
  decide,
  back,
}: {
  review: SessionReview;
  locale: string;
  busy: boolean;
  decide: (decision: SessionDecision) => void;
  back?: () => void;
}) {
  const mine = lessonText(review.changed, locale);
  const discard = async () => {
    const agreed = await confirmAction(
      t("sessionReview.discardBody", { value: mine }),
      t("sessionReview.discard"),
      { title: t("sessionReview.discardTitle") },
    );
    if (agreed) decide({ kind: "discard" });
  };
  return (
    <Stack>
      <Text>{t(issueText[review.issue])}</Text>
      {review.issue === "fields" ? (
        <>
          <Text size="sm">{lessonText(review.changed, locale)}</Text>
          {review.fields.map((row) => (
            <ConflictChoice
              key={row.field}
              label={t(fieldLabel[row.field])}
              mine={fieldValue(row.field, row.mine)}
              published={fieldValue(row.field, row.current)}
              busy={busy}
              onKeep={() => decide({ kind: "keep", field: row.field })}
              onFollow={() => decide({ kind: "follow", field: row.field })}
            />
          ))}
        </>
      ) : (
        <>
          <div>
            <Text size="sm">{t("exam.yourEditValue", { value: mine })}</Text>
            {review.current && (
              <Text size="sm">
                {t("sessionReview.now", {
                  value: lessonText(review.current, locale),
                })}
              </Text>
            )}
          </div>
          {review.candidates.length > 0 && (
            <Stack gap="space-3">
              <Text fw={600}>{t("sessionReview.whichClass")}</Text>
              {review.candidates.map((lesson) => (
                <Button
                  key={`${lesson.date} ${lesson.startTime} ${lesson.endTime}`}
                  variant="default"
                  disabled={busy}
                  onClick={() =>
                    decide({
                      kind: "attach",
                      date: lesson.date,
                      startTime: lesson.startTime,
                      endTime: lesson.endTime,
                    })
                  }
                >
                  {lessonText(lesson, locale)}
                  {sameLesson(lesson, review.suggested) && (
                    <Tag>{t("sessionReview.nearest")}</Tag>
                  )}
                </Button>
              ))}
            </Stack>
          )}
          {review.canKeepAsOwn && (
            <Button
              variant="default"
              disabled={busy}
              onClick={() => decide({ kind: "personal" })}
            >
              {t("sessionReview.keepAsOwn")}
            </Button>
          )}
          <Button
            variant="subtle"
            color="red"
            disabled={busy}
            onClick={() => void discard()}
          >
            {t("sessionReview.discard")}
          </Button>
        </>
      )}
      {back && (
        <Group>
          <Button variant="subtle" disabled={busy} onClick={back}>
            {t("common.back")}
          </Button>
        </Group>
      )}
    </Stack>
  );
}
