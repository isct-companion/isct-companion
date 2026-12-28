import { EmptyState } from "@mantine/core";
import { FileText } from "lucide-react";
import { ExternalCue, ExternalLink } from "../../components/ExternalLink";
import { t } from "../../i18n";
import styles from "./syllabus.module.scss";

/**
 * The school's syllabus page of one offering, inside the app. Core builds
 * `url` (offering id and content language); it is shown as given.
 */
export function SyllabusFrame({
  url,
  fill,
}: {
  url?: string | null;
  /** Takes the height its column leaves. */
  fill?: boolean;
}) {
  if (!url)
    return (
      <EmptyState
        size="sm"
        role="status"
        icon={<FileText />}
        description={t("courses.noSyllabusIsLinkedTo")}
      />
    );
  return (
    <section
      className={styles.syllabusFrame}
      data-syllabus-frame
      data-fill={fill || undefined}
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
