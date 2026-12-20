import { Printer } from "lucide-react";
import { useState } from "react";
import { t, type MessageKey } from "../../i18n";
import { desktopBridge } from "../../platform/native";
import {
  nativeOs,
  type CampusPrinterStatus,
  type PrinterAccount,
} from "../../platform/desktop-bridge";
import { accountText } from "../../features/campus-print";
import { InfoTip, UiButton } from "../../components/ui";
import { ToolCard } from "./ToolCard";
import { errorText } from "../../lib/error-text";
import { useToolStatus } from "../../platform/use-tool-status";
import { useBriefFlag } from "../../components/use-brief-flag";

/** What the last Add said, kept as data so it follows a language switch. */
type Result =
  | { kind: "key"; key: MessageKey }
  | { kind: "account"; account: PrinterAccount }
  | { kind: "error"; text: string };

const resultText = (result: Result) =>
  result.kind === "key"
    ? t(result.key)
    : result.kind === "account"
      ? accountText(result.account)
      : result.text;

/**
 * The campus printer: Core verifies the Tokyo Tech account, tries the
 * printer and asks the system for its queue each time the page or the window
 * is shown again and on Check, never in the background. The system print
 * dialog sends jobs through the queue. Adding again stays possible once the
 * queue is there: it updates the queue in place, and the button says "Added"
 * for a moment after it worked.
 */
export function CampusPrinter({
  notify,
}: {
  notify: (message: string) => void;
}) {
  const windows = nativeOs() === "windows";
  const [added, setAdded] = useBriefFlag();
  const { status, setStatus, checking, check } =
    useToolStatus<CampusPrinterStatus>(async () =>
      desktopBridge?.campusPrinterStatus?.(),
    );
  const [adding, setAdding] = useState(false);
  const [result, setResult] = useState<Result>();

  const add = async () => {
    setAdding(true);
    setResult(undefined);
    try {
      const outcome = await desktopBridge?.installCampusPrinter?.(
        t("tools.campusPrinter.adminPrompt"),
      );
      if (!outcome) return;
      if (outcome.kind === "account") {
        setStatus((current) =>
          current ? { ...current, account: outcome.account } : current,
        );
        setResult({ kind: "account", account: outcome.account });
      } else if (outcome.kind === "added") {
        setAdded(true);
        void check();
      } else
        setResult({
          kind: "key",
          key:
            outcome.kind === "cancelled"
              ? "tools.campusPrinter.cancelled"
              : "tools.campusPrinter.couldNotAdd",
        });
    } catch (error) {
      const message = errorText(error);
      setResult({ kind: "error", text: message });
      notify(message);
    } finally {
      setAdding(false);
    }
  };

  const ready = status?.account.kind === "ready";
  const reachable = status?.reach === "reachable";
  // One line: what stops printing first, else that it can print and whose
  // ID it bills. An Add that did not work takes its place until the next
  // check.
  const line = checking
    ? t("settings.academicCalendar.checking")
    : result
      ? resultText(result)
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
      icon={<Printer aria-hidden strokeWidth={1.75} />}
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
      note="tools.campusPrinter.printerHint"
      actions={
        <>
          {/* The page checks when shown; this is for a change made since. */}
          {!adding && (
            <UiButton
              className="button small"
              disabled={checking}
              onClick={() => {
                setResult(undefined);
                void check();
              }}
            >
              {t("tools.checkAgain")}
            </UiButton>
          )}
          {ready && (
            <UiButton
              className="button small primary"
              disabled={adding || checking}
              aria-busy={adding || undefined}
              onClick={() => void add()}
            >
              {t(
                added
                  ? "tools.campusPrinter.added"
                  : "tools.campusPrinter.addSystemPrinter",
              )}
            </UiButton>
          )}
        </>
      }
    />
  );
}
