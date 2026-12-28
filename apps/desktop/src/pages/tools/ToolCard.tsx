import { Card, Group } from "@mantine/core";
import type { ReactNode } from "react";
import { t, type MessageKey } from "../../i18n";
import styles from "./tools.module.scss";

/** How the tool stands, as the colour of its status line (never a badge):
 * ok when it works, warn when the person has something to do, danger when
 * it failed; none for a neutral state. */
export type ToolTone = "ok" | "accent" | "warn" | "danger";

/** One tool: what it is, how it stands now and what can be done about it. */
export function ToolCard({
  icon,
  title,
  info,
  status,
  tone,
  note,
  actions,
  children,
}: {
  icon: ReactNode;
  title: MessageKey;
  /** Beside the title: what a curious reader can look up, on hover. */
  info?: ReactNode;
  status?: ReactNode;
  tone?: ToolTone;
  note?: MessageKey;
  actions: ReactNode;
  children?: ReactNode;
}) {
  return (
    <Card component="article" className={styles.toolCard}>
      <header>
        {icon}
        <h3>{t(title)}</h3>
        {info}
      </header>
      {status && (
        <div className={styles.toolCardStatus} data-tone={tone}>
          {status}
        </div>
      )}
      {note && <p className={styles.toolCardNote}>{t(note)}</p>}
      {children}
      <Group gap="space4" justify="flex-end" mt="auto" pt="space2">
        {actions}
      </Group>
    </Card>
  );
}
