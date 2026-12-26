import { useState } from "react";
import { FoldToggle, Tag, Text } from "../../components/ui";
import { t } from "../../i18n";
import type {
  ReviewPeriod,
  TagRow,
  TeacherBlock,
} from "../../generated/persistence";
import { GradeBars, GradeComparison } from "./GradeCharts";
import { detailText, rowLabel, tagLabel, yearText } from "./reviews";

const blockKey = (block: TeacherBlock) => block.teachers.join("/");
export const blockTitle = (block: TeacherBlock) =>
  block.teachers.join("・") || t("courseReviews.noTeacher");

/** Whether any count here comes from earlier years' reviews. */
const hasPast = (blocks: TeacherBlock[]) =>
  blocks.some((block) =>
    block.periods.some((period) =>
      period.people.some((people) => people.source === "past"),
    ),
  );

/** What was said of each teacher or group who taught together, apart. From a
 * class, its own teachers come first and the others start folded. */
export function TeacherBlocks({ blocks }: { blocks: TeacherBlock[] }) {
  const [othersOpen, setOthersOpen] = useState(false);
  const own = blocks.filter((block) => block.thisClass);
  const open = own.length ? own : blocks;
  const others = own.length ? blocks.filter((block) => !block.thisClass) : [];
  return (
    <>
      <GradeComparison blocks={open} />
      {open.map((block) => (
        <Block key={blockKey(block)} block={block} />
      ))}
      {others.length > 0 && (
        <>
          <FoldToggle
            open={othersOpen}
            onToggle={() => setOthersOpen(!othersOpen)}
          >
            {t("courseReviews.otherTeachers")}
          </FoldToggle>
          {othersOpen &&
            others.map((block) => (
              <Block key={blockKey(block)} block={block} />
            ))}
        </>
      )}
      {hasPast(othersOpen ? blocks : open) && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.pastLegend")}
        </Text>
      )}
    </>
  );
}

function Block({ block }: { block: TeacherBlock }) {
  return (
    <section className="reviewBlock">
      <h3>{blockTitle(block)}</h3>
      {block.periods.map((period) => (
        <Period key={String(period.early)} period={period} />
      ))}
    </section>
  );
}

function Period({ period }: { period: ReviewPeriod }) {
  return (
    <div className="reviewPeriod">
      <div className="reviewPeriodHead">
        {period.early && <b>{t("courseReviews.early")}</b>}
        <small className="num">{yearText(period.people)}</small>
      </div>
      {period.early && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.earlyNote")}
        </Text>
      )}
      {period.few && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.few")}
        </Text>
      )}
      {period.rows.length > 0 && (
        <dl className="reviewRows">
          {period.rows.map((row) => (
            <Row key={row.row} row={row} />
          ))}
        </dl>
      )}
      {period.grades && <GradeBars grades={period.grades} />}
    </div>
  );
}

/** One question: its answers side by side, each with who said it by year. */
function Row({ row }: { row: TagRow }) {
  return (
    <div>
      <dt>{rowLabel(row.row)}</dt>
      <dd>
        {row.tags.map((tag) => (
          <div key={tag.tag} className="reviewTag">
            <Tag>
              {tagLabel(tag.tag)} <span className="num">{tag.count}</span>
            </Tag>
            <small className="num">{yearText(tag.years)}</small>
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
  );
}
