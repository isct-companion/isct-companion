import { ExternalCue, ExternalLink } from "../../components/ExternalLink";
import { t } from "../../i18n";
import styles from "./syllabus.module.scss";

/**
 * The school's syllabus page of one offering, inside the app. Core builds
 * `url` (offering id and content language); it is shown as given.
 */
export function SyllabusFrame({ url }: { url?: string | null }) {
  if (!url)
    return (
      <p className={styles.syllabusStatus} role="status">
        {t("courses.noSyllabusIsLinkedTo")}
      </p>
    );
  return (
    <section
      className={styles.syllabusFrame}
      data-syllabus-frame
      aria-label={t("courses.officialSyllabus")}
    >
      <iframe
        key={url}
        title={t("courses.officialSyllabus")}
        src={url}
        referrerPolicy="no-referrer"
      />
      <ExternalLink className={styles.syllabusOutside} href={url}>
        {t("common.openInBrowser")}
        <ExternalCue />
      </ExternalLink>
    </section>
  );
}
