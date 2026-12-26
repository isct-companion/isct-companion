import { Text } from "../../components/ui";
import { t, lookup } from "../../i18n";
import type {
  GradeBand,
  GradeBands,
  TeacherBlock,
} from "../../generated/persistence";
import { blockTitle } from "./TeacherBlocks";

const bandLabel = (band: GradeBand) =>
  lookup(`courseReviews.band.${band.band}`) ?? band.band;

/** One teacher's self-reported grades: a bar for each band, with its count. */
export function GradeBars({ grades }: { grades: GradeBands }) {
  const most = Math.max(1, ...grades.bands.map((band) => band.count));
  return (
    <div className="reviewGradeBlock">
      <b>{t("courseReviews.grades")}</b>
      {grades.bands.some((band) => band.count > 0) && (
        <ol className="reviewGrades">
          {grades.bands.map((band) => (
            <li key={band.band}>
              <span className="num">{band.count}</span>
              <i style={{ blockSize: `${(band.count / most) * 100}%` }} />
              <small className="num">{bandLabel(band)}</small>
            </li>
          ))}
        </ol>
      )}
      <Text size="xs" c="dimmed">
        {[
          grades.passed > 0 &&
            t("courseReviews.passed", { count: grades.passed }),
          t("courseReviews.gradesVoluntary"),
          grades.few && t("courseReviews.few"),
        ]
          .filter(Boolean)
          .join(" ")}
      </Text>
    </div>
  );
}

/** Several teachers' recent grades under each other, a bar for each. */
export function GradeComparison({ blocks }: { blocks: TeacherBlock[] }) {
  const graded = blocks.flatMap((block) => {
    const grades = block.periods.find((period) => !period.early)?.grades;
    const marks = grades?.bands.filter((band) => band.count > 0) ?? [];
    return marks.length ? [{ title: blockTitle(block), marks }] : [];
  });
  if (graded.length < 2) return null;
  return (
    <section className="reviewBlock">
      <h3>{t("courseReviews.gradesCompare")}</h3>
      <dl className="reviewCompare">
        {graded.map(({ title, marks }) => (
          <div key={title}>
            <dt>{title}</dt>
            <dd>
              {marks.map((band) => (
                <span
                  key={band.band}
                  data-band={band.band}
                  className="num"
                  style={{ flexGrow: band.count }}
                  title={`${bandLabel(band)} · ${t("courseReviews.people", { count: band.count })}`}
                >
                  <small>{bandLabel(band)}</small> {band.count}
                </span>
              ))}
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
