import { useEffect, useState } from "react";
import { X } from "lucide-react";
import {
  Button,
  Checkbox,
  Chip,
  Field,
  FoldToggle,
  Group,
  Modal,
  NumberInput,
  SegmentedControl,
  Select,
  Skeleton,
  Stack,
  Tag,
  Text,
  UiTextarea,
} from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import { t } from "../../i18n";
import type {
  FormRow,
  ReviewDraft,
  ReviewForm,
} from "../../generated/persistence";
import { NeedIdentity } from "./SubjectPane";
import { reviewCall, rowLabel, tagLabel } from "./reviews";

/** The subject a form is for, from a course or from a subject page. */
export type FormTarget = {
  subject: string | null;
  courseId: string | null;
};

/** A row's chosen tags replace what the draft held for that row. */
export const withRowTags = (
  draft: ReviewDraft,
  row: Pick<FormRow, "tags">,
  chosen: string[],
): ReviewDraft => ({
  ...draft,
  tags: [...draft.tags.filter((tag) => !row.tags.includes(tag)), ...chosen],
});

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
  useEffect(() => {
    if (!ready) return;
    void reviewCall({
      kind: "form",
      subject: target.subject,
      courseId: target.courseId,
    }).then((answer) => {
      if (answer?.kind === "form") setForm(answer.form);
      else if (!answer) close();
    });
    // `close` is the caller's new function on each render; the form is
    // read once per subject.
  }, [ready, target.subject, target.courseId]);
  return (
    <Modal
      opened
      size="lg"
      onClose={close}
      title={
        form?.title ?? t("courseReviews.write")
      }
    >
      {ready === false ? (
        <NeedIdentity openSettings={openSettings} />
      ) : !form ? (
        <Skeleton count={6} />
      ) : (
        <FormBody
          form={form}
          existing={form.existing}
          close={close}
          changed={changed}
        />
      )}
    </Modal>
  );
}

function FormBody({
  form,
  existing,
  close,
  changed,
}: {
  form: ReviewForm;
  existing: boolean;
  close: () => void;
  changed: () => void;
}) {
  const [draft, setDraft] = useState(form.draft);
  const [score, setScore] = useState<number | string>(form.draft.score ?? "");
  const [moreOpen, setMoreOpen] = useState(false);
  const [accepted, setAccepted] = useState(false);
  const [sending, setSending] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const text = draft.text ?? "";
  const length = [...text].length;
  const noExam = draft.tags.includes(form.hidesExam);
  const rows = form.rows.filter((row) => !(row.exam && noExam));
  const needTerms = !!text.trim() && !form.termsAccepted;
  const scoreValid =
    score === "" ||
    (typeof score === "number" &&
      Number.isInteger(score) &&
      score >= 0 &&
      score <= 100);
  const sendable =
    scoreValid && length <= form.textLimit && (!needTerms || accepted);
  const unchosen = form.teacherChoices.filter(
    (name) => !draft.teachers?.includes(name),
  );
  const removeTeacher = (name: string) => {
    const rest = (draft.teachers ?? []).filter((item) => item !== name);
    setDraft({ ...draft, teachers: rest.length ? rest : null });
  };
  const rowControl = (row: FormRow) => {
    const chosen = draft.tags.filter((tag) => row.tags.includes(tag));
    return (
      <Field key={row.row} label={rowLabel(row.row)}>
        {row.single ? (
          <SegmentedControl
            size="xs"
            allowDeselect
            aria-label={rowLabel(row.row)}
            value={chosen[0] ?? ""}
            onChange={(value) =>
              setDraft(withRowTags(draft, row, value ? [value] : []))
            }
            data={row.tags.map((tag) => ({ value: tag, label: tagLabel(tag) }))}
          />
        ) : (
          <Chip.Group
            value={chosen}
            onChange={(values) => setDraft(withRowTags(draft, row, values))}
          >
            {row.tags.map((tag) => (
              <Chip key={tag} value={tag}>
                {tagLabel(tag)}
              </Chip>
            ))}
          </Chip.Group>
        )}
      </Field>
    );
  };
  const submit = async () => {
    setSending(true);
    const answer = await reviewCall({
      kind: "submit",
      drafts: [
        {
          ...draft,
          score: score === "" ? null : Number(score),
          text: text.trim() ? text : null,
        },
      ],
      acceptTerms: needTerms,
    });
    setSending(false);
    if (answer) changed();
  };
  const remove = async () => {
    if (
      !(await confirmAction(t("courseReviews.deleteConfirm"), t("courseReviews.delete"), {
        title: form.title,
      }))
    )
      return;
    setDeleting(true);
    const answer = await reviewCall({ kind: "delete", subject: form.subject });
    setDeleting(false);
    if (answer) changed();
  };
  return (
    <form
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
                  setDraft({
                    ...draft,
                    teachers: [...(draft.teachers ?? []), name],
                  })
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
                remove={() => setDraft({ ...draft, year: null })}
              />
            ) : (
              <>
                <Text size="sm" c="dimmed">
                  {t("courseReviews.yearNotStated")}
                </Text>
                {form.draft.year !== null && (
                  <Button
                    variant="subtle"
                    size="compact-sm"
                    onClick={() =>
                      setDraft({ ...draft, year: form.draft.year })
                    }
                  >
                    {String(form.draft.year)}
                  </Button>
                )}
              </>
            )}
          </Group>
        </Field>
        <Text size="xs" c="dimmed">
          {t("courseReviews.nothingRequired")}
        </Text>
        {rows.filter((row) => !row.more).map(rowControl)}
        {rows.some((row) => row.more) && (
          <>
            <FoldToggle open={moreOpen} onToggle={() => setMoreOpen(!moreOpen)}>
              {t("courseReviews.more")}
            </FoldToggle>
            {moreOpen && rows.filter((row) => row.more).map(rowControl)}
          </>
        )}
        <NumberInput
          label={t("courseReviews.score")}
          description={t("courseReviews.scoreNote")}
          min={0}
          max={100}
          step={1}
          value={score}
          onChange={setScore}
        />
        <Field
          label={t("courseReviews.text")}
          description={t("courseReviews.textNote")}
          error={
            length > form.textLimit
              ? t("courseReviews.textLimit", {
                  count: length,
                  limit: form.textLimit,
                })
              : undefined
          }
        >
          <UiTextarea
            rows={5}
            value={text}
            onChange={(event) =>
              setDraft({ ...draft, text: event.currentTarget.value })
            }
          />
          <Text size="xs" c="dimmed" className="reviewCounter">
            {t("courseReviews.textLimit", {
              count: length,
              limit: form.textLimit,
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
          {existing && (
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

/** A chosen value with a × that takes it back. */
export function RemovableTag({
  label,
  remove,
  removeLabel = t("common.remove"),
  disabled,
}: {
  label: string;
  remove: () => void;
  removeLabel?: string;
  disabled?: boolean;
}) {
  return (
    <Tag className="reviewRemovable">
      {label}
      <button
        type="button"
        aria-label={`${removeLabel} ${label}`}
        disabled={disabled}
        onClick={remove}
      >
        <X size={12} strokeWidth={2} aria-hidden />
      </button>
    </Tag>
  );
}
