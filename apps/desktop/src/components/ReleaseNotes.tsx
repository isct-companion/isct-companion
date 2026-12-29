import { t } from "@app/i18n";
import { List, Stack, Text } from "@mantine/core";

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
    <Stack gap="space4">
      <Text size="sm">{message}</Text>
      {notes && notes.length > 0 && (
        <Stack gap="space2">
          <Text size="sm" fw={600}>
            {t("appUpdate.prompt.whatsNew")}
          </Text>
          {/* A long list scrolls inside the dialog, which keeps its buttons
              in view. */}
          <List
            size="xs"
            spacing="space2"
            mah="40vh"
            style={{ overflowY: "auto" }}
          >
            {notes.map((note, index) => (
              <List.Item key={index}>{note}</List.Item>
            ))}
          </List>
        </Stack>
      )}
    </Stack>
  );
}
