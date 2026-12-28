import { t } from "../i18n";
import { Stack, Text } from "@mantine/core";
import styles from "./release-notes.module.scss";

/** The update prompt's message: what is available, then the changes the
 * release notes list. Without notes it is the message alone. */
export function UpdateMessage({
  message,
  notes,
}: {
  message: string;
  notes?: readonly string[] | null;
}) {
  return (
    <Stack gap="space-4">
      <Text size="sm">{message}</Text>
      {notes && notes.length > 0 && (
        <Stack gap="space-2">
          <Text size="sm" fw={600}>
            {t("appUpdate.prompt.whatsNew")}
          </Text>
          <ul className={styles.releaseNotes}>
            {notes.map((note, index) => (
              <li key={index}>{note}</li>
            ))}
          </ul>
        </Stack>
      )}
    </Stack>
  );
}
