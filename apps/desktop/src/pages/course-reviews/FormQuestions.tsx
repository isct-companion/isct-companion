import { useEffect, useState } from "react";
import {
  Button,
  Chip,
  Field,
  Group,
  NumberInput,
  SegmentedControl,
  Stack,
  Text,
} from "../../components/ui";
import { t } from "../../i18n";
import type {
  DraftCheck,
  FormQuestion,
  ReviewDraft,
} from "../../generated/persistence";
import { rowLabel, tagLabel } from "./reviews";

/** The tags a draft holds for one question. */
const chosenIn = (question: FormQuestion, draft: ReviewDraft) =>
  draft.tags.filter((tag) => question.tags.includes(tag));
const answered = (question: FormQuestion, draft: ReviewDraft) =>
  question.score ? draft.score !== null : chosenIn(question, draft).length > 0;

/** Core's questions, one at a time: what was answered or skipped stands as
 * one line above and opens again on a press. */
export function FormQuestions({
  check,
  draft,
  ownScore,
  change,
  scoreInvalid,
}: {
  check: DraftCheck;
  draft: ReviewDraft;
  ownScore: number | null;
  change: (patch: Partial<ReviewDraft>, wait?: number) => void;
  scoreInvalid: (invalid: boolean) => void;
}) {
  const [passed, setPassed] = useState(
    () =>
      new Set(
        check.questions
          .filter((question) => answered(question, check.draft))
          .map((question) => question.row),
      ),
  );
  const [reopened, setReopened] = useState<string>();
  // A question that is no longer asked starts anew if it is asked again.
  useEffect(() => {
    const rows = new Set(check.questions.map((question) => question.row));
    setPassed((all) => new Set([...all].filter((row) => rows.has(row))));
  }, [check]);
  const open =
    reopened ??
    check.questions.find((question) => !passed.has(question.row))?.row;
  const pass = (row: string) => {
    setPassed((rows) => new Set(rows).add(row));
    setReopened(undefined);
  };
  return (
    <Stack gap="space-3">
      {check.questions.map((question) => {
        const { row } = question;
        if (row !== open)
          return passed.has(row) ? (
            <button
              key={row}
              type="button"
              className="reviewAnswered"
              onClick={() => setReopened(row)}
            >
              <span>{rowLabel(row)}</span>
              <b>
                {question.score
                  ? (draft.score ?? "—")
                  : chosenIn(question, draft).map(tagLabel).join("・") || "—"}
              </b>
            </button>
          ) : null;
        return (
          <Field key={row} label={rowLabel(row)}>
            {question.score ? (
              <ScoreAnswer
                score={draft.score}
                ownScore={ownScore}
                change={(score) => change({ score })}
                invalid={scoreInvalid}
              />
            ) : (
              <TagAnswer
                question={question}
                chosen={chosenIn(question, draft)}
                change={(chosen) => {
                  const others = draft.tags.filter(
                    (tag) => !question.tags.includes(tag),
                  );
                  change({ tags: [...others, ...chosen] });
                  if (question.single && chosen.length) pass(row);
                }}
              />
            )}
            <Group justify="flex-end">
              <Button
                variant="subtle"
                size="compact-sm"
                onClick={() => pass(row)}
              >
                {t(
                  answered(question, draft)
                    ? "courseReviews.next"
                    : "courseReviews.skip",
                )}
              </Button>
            </Group>
          </Field>
        );
      })}
      {!open && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.questionsDone")}
        </Text>
      )}
    </Stack>
  );
}

function TagAnswer({
  question,
  chosen,
  change,
}: {
  question: FormQuestion;
  chosen: string[];
  change: (chosen: string[]) => void;
}) {
  return question.single ? (
    <SegmentedControl
      size="xs"
      allowDeselect
      aria-label={rowLabel(question.row)}
      value={chosen[0] ?? ""}
      onChange={(value) => change(value ? [value] : [])}
      data={question.tags.map((tag) => ({ value: tag, label: tagLabel(tag) }))}
    />
  ) : (
    <Chip.Group value={chosen} onChange={change}>
      {question.tags.map((tag) => (
        <Chip key={tag} value={tag}>
          {tagLabel(tag)}
        </Chip>
      ))}
    </Chip.Group>
  );
}

/** The author's own mark. The one in the school's records is offered, and
 * filled in only on a press. */
function ScoreAnswer({
  score,
  ownScore,
  change,
  invalid,
}: {
  score: number | null;
  ownScore: number | null;
  change: (score: number | null) => void;
  invalid: (invalid: boolean) => void;
}) {
  const [typed, setTyped] = useState<number | string>(score ?? "");
  const set = (value: number | string) => {
    setTyped(value);
    const mark =
      typeof value === "number" &&
      Number.isInteger(value) &&
      value >= 0 &&
      value <= 100;
    invalid(value !== "" && !mark);
    change(mark ? value : null);
  };
  return (
    <>
      <NumberInput
        aria-label={t("courseReviews.score")}
        description={t("courseReviews.scoreNote")}
        min={0}
        max={100}
        step={1}
        value={typed}
        onChange={set}
      />
      {ownScore !== null && typed === "" && (
        <Group gap="space-3" align="center">
          <Text size="xs" c="dimmed">
            {t("courseReviews.ownScore", { score: ownScore })}
          </Text>
          <Button
            variant="light"
            size="compact-sm"
            onClick={() => set(ownScore)}
          >
            {t("courseReviews.useOwnScore", { score: ownScore })}
          </Button>
        </Group>
      )}
    </>
  );
}
