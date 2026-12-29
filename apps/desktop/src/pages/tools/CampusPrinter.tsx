import { Printer } from "lucide-react";
import { t } from "../../i18n";
import { desktopBridge } from "../../api/desktop-bridge";
import { nativeOs, type CampusPrinterStatus } from "../../api/desktop-bridge";
import { accountText } from "../../features/campus-print";
import { Button } from "@mantine/core";
import { InfoTip } from "../../components/ui";
import { ToolCard } from "./ToolCard";
import { useToolRun } from "./use-tool-run";
import { useBriefFlag } from "../../hooks/use-brief-flag";

/**
 * The campus printer: Core verifies the Tokyo Tech account, tries the
 * printer and asks the system for its queue each time the page or the window
 * is shown again and on Check, never in the background. The system print
 * dialog sends jobs through the queue; adding again updates it in place.
 */
export function CampusPrinter() {
  const windows = nativeOs() === "windows";
  const [added, setAdded] = useBriefFlag();
  const {
    status,
    setStatus,
    checking,
    check,
    running: adding,
    run,
    result,
    checkAgain,
  } = useToolRun<CampusPrinterStatus>(async () =>
    desktopBridge.campusPrinterStatus(),
  );

  const add = () =>
    run(async () => {
      const outcome = await desktopBridge.installCampusPrinter(
        t("tools.campusPrinter.adminPrompt"),
      );
      if (outcome?.kind === "account") {
        setStatus((current) =>
          current ? { ...current, account: outcome.account } : current,
        );
        return () => accountText(outcome.account);
      }
      if (outcome?.kind === "added") {
        setAdded(true);
        void check();
        return undefined;
      }
      if (!outcome) return undefined;
      const key =
        outcome.kind === "cancelled"
          ? "tools.campusPrinter.cancelled"
          : "tools.campusPrinter.couldNotAdd";
      return () => t(key);
    });

  const ready = status?.account.kind === "ready";
  const reachable = status?.reach === "reachable";
  // One line: what stops printing first, else that it can print and whose
  // ID it bills. A failed Add takes its place until the next check.
  const line = checking
    ? t("settings.academicCalendar.checking")
    : result
      ? result
      : !status
        ? t("tools.campusPrinter.connectScienceTokyo")
        : !ready
          ? accountText(status.account)
          : !reachable
            ? t("tools.campusPrinter.connectScienceTokyo")
            : `${t(
                status.installed
                  ? "tools.campusPrinter.readyToPrint"
                  : "tools.campusPrinter.addToPrint",
              )} · ${accountText(status.account)}`;
  // Ready to print is the one good state; an account problem asks for
  // something from the person. An Add outcome stays neutral.
  const tone =
    checking || result || !status
      ? undefined
      : ready && reachable && status.installed
        ? "ok"
        : !ready
          ? "warn"
          : undefined;
  return (
    <ToolCard
      icon={Printer}
      title="tools.campusPrinter.campusPrinter"
      info={
        <InfoTip label={t("tools.campusPrinter.printerRulesLabel")}>
          {t(
            windows
              ? "tools.campusPrinter.printerRulesWindows"
              : "tools.campusPrinter.printerRulesMac",
          )}
        </InfoTip>
      }
      status={line}
      tone={tone}
      note={t("tools.campusPrinter.printerHint")}
      actions={
        <>
          {checkAgain}
          {ready && (
            <Button
              disabled={adding || checking}
              aria-busy={adding || undefined}
              onClick={() => void add()}
            >
              {t(
                added
                  ? "tools.campusPrinter.added"
                  : "tools.campusPrinter.addSystemPrinter",
              )}
            </Button>
          )}
        </>
      }
    />
  );
}
