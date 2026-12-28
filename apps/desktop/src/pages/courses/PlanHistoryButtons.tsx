import { useEffect } from "react";
import { Redo2, Undo2 } from "lucide-react";
import { useEventListener } from "usehooks-ts";
import { Button, Tooltip } from "../../components/ui";
import { t } from "../../i18n";
import { historyKeys, historyShortcut, inTextField } from "../../lib/shortcuts";
import type { workspaceActions } from "../../store/workspace";
import { nativeOs } from "../../platform/desktop-bridge";
import {
  readPlanHistory,
  stepPlan,
  usePlanHistory,
} from "../../store/plan-edits";

/** Undo and Redo over the plan's edits, as buttons and as the platform's
 * keys while the planner is shown. A text field keeps its own Undo. */
export function PlanHistoryButtons({
  active,
  mutate,
}: {
  active: boolean;
  mutate: typeof workspaceActions.mutate;
}) {
  const history = usePlanHistory();
  useEffect(() => {
    if (active) void readPlanHistory();
  }, [active]);
  const step = (back: boolean) => {
    if ((back ? history.undo : history.redo) !== null)
      void stepPlan(mutate, back);
  };
  useEventListener("keydown", (event) => {
    if (!active || event.defaultPrevented || inTextField(event.target)) return;
    const action = historyShortcut(event, nativeOs());
    if (!action) return;
    event.preventDefault();
    step(action === "undo");
  });
  const button = (back: boolean) => {
    const label = t(back ? "common.undo" : "common.redo");
    const keys = historyKeys(back ? "undo" : "redo", nativeOs());
    const Icon = back ? Undo2 : Redo2;
    return (
      <Tooltip label={`${label} (${keys})`}>
        <Button
          variant="default"
          aria-label={label}
          disabled={(back ? history.undo : history.redo) === null}
          onClick={() => step(back)}
        >
          <Icon size={14} aria-hidden />
        </Button>
      </Tooltip>
    );
  };
  return (
    <Button.Group>
      {button(true)}
      {button(false)}
    </Button.Group>
  );
}
