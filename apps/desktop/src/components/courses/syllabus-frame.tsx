import { useState } from "react";
import { useTimeout } from "usehooks-ts";
import { ExternalCue, ExternalLink } from "../ExternalLink";
import { t } from "../../i18n";

/** How long after loading the page still may take the focus. */
const SETTLE_MS = 1000;

/**
 * The school's syllabus page of one offering, inside the app. Core builds
 * `url` (offering id and content language); it is shown as given.
 */
export function SyllabusFrame({ url }: { url?: string | null }) {
  // The school's page focuses itself as it loads, which took the keys from
  // whatever opened it (the planner's search, the timetable). It stays inert
  // until a moment after loading; pressing on it lifts that at once.
  const [loaded, setLoaded] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  useTimeout(
    () => setOpen(loaded),
    loaded === url && open !== url ? SETTLE_MS : null,
  );
  if (!url)
    return (
      <p className="syllabusStatus" role="status">
        {t("courses.noSyllabusIsLinkedTo")}
      </p>
    );
  return (
    <section
      className="syllabusFrame"
      aria-label={t("courses.officialSyllabus")}
      onPointerDown={() => setOpen(url)}
    >
      <iframe
        key={url}
        title={t("courses.officialSyllabus")}
        src={url}
        referrerPolicy="no-referrer"
        inert={open !== url}
        onLoad={() => setLoaded(url)}
      />
      <ExternalLink className="syllabusOutside" href={url}>
        {t("common.openInBrowser")}
        <ExternalCue />
      </ExternalLink>
    </section>
  );
}
