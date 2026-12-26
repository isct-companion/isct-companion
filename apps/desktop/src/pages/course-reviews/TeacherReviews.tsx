import { useState, type ReactNode } from "react";
import { Chip, SegmentedControl, Select, Tag } from "../../components/ui";
import { t } from "../../i18n";
import type { ReviewPeriod, TeacherBlock } from "../../generated/persistence";
import { GradeBars } from "./GradeBars";
import { detailText, rowLabel, tagLabel } from "./reviews";

/** More teachers than this are picked from a list. */
const CHIPS = 6;
const teacherLabel = (block: TeacherBlock) =>
  block.teachers.join("・") || t("courseReviews.noTeacher");
const periodLabel = (period: ReviewPeriod) =>
  period.early
    ? t("courseReviews.early")
    : (period.year?.toString() ?? t("courseReviews.recent"));

/** What was said of one teacher or group over some years. Both are picked
 * above it, so nothing below has to say whose or when; `comments` stand under
 * the counts. */
export function TeacherReviews({
  blocks,
  comments,
}: {
  blocks: TeacherBlock[];
  comments: (period: ReviewPeriod) => ReactNode;
}) {
  const [picked, setPicked] = useState({ teacher: "", period: "" });
  const block =
    blocks.find((block) => teacherLabel(block) === picked.teacher) ??
    blocks[0]!;
  const period =
    block.periods.find((period) => periodLabel(period) === picked.period) ??
    block.periods[0]!;
  const teacher = teacherLabel(block);
  const choices = blocks.map((block) => ({
    value: teacherLabel(block),
    people: block.periods[0]!.people,
  }));
  const pick = (teacher: string) => setPicked({ teacher, period: "" });
  return (
    <>
      {blocks.length === 1 ? (
        <h3 className="reviewTeacher">{teacher}</h3>
      ) : blocks.length <= CHIPS ? (
        <Chip.Group
          value={[teacher]}
          onChange={(values) => {
            const next = values.find((value) => value !== teacher);
            if (next) pick(next);
          }}
        >
          {choices.map(({ value, people }) => (
            <Chip key={value} value={value}>
              {value} <span className="num">{people}</span>
            </Chip>
          ))}
        </Chip.Group>
      ) : (
        <Select
          searchable
          aria-label={t("courseReviews.teachers")}
          value={teacher}
          onChange={pick}
          data={choices.map(({ value, people }) => ({
            value,
            label: `${value} · ${people}`,
          }))}
        />
      )}
      <div className="reviewPeriodHead">
        {block.periods.length > 1 ? (
          <SegmentedControl
            size="xs"
            aria-label={t("courseReviews.year")}
            value={periodLabel(period)}
            onChange={(period) => setPicked({ teacher, period })}
            data={block.periods.map((period) => ({
              value: periodLabel(period),
              label: `${periodLabel(period)} · ${period.people}`,
            }))}
          />
        ) : (
          <span className="num">
            {periodLabel(period)} ·{" "}
            {t("courseReviews.people", { count: period.people })}
          </span>
        )}
        {period.few && <Tag tone="warn">{t("courseReviews.few")}</Tag>}
      </div>
      <dl className="reviewRows">
        {period.rows.map((row) => (
          <div key={row.row}>
            <dt>{rowLabel(row.row)}</dt>
            <dd>
              {row.tags.map((tag) => (
                <div key={tag.tag}>
                  {tagLabel(tag.tag)} <span className="num">{tag.count}</span>
                  {tag.details.map((detail) => {
                    const text = detailText(detail);
                    return (
                      <small key={text} className="num">
                        {text}
                      </small>
                    );
                  })}
                </div>
              ))}
            </dd>
          </div>
        ))}
        {period.grades && (
          <div>
            <dt>{t("courseReviews.grades")}</dt>
            <dd>
              <GradeBars grades={period.grades} />
              {period.grades.few && !period.few && (
                <Tag tone="warn">{t("courseReviews.few")}</Tag>
              )}
            </dd>
          </div>
        )}
      </dl>
      {comments(period)}
    </>
  );
}
