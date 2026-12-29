import {
  Button,
  Group,
  Text,
  type ButtonProps,
  type GroupProps,
} from "@mantine/core";
import type { ComponentProps, ReactNode } from "react";
import { t } from "../../i18n";

/** How a form ends: why it could not be saved, then its buttons, Cancel
 * before the main one. */
export function FormActions({
  error,
  start,
  cancel,
  onCancel,
  submit = t("common.save"),
  submitProps,
  busy,
  mt,
}: {
  error?: ReactNode;
  /** At the far end from the main button: what deletes or resets. */
  start?: ReactNode;
  /** The way out beside the main button, in place of Cancel. */
  cancel?: ReactNode;
  onCancel?: () => void;
  /** The main button's label; `false` leaves the button out. */
  submit?: ReactNode;
  submitProps?: ButtonProps &
    Pick<ComponentProps<"button">, "type" | "onClick">;
  /** While it saves, neither button does anything. */
  busy?: boolean;
  mt?: GroupProps["mt"];
}) {
  return (
    <>
      {error && (
        <Text size="sm" c="danger" role="alert" mt={mt}>
          {error}
        </Text>
      )}
      <Group component="footer" justify="flex-end" gap="space4" mt={mt}>
        {start && (
          <Group gap="space4" me="auto">
            {start}
          </Group>
        )}
        {cancel}
        {onCancel && (
          <Button
            variant="subtle"
            color="muted"
            disabled={busy}
            onClick={onCancel}
          >
            {t("common.cancel")}
          </Button>
        )}
        {submit !== false && (
          <Button
            type="submit"
            {...submitProps}
            disabled={busy || submitProps?.disabled}
          >
            {submit}
          </Button>
        )}
      </Group>
    </>
  );
}
