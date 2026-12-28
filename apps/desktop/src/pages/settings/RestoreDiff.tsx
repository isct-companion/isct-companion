import type {
  RestoreEffect,
  RestoreField,
  RestorePreview,
  RestoreText,
} from "../../generated/persistence";
import { Fragment, type ReactNode } from "react";
import { t, type MessageKey } from "../../i18n";
import { formatDay } from "../../lib/civil-date";
import styles from "./settings.module.scss";

/** The sign before an item, as a diff marks its lines. */
const SIGNS: Record<RestoreEffect, string> = {
  returned: "+",
  changed: "~",
  removed: "−",
};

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
    <div className={styles.restoreDiff}>
      <div className={styles.restoreDiffItems}>
        {preview.changes.sections.map(({ effect, title, items }) => (
          <section key={effect} className={styles[effect]}>
            <h3>{show(title)}</h3>
            <ul>
              {items.map((item, index) => (
                <li key={index} data-sign={SIGNS[effect]}>
                  <b>{show(item.name)}</b>
                  <small>
                    {show(item.category)}
                    {item.detail && <> · {show(item.detail)}</>}
                  </small>
                  {item.fields.map(field)}
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
      <p className={styles.muted}>{t("restorePreview.everyDevice")}</p>
      {preview.unsaved && (
        <p className={styles.danger}>{t("settings.backup.restoreIsFinal")}</p>
      )}
    </div>
  );
}
