import { t, type MessageKey } from "../i18n";
import {
  Button,
  SegmentedControl,
  Switch,
  UnstyledButton,
} from "@mantine/core";
import { Disclosure, InfoTip } from "./ui";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { createContext, useContext, useId } from "react";
import { createPortal } from "react-dom";
import styles from "./forms.module.scss";
import clsx from "clsx";
import titleRow from "./title-row.module.scss";

/** Where the page on screen puts its title: its column's row at the top of
 * the window. */
export const SettingsTitleHost = createContext<HTMLElement | null>(null);

/** The page's title and its own controls, in the window's top row, and one
 * plain-language sentence about what the page is for. */
export function SettingsHeader({
  title,
  description,
  help,
  actions,
  back,
}: {
  title: MessageKey;
  description?: MessageKey;
  /** Explained behind a "?" beside the title. */
  help?: MessageKey;
  actions?: React.ReactNode;
  /** The page this one was opened from. */
  back?: { title: MessageKey; open: () => void };
}) {
  const host = useContext(SettingsTitleHost);
  return (
    <>
      {host &&
        createPortal(
          <>
            {back && (
              <Button
                variant="subtle"
                className={styles.settingsBack}
                onClick={back.open}
              >
                <ChevronLeft size={14} strokeWidth={1.75} aria-hidden />
                {t(back.title)}
              </Button>
            )}
            <h2>{t(title)}</h2>
            {help && <InfoTip label={t(title)}>{t(help)}</InfoTip>}
            <span className={titleRow.titleRowSpacer} />
            {actions}
          </>,
          host,
        )}
      {description && <p className={styles.settingsIntro}>{t(description)}</p>}
    </>
  );
}

/** A titled block of rows, like a grouped list in system settings. */
export function SettingsGroup({
  title,
  description,
  footer,
  children,
  tone,
}: {
  title?: MessageKey;
  /** Under the title, before the rows: how to use what follows. */
  description?: React.ReactNode;
  footer?: React.ReactNode;
  children: React.ReactNode;
  tone?: "danger";
}) {
  return (
    <section className={clsx(styles.settingsGroup, tone && styles[tone])}>
      {title && <h3>{t(title)}</h3>}
      {description && <p className={styles.groupDescription}>{description}</p>}
      {children}
      {footer && <p className={styles.groupFooter}>{footer}</p>}
    </section>
  );
}

/** Rarely needed options stay folded until asked for. */
export function MoreOptions({
  label = "forms.moreOptions",
  children,
}: {
  label?: MessageKey;
  children: React.ReactNode;
}) {
  // Settings search opens it to reach a row inside.
  return (
    <Disclosure className={styles.moreOptions} label={t(label)} keepMounted>
      {children}
    </Disclosure>
  );
}

/**
 * One setting. `id` makes it reachable from settings search. A row with a
 * single control is a label, so clicking its title operates the control;
 * rows holding several controls (`group`) must not be.
 */
export function Row({
  id,
  title,
  titleText,
  hint,
  children,
  group,
}: {
  id?: string;
  /** A catalog key; `titleText` instead holds text that is already final
   * (a date, a brand name). */
  title?: MessageKey;
  titleText?: string;
  hint?: React.ReactNode;
  children: React.ReactNode;
  group?: boolean;
}) {
  const labelId = useId();
  const text = (
    <span>
      <b id={labelId}>{title ? t(title) : titleText}</b>
      {hint && <small>{hint}</small>}
    </span>
  );
  return group ? (
    <div
      className={styles.row}
      data-row
      role="group"
      aria-labelledby={labelId}
      data-setting={id}
    >
      {text}
      {children}
    </div>
  ) : (
    <label className={styles.row} data-row data-setting={id}>
      {text}
      {children}
    </label>
  );
}

/** A row that opens another page: all of it is the button. */
export function LinkRow({
  id,
  title,
  hint,
  open,
}: {
  id?: string;
  title: MessageKey;
  hint?: React.ReactNode;
  open: () => void;
}) {
  return (
    <UnstyledButton
      className={clsx(styles.row, styles.rowLink)}
      data-row="link"
      data-setting={id}
      onClick={open}
    >
      <span>
        <b>{t(title)}</b>
        {hint && <small>{hint}</small>}
      </span>
      <ChevronRight size={16} strokeWidth={1.75} aria-hidden />
    </UnstyledButton>
  );
}

export function Toggle({
  checked,
  onChange,
  disabled,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <Switch
      className={styles.settingSwitch}
      disabled={disabled}
      checked={checked}
      onChange={(event) => onChange(event.currentTarget.checked)}
    />
  );
}

/** A short choice list shown as one control; use inside `Row group`.
 * Labels are shown as given so language names can stay in their own script. */
export function Choice<T extends string>({
  value,
  options,
  onChange,
  disabled,
}: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
  disabled?: boolean;
}) {
  return (
    <SegmentedControl
      className={styles.settingChoice}
      size="sm"
      disabled={disabled}
      value={value}
      data={options}
      onChange={(next) => onChange(next as T)}
    />
  );
}

/** Compact state line: a colored dot, a sentence and an optional action. */
export function Status({
  id,
  tone,
  children,
  action,
}: {
  id?: string;
  tone: "ok" | "idle" | "warn" | "error";
  children: React.ReactNode;
  action?: React.ReactNode;
}) {
  return (
    <div
      className={clsx(styles.settingsStatus, styles[tone])}
      role="status"
      data-setting={id}
    >
      <i aria-hidden />
      <span>{children}</span>
      {action}
    </div>
  );
}
