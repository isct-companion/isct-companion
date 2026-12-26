import { t, lookup } from "../../i18n";
import type { GradeBand, GradeBands } from "../../generated/persistence";

const bandLabel = (band: GradeBand) =>
  lookup(`courseReviews.band.${band.band}`) ?? band.band;
/** Fewer people than this leave the bars short: one mark is no full bar. */
const FULL = 5;

/** Self-reported grades: a bar for each band, with its count. */
export function GradeBars({ grades }: { grades: GradeBands }) {
  const most = Math.max(FULL, ...grades.bands.map((band) => band.count));
  return (
    <>
      {grades.bands.some((band) => band.count > 0) && (
        <ol className="reviewGrades">
          {grades.bands.map((band) => (
            <li key={band.band}>
              <span className="num">{band.count || ""}</span>
              <i style={{ blockSize: `${(band.count / most) * 100}%` }} />
              <small className="num">{bandLabel(band)}</small>
            </li>
          ))}
        </ol>
      )}
      {grades.passed > 0 && (
        <span className="num">
          {t("courseReviews.passed", { count: grades.passed })}
        </span>
      )}
    </>
  );
}
