import type { SchoolSite } from "../generated/persistence";
import type { MessageKey } from "../i18n";

/** The kinds of school page the person can restyle; Core's
 * `customization_kind` says which kind each site is. */
export type CustomizationSite = "portal" | "lms" | "syllabus";
export const official: Record<SchoolSite, { url: string; name: MessageKey }> = {
  "science-portal": {
    url: "https://isct.ex-tic.com/idm/user/portal/",
    name: "web.site.sciencePortal",
  },
  "science-lms": {
    url: "https://lms.s.isct.ac.jp/2025/",
    name: "web.site.scienceLms",
  },
  "tokyo-portal": {
    url: "https://portal.nap.gsic.titech.ac.jp/GetAccess/ResourceList?lang=ja",
    name: "webRouter.tokyoTechPortal",
  },
  "tokyo-mail": {
    url: "https://mailv4.m.titech.ac.jp/cgi-bin/loginweb",
    name: "web.site.tokyoMail",
  },
  kyomu: {
    url: "https://kyomu0.gakumu.titech.ac.jp/Titech/Default.aspx",
    name: "web.site.kyomu",
  },
  tsubame: {
    url: "https://portal.t4.gsic.titech.ac.jp/ptl/ga/sso/",
    name: "web.site.tsubame",
  },
  library: {
    url: "https://request.libra.titech.ac.jp/portal/user.php?plang=jpn",
    name: "web.site.library",
  },
  syllabus: {
    url: "https://syllabus.s.isct.ac.jp/",
    name: "common.syllabus",
  },
  "study-guide": {
    url: "https://www.titech.ac.jp/student/students/life/resources",
    name: "web.site.studyGuide",
  },
};
export const customizationNames: Record<CustomizationSite, MessageKey> = {
  portal: "app.schoolPortals",
  lms: "web.site.scienceLms",
  syllabus: "common.syllabus",
};
