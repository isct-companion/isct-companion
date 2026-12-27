import { useId, useState, type CSSProperties, type ReactNode } from "react";
import { SegmentedControl, Tag } from "../../components/ui";
import { lookup, t } from "../../i18n";
import type {
  ReviewPeriod,
  TagCount,
  TeacherBlock,
} from "../../generated/persistence";
import { GradeColumns } from "./GradeStrip";
import { OpposedBar } from "./OpposedBar";
import { TeacherTable } from "./TeacherTable";
import { detailText, tagLabel, teacherLabel } from "./reviews";

const periodLabel = (period: ReviewPeriod) =>
  period.early
    ? t("courseReviews.early")
    : (period.year?.toString() ?? t("courseReviews.recent"));

/** The teachers compared, then what was said of the one picked over some
 * years; `comments` stand under it. */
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
  const headingId = useId();
  return (
    <>
      {blocks.length > 1 && (
        <TeacherTable
          blocks={blocks}
          picked={block}
          pick={(block) =>
            setPicked({ teacher: teacherLabel(block), period: "" })
          }
        />
      )}
      <section className="reviewBlock" aria-labelledby={headingId}>
        <h3 id={headingId} aria-live="polite">
          {teacher}
        </h3>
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
        {period.opposed.length > 0 && (
          <div className="reviewOpposed">
            {period.opposed.map((row) => (
              <div key={row.row}>
                <span data-none={!row.left.count || undefined}>
                  {tagLabel(row.left.tag)}
                </span>
                <OpposedBar row={row} />
                <span data-none={!row.right.count || undefined}>
                  {tagLabel(row.right.tag)}
                </span>
              </div>
            ))}
          </div>
        )}
        <dl className="reviewRows">
          {period.grades && (
            <div>
              <dt>{t("courseReviews.grades")}</dt>
              <dd>
                {period.grades.bands.length > 0 && (
                  <GradeColumns bands={period.grades.bands} />
                )}
                {period.grades.passed > 0 && (
                  <span className="num">
                    {t("courseReviews.passed", {
                      count: period.grades.passed,
                    })}
                  </span>
                )}
                {period.grades.few && !period.few && (
                  <Tag tone="warn">{t("courseReviews.few")}</Tag>
                )}
              </dd>
            </div>
          )}
          {period.groups.map((group) => (
            <div key={group.group}>
              <dt>
                {lookup(`courseReviews.group.${group.group}`) ?? group.group}
              </dt>
              <dd>
                {group.tags.map((tag) => (
                  <Answer key={tag.tag} tag={tag} />
                ))}
              </dd>
            </div>
          ))}
        </dl>
      </section>
      {comments(period)}
    </>
  );
}

/** An answer with how many gave it, darker the more of the people did, and
 * what they said more exactly. */
function Answer({ tag }: { tag: TagCount }) {
  return (
    <div
      className="reviewAnswer"
      style={{ "--share": tag.share } as CSSProperties}
    >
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
  );
}
