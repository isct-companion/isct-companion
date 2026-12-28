import { useEffect, useRef, useState } from "react";
import { MessageSquareText } from "lucide-react";
import {
  Alert,
  Button,
  EmptyState,
  Group,
  Skeleton,
  Tag,
  Text,
} from "../../components/ui";
import { useHiding } from "../../components/saved-secret";
import { confirmAction } from "../../components/confirm";
import { notify } from "../../components/notifications/notify";
import { lookup, t } from "../../i18n";
import type {
  MyReview,
  MyReviews as Mine,
  ReviewState,
} from "../../generated/persistence";
import { NeedIdentity } from "./NeedIdentity";
import { RemovableTag } from "./RemovableTag";
import { ReviewFormDialog, type FormTarget } from "./ReviewFormDialog";
import { reasonLabel, reviewCall, tagLabel } from "./reviews";
import "./course-reviews.css";

const stateTone = (state: ReviewState) =>
  state === "refused" ? "danger" : state === "public" ? "ok" : "neutral";

/** The person's own reviews, after the device's owner check (Core runs it):
 * their state, what was sent back, the tags a model added, edit and delete.
 * Shown in Settings and from the review list. */
export function MyReviews({
  generation = 0,
  ready,
  openSettings,
  changed,
}: {
  generation?: number;
  ready?: boolean;
  openSettings: () => void;
  /** A review was sent again or deleted. */
  changed?: () => void;
}) {
  const [mine, setMine] = useState<Mine>();
  const [asked, setAsked] = useState(false);
  const [form, setForm] = useState<FormTarget>();
  const [busy, setBusy] = useState<string>();
  // Counts the readings and hidings: only the last one's answer shows.
  const seq = useRef(0);
  /** Hidden with the window: only the person opens the list again. */
  const hidden = useRef(false);
  const load = async () => {
    const current = ++seq.current;
    hidden.current = false;
    setAsked(false);
    const answer = await reviewCall({ kind: "mine" });
    if (current !== seq.current) return;
    setAsked(true);
    setMine(answer?.kind === "mine" ? answer.mine : undefined);
  };
  const shown = useHiding(() => {
    seq.current += 1;
    hidden.current = true;
    setMine(undefined);
    setAsked(true);
  });
  // A page come back to reads again; so does a change, unless hidden.
  useEffect(() => {
    hidden.current = false;
  }, []);
  const reload = () => {
    if (!hidden.current) void load();
  };
  useEffect(reload, [generation]);
  const after = () => {
    // Told of a change, the page reads every view again, this one too.
    if (changed) changed();
    else reload();
  };
  const copyCode = async (code: string) => {
    await navigator.clipboard.writeText(code);
    notify.info(t("settings.credentialImport.copied"));
  };
  const dropTag = async (review: MyReview, tag: string) => {
    const { subject } = review.draft;
    setBusy(`${subject}:${tag}`);
    const answer = await reviewCall({ kind: "dropAiTag", subject, tag });
    setBusy(undefined);
    if (answer) after();
  };
  const remove = async (review: MyReview) => {
    if (
      !(await confirmAction(
        t("courseReviews.deleteConfirm"),
        t("courseReviews.delete"),
        {
          title: review.title,
          signal: shown.current.signal,
        },
      ))
    )
      return;
    setBusy(review.draft.subject);
    const answer = await reviewCall({
      kind: "delete",
      subject: review.draft.subject,
    });
    setBusy(undefined);
    if (answer) after();
  };
  // Beside the list, which goes with the window: what is being edited stays.
  const editor = form && (
    <ReviewFormDialog
      target={form}
      ready={ready}
      openSettings={openSettings}
      close={() => setForm(undefined)}
      changed={() => {
        // Closed while it was sent, another form may be open by now.
        setForm((open) => (open === form ? undefined : open));
        after();
      }}
    />
  );
  if (!mine)
    return (
      <>
        {asked ? (
          // The owner check was turned down or failed: ask again on request.
          <EmptyState
            icon={MessageSquareText}
            action={
              <Button variant="default" onClick={() => void load()}>
                {t("common.retry")}
              </Button>
            }
          >
            {t("courseReviews.mineLocked")}
          </EmptyState>
        ) : (
          <Skeleton count={4} />
        )}
        {editor}
      </>
    );
  return (
    <>
      <div className="reviewMine">
        <header className="reviewHeader">
          <h2>{t("courseReviews.mine")}</h2>
        </header>
        {mine.offline && (
          <Alert tone="warn">{t("courseReviews.mineOffline")}</Alert>
        )}
        {mine.suspendedUntil && (
          <Alert
            tone="danger"
            end={
              <Button
                size="xs"
                variant="default"
                onClick={() => void copyCode(mine.suspensionCode ?? "")}
              >
                {t("courseReviews.copySuspensionCode")}
              </Button>
            }
          >
            {t("courseReviews.suspendedUntil", {
              until: mine.suspendedUntil,
            })}
          </Alert>
        )}
        {mine.warning && (
          <Alert tone="warn">
            {t("courseReviews.warning", { reason: reasonLabel(mine.warning) })}
          </Alert>
        )}
        {mine.needsIdentity ? (
          <NeedIdentity openSettings={openSettings} />
        ) : (
          !mine.reviews.length && (
            <Text c="dimmed">{t("courseReviews.none")}</Text>
          )
        )}
        <ul className="reviewMineList">
          {mine.reviews.map((review) => (
            <li key={review.draft.subject}>
              <Group gap="space-3" align="center" wrap="wrap">
                <b>{review.title}</b>
                {review.state && (
                  <Tag tone={stateTone(review.state)}>
                    {t(`courseReviews.state.${review.state}`)}
                  </Tag>
                )}
              </Group>
              {review.refused && (
                <Text size="sm" c="red">
                  {lookup(`error.${review.refused}`) ?? review.refused}
                </Text>
              )}
              {review.reason && (
                <Text size="sm" c="dimmed">
                  {t("courseReviews.textNotPublic", {
                    reason: reasonLabel(review.reason),
                  })}
                </Text>
              )}
              {review.aiTags.length > 0 && (
                <Group gap="space-2" align="center" wrap="wrap">
                  <Text size="xs" c="dimmed">
                    {t("courseReviews.aiTags")}
                  </Text>
                  {review.aiTags.map((tag) => (
                    <RemovableTag
                      key={tag}
                      label={tagLabel(tag)}
                      removeLabel={t("courseReviews.removeAiTag")}
                      disabled={!!busy}
                      remove={() => void dropTag(review, tag)}
                    />
                  ))}
                </Group>
              )}
              {review.removedTags.length > 0 && (
                <Group gap="space-2" align="center" wrap="wrap">
                  <Text size="xs" c="dimmed">
                    {t("courseReviews.removedTags")}
                  </Text>
                  {review.removedTags.map((tag) => (
                    <Tag key={tag}>{tagLabel(tag)}</Tag>
                  ))}
                </Group>
              )}
              <Group gap="space-2">
                <Button
                  variant="subtle"
                  size="compact-sm"
                  disabled={!!busy}
                  onClick={() =>
                    setForm({
                      subject: review.draft.subject,
                      courseId: null,
                    })
                  }
                >
                  {t("courseReviews.edit")}
                </Button>
                <Button
                  variant="subtle"
                  size="compact-sm"
                  color="red"
                  loading={busy === review.draft.subject}
                  disabled={!!busy}
                  onClick={() => void remove(review)}
                >
                  {t("courseReviews.delete")}
                </Button>
              </Group>
            </li>
          ))}
        </ul>
      </div>
      {editor}
    </>
  );
}
