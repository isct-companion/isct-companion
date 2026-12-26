import { useState } from "react";
import { AnnouncementBanners } from "../../components/notifications/AnnouncementBanners";
import { UiButton } from "../../components/ui";
import type { AnnouncementView, ExamView } from "../../generated/persistence";
import { t } from "../../i18n";
import { formatJst } from "../../lib/civil-date";

/** The foot of Today's column: what matters least as small chips. The
 * announcements open in place; the next exam opens on its page, and the
 * week calendar shows it on its day. */
export function TodayChips({
  announcements,
  exam,
  today,
  locale,
  openExam,
}: {
  /** Announcements that are not critical. */
  announcements?: readonly AnnouncementView[];
  exam?: ExamView;
  today: string;
  locale: string;
  openExam?: (key: string, term: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const notices = announcements ?? [];
  if (!notices.length && !exam) return null;
  return (
    <section className="todayChips" aria-label={t("today.notices")}>
      <div>
        {notices.length > 0 && (
          <UiButton
            className="todayChip"
            aria-expanded={open}
            onClick={() => setOpen((value) => !value)}
          >
            {t("today.notices")} · {notices.length}
          </UiButton>
        )}
        {exam && (
          <UiButton
            className="todayChip"
            onClick={() => openExam?.(exam.key, exam.term)}
          >
            {t("today.nextExam")} · {exam.title || exam.code} ·{" "}
            {exam.date === today
              ? t("common.today")
              : formatJst(exam.date, locale, { date: true, weekday: "short" })}
          </UiButton>
        )}
      </div>
      {open && <AnnouncementBanners items={notices} />}
    </section>
  );
}
