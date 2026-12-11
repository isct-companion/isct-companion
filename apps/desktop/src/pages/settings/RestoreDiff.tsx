import { Fragment, type ReactNode } from "react";
import { t, type MessageKey } from "../../i18n";
import { formatDay } from "../../lib/civil-date";
import type {
  RestoreEffect,
  RestoreField,
  RestoreKind,
  RestorePreview,
  RestoreText,
} from "../../platform/desktop-bridge";

const KINDS: Record<RestoreKind, MessageKey> = {
  courses: "restorePreview.kind.courses",
  plans: "restorePreview.kind.plans",
  events: "restorePreview.kind.events",
  timetable: "restorePreview.kind.timetable",
  calendar: "restorePreview.kind.calendar",
  assignments: "restorePreview.kind.assignments",
  study: "restorePreview.kind.study",
  settings: "restorePreview.kind.settings",
};
const EFFECTS: { effect: RestoreEffect; title: MessageKey; sign: string }[] = [
  { effect: "returned", title: "restorePreview.returned", sign: "+" },
  { effect: "changed", title: "restorePreview.changed", sign: "~" },
  { effect: "removed", title: "restorePreview.removed", sign: "−" },
];

/** What restoring a version changes, as a diff: what comes back, what reads
 * differently and what goes. Core names every item and value. */
export function RestoreDiff({
  preview,
  locale,
}: {
  preview: RestorePreview;
  locale: string;
}) {
  const show = (value: RestoreText): ReactNode => {
    switch (value.kind) {
      case "text":
        return value.text;
      case "label":
        return t(value.key as MessageKey);
      case "date":
        return formatDay(value.date, locale);
      case "color":
        return <span style={{ color: value.color }}>●</span>;
    }
  };
  const side = (words: RestoreText[]) =>
    words.length
      ? words.map((word, index) => (
          <Fragment key={index}>
            {index > 0 && " "}
            {show(word)}
          </Fragment>
        ))
      : t("restorePreview.default");
  const field = ({ name, before, after }: RestoreField, index: number) => {
    const values = before.length > 0 || after.length > 0;
    if (!name && !values) return null;
    return (
      <div key={index}>
        {name && show(name)}
        {values && (
          <>
            {name && " "}
            <del>{side(before)}</del>
            {" → "}
            <ins>{side(after)}</ins>
          </>
        )}
      </div>
    );
  };
  return (
    <div className="restoreDiff">
      <div className="restoreDiffItems">
        {EFFECTS.map(({ effect, title, sign }) => {
          const items = preview.changes[effect];
          if (!items.length) return null;
          return (
            <section key={effect} className={effect}>
              <h3>{t(title)}</h3>
              <ul>
                {items.map((item, index) => (
                  <li key={index} data-sign={sign}>
                    <b>{show(item.name)}</b>
                    <small>
                      {t(KINDS[item.kind])}
                      {item.detail && <> · {show(item.detail)}</>}
                    </small>
                    {item.fields.map(field)}
                  </li>
                ))}
              </ul>
            </section>
          );
        })}
      </div>
      <p className="muted">{t("restorePreview.everyDevice")}</p>
      {preview.unsaved && (
        <p className="danger">{t("settings.backup.restoreIsFinal")}</p>
      )}
    </div>
  );
}
