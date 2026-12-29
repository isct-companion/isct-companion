import type { SchoolSite, SchoolWebEntry } from "@app/generated/persistence";
import { siteName } from "@app/lib/school-sites";

/** What another page asked the Web page to open: the site, and how when that
 * is not simply where it was. */
export type SchoolWebRequest = { site: SchoolSite; entry?: SchoolWebEntry };

// The session's storage outlives the Web page's remounts. A request holds for
// one opening; kept, it would take the person back to that site from every
// tab they choose.
const SITE = "isct-companion-active-school-site";
const ENTRY = "isct-companion-school-entry";

export function requestSchoolWeb({ site, entry }: SchoolWebRequest) {
  sessionStorage.setItem(SITE, site);
  if (entry) sessionStorage.setItem(ENTRY, JSON.stringify(entry));
  else sessionStorage.removeItem(ENTRY);
}

export function requestedSchoolWeb(): SchoolWebRequest | undefined {
  const site = sessionStorage.getItem(SITE);
  if (!site || !(site in siteName)) return undefined;
  const entry = sessionStorage.getItem(ENTRY);
  return {
    site: site as SchoolSite,
    entry: entry ? (JSON.parse(entry) as SchoolWebEntry) : undefined,
  };
}

export function dropSchoolWebRequest() {
  sessionStorage.removeItem(SITE);
  sessionStorage.removeItem(ENTRY);
}
