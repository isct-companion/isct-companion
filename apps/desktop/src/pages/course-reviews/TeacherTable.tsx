import { useState } from "react";
import { UsersRound } from "lucide-react";
import { MoreToggle, Tag } from "../../components/ui";
import { t } from "../../i18n";
import type { TeacherBlock } from "../../generated/persistence";
import { GradeHead, GradeStrip } from "./GradeStrip";
import { OpposedBar } from "./OpposedBar";
import { ReviewThumb } from "./ReviewThumb";
import { teacherLabel } from "./reviews";

/** Teachers shown before the rest is unfolded. */
const SHOWN = 6;

/** A subject's teachers one under another, so what was said of them is read
 * down the columns; pressing one picks it. */
export function TeacherTable({
  blocks,
  picked,
  pick,
}: {
  blocks: TeacherBlock[];
  picked: TeacherBlock;
  pick: (block: TeacherBlock) => void;
}) {
  const [open, setOpen] = useState(false);
  const recommend = blocks.find((block) => block.compared.recommend)?.compared
    .recommend;
  const bands = blocks.find((block) => block.compared.bands.length)?.compared
    .bands;
  return (
    <div className="reviewTeachers">
      <div className="reviewTeacherRow" aria-hidden>
        <span>{t("courseReviews.teachers")}</span>
        <span className="reviewPeople">
          <UsersRound size={14} strokeWidth={1.75} />
        </span>
        <span className="reviewSides">
          {recommend && (
            <>
              <ReviewThumb tag={recommend.left.tag} />
              <ReviewThumb tag={recommend.right.tag} />
            </>
          )}
        </span>
        {bands && <GradeHead bands={bands} />}
      </div>
      {(open ? blocks : blocks.slice(0, SHOWN)).map((block) => {
        const { people, early, recommend, bands } = block.compared;
        return (
          <button
            key={teacherLabel(block)}
            type="button"
            className="reviewTeacherRow"
            aria-pressed={block === picked}
            onClick={() => pick(block)}
          >
            <span className="reviewTeacherName">
              <span title={teacherLabel(block)}>{teacherLabel(block)}</span>
              {early && <Tag>{t("courseReviews.early")}</Tag>}
            </span>
            <span
              className="num"
              aria-label={t("courseReviews.people", { count: people })}
            >
              {people}
            </span>
            {recommend ? <OpposedBar row={recommend} /> : <span />}
            {bands.length > 0 && <GradeStrip bands={bands} />}
          </button>
        );
      })}
      {blocks.length > SHOWN && (
        <MoreToggle
          open={open}
          count={blocks.length - SHOWN}
          onToggle={() => setOpen(!open)}
        />
      )}
    </div>
  );
}
