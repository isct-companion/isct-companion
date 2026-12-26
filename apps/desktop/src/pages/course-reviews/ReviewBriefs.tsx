import type { ReviewBrief } from "../../generated/persistence";
import { tagLabel, yearText } from "./reviews";
import "./course-reviews.css";

/** What a class's own teachers were said to be like, under its row in the
 * course finder: the same questions for every course, so rows compare.
 * Pressed, it opens the reviews. */
export function ReviewBriefs({
  briefs,
  open,
}: {
  briefs: ReviewBrief[];
  open: () => void;
}) {
  if (!briefs.length) return null;
  const lines = briefs.map((brief) => (
    <small key={brief.teachers.join("/")} className="reviewBrief num">
      {[
        briefs.length > 1 && brief.teachers.join("・"),
        ...brief.rows.map((row) =>
          row.tags
            .map((tag) => `${tagLabel(tag.tag)} ${tag.count}`)
            .join(" / "),
        ),
        yearText(brief.people),
      ]
        .filter(Boolean)
        .join(" · ")}
    </small>
  ));
  return (
    <button type="button" className="reviewBriefs" onClick={open}>
      {lines}
    </button>
  );
}
