import { useEffect, useRef, useState, type RefObject } from "react";
import { MessageSquareText } from "lucide-react";
import {
  Button,
  Checkbox,
  EmptyState,
  Field,
  Group,
  Modal,
  Select,
  Skeleton,
  Stack,
  Text,
  UiTextarea,
} from "../../components/ui";
import { notify } from "../../components/notifications/notify";
import { useHiding } from "../../components/saved-secret";
import { confirmAction } from "../../components/confirm";
import { t } from "../../i18n";
import type { ReviewDraft, ReviewForm } from "../../generated/persistence";
import { FormQuestions } from "./FormQuestions";
import { NeedIdentity } from "./NeedIdentity";
import { RemovableTag } from "./RemovableTag";
import { reviewCall } from "./reviews";

/** A pause in typing before Core looks at the text. */
const TYPING_MS = 300;

/** The subject a form is for, from a course or from a subject page. */
export type FormTarget = {
  subject: string | null;
  courseId: string | null;
};

/** Writing or editing one review. Core fills the draft from the course or
 * the earlier review; nothing in it is required but one answer. */
export function ReviewFormDialog({
  target,
  ready,
  openSettings,
  close,
  changed,
}: {
  target: FormTarget;
  ready?: boolean;
  openSettings: () => void;
  close: () => void;
  /** The review was sent or deleted. */
  changed: () => void;
}) {
  const [form, setForm] = useState<ReviewForm>();
  /** Sent and refused, it waits in Core: the views behind read it on closing. */
  const refused = useRef(false);
  const leave = () => (refused.current ? changed() : close());
  /** Hidden with the window. An earlier review shows again once the device
   * check passed; what was changed in it waits behind. */
  const [hidden, setHidden] = useState(false);
  const locked = hidden && (!form || form.existing);
  // Counts the requests and hidings: an answer from before one opens nothing.
  const seq = useRef(0);
  const shown = useHiding(() => {
    seq.current += 1;
    setHidden(true);
  });
  const load = async () => {
    const current = ++seq.current;
    setHidden(false);
    const answer = await reviewCall({
      kind: "form",
      subject: target.subject,
      courseId: target.courseId,
    });
    if (current !== seq.current) return;
    if (answer?.kind === "form") setForm(answer.form);
    else close();
  };
  const unlock = async () => {
    const current = ++seq.current;
    // Always behind the check; the form is not, once the review is gone.
    const answer = await reviewCall({ kind: "mine" });
    if (
      answer?.kind === "mine" &&
      !answer.mine.needsIdentity &&
      current === seq.current
    )
      setHidden(false);
  };
  useEffect(() => {
    if (ready && !form) void load();
    // `close` is the caller's new function on each render; the form is
    // read once per subject.
  }, [ready, target.subject, target.courseId]);
  return (
    <Modal
      opened
      size="lg"
      onClose={leave}
      holdsInput
      title={(!locked && form?.title) || t("courseReviews.write")}
    >
      {ready === false ? (
        <NeedIdentity openSettings={openSettings} />
      ) : (
        <>
          {locked && (
            <EmptyState
              icon={MessageSquareText}
              action={
                <Button
                  variant="default"
                  onClick={() => void (form ? unlock() : load())}
                >
                  {t("common.retry")}
                </Button>
              }
            >
              {t("courseReviews.mineLocked")}
            </EmptyState>
          )}
          {form ? (
            <div hidden={locked}>
              <FormBody
                form={form}
                shown={shown}
                close={leave}
                changed={changed}
                refused={refused}
              />
            </div>
          ) : (
            !locked && <Skeleton count={6} />
          )}
        </>
      )}
    </Modal>
  );
}

