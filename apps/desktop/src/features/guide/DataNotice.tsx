import type { NoticeDialog } from "../../components/confirm";
import { DataNoticeLine } from "./guide";
import { t } from "../../i18n";

/** Shown once, before the user relies on collected school data, on a device
 * that has already seen the welcome sheet (which otherwise carries it). */
export function dataNoticeDialog(
  attempt: number,
  acknowledge: () => void,
): NoticeDialog {
  return {
    id: `data-notice:${attempt}`,
    title: t("dataNotice.beforeYouRelyOnThis"),
    // Only the button counts as having read it: neither a click outside nor
    // Escape may dismiss the notice as acknowledged.
    closeOnClickOutside: false,
    closeOnEscape: false,
    message: <DataNoticeLine />,
    choices: [{ id: "acknowledge", label: t("dataNotice.iUnderstand") }],
    onChoice: (choice) => {
      if (choice === "acknowledge") acknowledge();
    },
  };
}
