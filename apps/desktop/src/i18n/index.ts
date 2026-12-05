import i18next, { type BackendModule } from "i18next";
import { initReactI18next } from "react-i18next";
// English is the bundled fallback. The selected language loads as one chunk.
import en from "./catalogs/en";
export { intlLocale, relativeTimeAgo } from "./locale";
type Catalog = { default: Record<string, string> };
const catalogs: Record<string, () => Promise<Catalog>> = {
  ja: () => import("./catalogs/ja"),
  zh: () => import("./catalogs/zh"),
};
// i18next's backend interface, so `changeLanguage` resolves once the catalog
// is in; i18next-resources-to-backend would only wrap this one call.
const chunks: BackendModule = {
  type: "backend",
  init: () => undefined,
  read: (language, _namespace, done) =>
    void catalogs[language]!().then(
      (catalog) => done(null, catalog.default),
      (error: Error) => done(error, null),
    ),
};
void i18next
  .use(chunks)
  .use(initReactI18next)
  .init({
    resources: { en: { translation: en } },
    partialBundledLanguages: true,
    lng: "en",
    fallbackLng: "en",
    keySeparator: false,
    nsSeparator: false,
    interpolation: { escapeValue: false },
    react: { useSuspense: false },
    initAsync: false,
  });
export default i18next;

/** A key of the shared catalogs (`resources/locales`). A label that reaches
 * `t` through a prop, a table or a state value is typed with this, so a
 * misspelt or missing key fails the build instead of showing in the UI. */
export type MessageKey = keyof typeof en;

/** The UI string for a catalog key, `{{name}}` placeholders filled. A key a
 * language lacks reads from the English catalog. */
export const t = (key: MessageKey, values?: Record<string, unknown>) =>
  String(i18next.t(key, values));

/** The English copy of a key, for matching a search against the source text
 * as well as the translated one. */
export const english = (key: MessageKey): string => en[key];

/** The string for a key some other component owns (Core's labels, a native
 * command's code); `undefined` when no catalog has it. */
export const lookup = (key: string, values?: Record<string, unknown>) =>
  i18next.exists(key) ? String(i18next.t(key, values)) : undefined;
