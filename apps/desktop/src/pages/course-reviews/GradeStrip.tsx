import type { CSSProperties } from "react";
import { t, lookup } from "../../i18n";
import type { GradeBand } from "../../generated/persistence";

const range = (band: string) => lookup(`courseReviews.band.${band}`) ?? band;
/** The lowest mark of a band is enough above a column. */
const short = (band: string) => (band === "fail" ? range(band) : band);

/** The bands a column of strips stands under. */
export function GradeHead({ bands }: { bands: GradeBand[] }) {
  return (
    <span className="reviewStrip reviewStripHead">
      {bands.map(({ band }) => (
        <span key={band}>{short(band)}</span>
      ))}
    </span>
  );
}

const said = (bands: GradeBand[]) =>
  `${t("courseReviews.grades")}: ${bands
    .filter(({ count }) => count > 0)
    .map(({ band, count }) => `${range(band)} ${count}`)
    .join(", ")}`;

const shareStyle = (share: number) => ({ "--share": share }) as CSSProperties;

/** Self-reported grades as one cell for each band: its count, darker the more
 * of the marks it holds. */
export function GradeStrip({ bands }: { bands: GradeBand[] }) {
  return (
    <span className="reviewStrip" role="img" aria-label={said(bands)}>
      {bands.map(({ band, count, share }) => (
        <span
          key={band}
          data-empty={!count || undefined}
          style={shareStyle(share)}
        >
          {count || ""}
        </span>
      ))}
    </span>
  );
}

/** One teacher's grades as columns, each as high as its part of the marks,
 * with its count on top. */
export function GradeColumns({ bands }: { bands: GradeBand[] }) {
  return (
    <div className="reviewColumns" role="img" aria-label={said(bands)}>
      {bands.map(({ band, count, share }) => (
        <span key={band}>
          <span>
            {count || ""}
            <i style={shareStyle(share)} />
          </span>
          {range(band)}
        </span>
      ))}
    </div>
  );
}
