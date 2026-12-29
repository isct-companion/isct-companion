import { useState } from "react";
import { Button } from "@mantine/core";
import { useToolStatus } from "../../hooks/use-tool-status";
import { t } from "../../i18n";
import { errorText } from "../../lib/error-text";
import { notify } from "../../stores/notifications";

/** A tool that has a state to check and one thing to do: `run` keeps what the
 * last press led to in `result`, until the next press or check: a function, so its
 * words follow a language switch. A failure also shows as a notice. */
export function useToolRun<T>(read: () => Promise<T | undefined>) {
  const { status, setStatus, checking, check } = useToolStatus(read);
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<() => string>();
  const run = async (action: () => Promise<(() => string) | undefined>) => {
    setRunning(true);
    setResult(undefined);
    try {
      const said = await action();
      setResult(() => said);
    } catch (error) {
      setResult(() => () => errorText(error));
      notify.error(error);
    } finally {
      setRunning(false);
    }
  };
  // The page checks when shown; this is for a change made since.
  const checkAgain = !running && (
    <Button
      variant="light"
      disabled={checking}
      onClick={() => {
        setResult(undefined);
        void check();
      }}
    >
      {t("tools.checkAgain")}
    </Button>
  );
  return {
    status,
    setStatus,
    checking,
    check,
    running,
    run,
    result: result?.(),
    checkAgain,
  };
}
