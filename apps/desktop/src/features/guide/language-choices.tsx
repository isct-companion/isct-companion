import { t } from "../../i18n";
import type { Workspace } from "../../lib/model";
import { Choice } from "../../components/forms";

type Settings = Workspace["settings"];

// Each language in its own script, whatever the app's language is.
const english = { value: "en", label: "English" } as const;
const japanese = { value: "ja", label: "日本語" } as const;
const chinese = { value: "zh", label: "中文" } as const;

/** The app's own language, for the welcome sheet and Settings. */
export function AppLanguageChoice({
  value,
  onChange,
}: {
  value: Settings["locale"];
  onChange: (value: Settings["locale"]) => void;
}) {
  return (
    <Choice
      value={value}
      options={[english, japanese, chinese]}
      onChange={onChange}
    />
  );
}

type ContentLanguage = NonNullable<Settings["contentLanguage"]>;

/** The language of course names and syllabuses; the school writes only
 * English and Japanese. */
export function ContentLanguageChoice({
  value,
  onChange,
}: {
  value: Settings["contentLanguage"];
  onChange: (value: ContentLanguage) => void;
}) {
  return (
    <Choice<ContentLanguage>
      value={value ?? "auto"}
      options={[
        { value: "auto", label: t("common.automatic") },
        english,
        japanese,
      ]}
      onChange={onChange}
    />
  );
}
