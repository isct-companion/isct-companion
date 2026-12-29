import { t } from "@app/i18n";

/** The copy to show for what a call threw; a native failure's message is
 * already its code's copy (`NativeError`). */
export const errorText = (error: unknown) =>
  error instanceof Error ? error.message : t("common.unknownError");