function FormBody({
  form,
  shown,
  close,
  changed,
  refused,
}: {
  form: ReviewForm;
  /** Aborts when the form is hidden with the window. */
  shown: RefObject<AbortController>;
  close: () => void;
  changed: () => void;
  refused: RefObject<boolean>;
}) {
  const [draft, setDraft] = useState(form.check.draft);
  const [check, setCheck] = useState(form.check);
  /** The score field holds something that is no score. */
  const [scoreInvalid, setScoreInvalid] = useState(false);
  const [accepted, setAccepted] = useState(false);
  const [sending, setSending] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const asked = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  /** Shows the change at once, then what Core makes of it: which questions
   * follow and whether it can be sent. */
  const change = (patch: Partial<ReviewDraft>, wait = 0) => {
    const next = { ...draft, ...patch };
    const current = ++asked.current;
    setDraft(next);
    clearTimeout(timer.current);
    timer.current = setTimeout(async () => {
      const answer = await reviewCall({ kind: "check", draft: next });
      if (current !== asked.current || answer?.kind !== "check") return;
      setDraft(answer.check.draft);
      setCheck(answer.check);
    }, wait);
  };
  const text = draft.text ?? "";
  const statedYear = form.check.draft.year;
  const needTerms = !!text.trim() && !form.termsAccepted;
  const sendable = check.sendable && !scoreInvalid && (!needTerms || accepted);
  const unchosen = form.teacherChoices.filter(
    (name) => !draft.teachers?.includes(name),
  );
  const removeTeacher = (name: string) => {
    const rest = (draft.teachers ?? []).filter((item) => item !== name);
    change({ teachers: rest.length ? rest : null });
  };
  const submit = async () => {
    setSending(true);
    const answer = await reviewCall({
      kind: "submit",
      drafts: [draft],
      acceptTerms: needTerms,
    });
    setSending(false);
    if (!answer) {
      refused.current = true;
      return;
    }
    notify.info(t("courseReviews.submitted"));
    changed();
  };
  const remove = async () => {
    if (
      !(await confirmAction(
        t("courseReviews.deleteConfirm"),
        t("courseReviews.delete"),
        {
          title: form.title,
          signal: shown.current.signal,
        },
      ))
    )
      return;
    setDeleting(true);
    const answer = await reviewCall({ kind: "delete", subject: form.subject });
    setDeleting(false);
    if (answer) changed();
  };
  return (
    <form
      // What is typed while the draft is on its way would go unsent.
      inert={sending || deleting}
      onSubmit={(event) => {
        event.preventDefault();
        if (sendable) void submit();
      }}
    >
      <Stack gap="space-6">
        <Field label={t("courseReviews.teachers")}>
          <Group gap="space-2" wrap="wrap" align="center">
            {draft.teachers?.length ? (
              draft.teachers.map((name) => (
                <RemovableTag
                  key={name}
                  label={name}
                  remove={() => removeTeacher(name)}
                />
              ))
            ) : (
              <Text size="sm" c="dimmed">
                {t("courseReviews.teachersNotStated")}
              </Text>
            )}
            {unchosen.length > 0 && (
              <Select
                // A new choice starts the picker empty again.
                key={draft.teachers?.join("/") ?? ""}
                aria-label={t("courseReviews.teachers")}
                placeholder={t("common.add")}
                value={null}
                onChange={(name) =>
                  change({ teachers: [...(draft.teachers ?? []), name] })
                }
                data={unchosen}
              />
            )}
          </Group>
          {form.teachersNarrow && (
            <Text size="xs" c="dimmed">
              {t("courseReviews.teachersNarrow")}
            </Text>
          )}
        </Field>
        <Field label={t("courseReviews.year")}>
          <Group gap="space-2" align="center">
            {draft.year !== null ? (
              <RemovableTag
                label={String(draft.year)}
                remove={() => change({ year: null })}
              />
            ) : (
              <>
                <Text size="sm" c="dimmed">
                  {t("courseReviews.yearNotStated")}
                </Text>
                {statedYear !== null && (
                  <Button
                    variant="subtle"
                    size="compact-sm"
                    onClick={() => change({ year: statedYear })}
                  >
                    {String(statedYear)}
                  </Button>
                )}
              </>
            )}
          </Group>
        </Field>
        <FormQuestions
          check={check}
          draft={draft}
          ownScore={form.ownScore}
          change={change}
          scoreInvalid={setScoreInvalid}
        />
        <Field
          label={t("courseReviews.text")}
          description={t("courseReviews.textNote")}
        >
          <UiTextarea
            rows={5}
            value={text}
            onChange={(event) =>
              change({ text: event.currentTarget.value }, TYPING_MS)
            }
          />
          <Text
            size="xs"
            c={check.textUsed > check.textLimit ? "red" : "dimmed"}
            className="reviewCounter"
          >
            {t("courseReviews.textLimit", {
              count: check.textUsed,
              limit: check.textLimit,
            })}
          </Text>
        </Field>
        <Text size="xs" c="dimmed">
          {t("courseReviews.aiNote")}
        </Text>
        {needTerms && (
          <div className="reviewTerms">
            <Text size="sm">{t("courseReviews.terms")}</Text>
            <Checkbox
              label={t("courseReviews.acceptTerms")}
              checked={accepted}
              onCheckedChange={(checked) => setAccepted(checked === true)}
            />
          </div>
        )}
        <Group justify="flex-end">
          {form.existing && (
            <Button
              variant="light"
              color="red"
              loading={deleting}
              disabled={sending}
              onClick={() => void remove()}
            >
              {t("courseReviews.delete")}
            </Button>
          )}
          <span className="titleRowSpacer" />
          <Button variant="default" onClick={close}>
            {t("common.cancel")}
          </Button>
          <Button
            type="submit"
            loading={sending}
            disabled={!sendable || deleting}
          >
            {t("courseReviews.submit")}
          </Button>
        </Group>
      </Stack>
    </form>
  );
}
