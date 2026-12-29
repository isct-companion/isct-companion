import type { SchoolSite } from "@app/generated/persistence";
import type { MessageKey } from "@app/i18n";

/** Each site's name; its start page is Core's (`SCHOOL_START_URLS`). */
export const siteName: Record<SchoolSite, MessageKey> = {
  "science-portal": "web.site.sciencePortal",
  "science-lms": "web.site.scienceLms",
  "tokyo-portal": "webRouter.tokyoTechPortal",
  "tokyo-mail": "web.site.tokyoMail",
  kyomu: "web.site.kyomu",
  tsubame: "web.site.tsubame",
  library: "web.site.library",
  syllabus: "common.syllabus",
  "study-guide": "web.site.studyGuide",
};
