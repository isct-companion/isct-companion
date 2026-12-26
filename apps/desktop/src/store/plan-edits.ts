import { create } from "zustand";
import type { PlanEdit, PlanHistoryState } from "../generated/persistence";
import type {
  CoreWorkspaceCommit,
  WorkspaceIntent,
} from "../lib/workspace-intents";
import { notify } from "../components/notifications/notify";
import { getDesktopBridge } from "../platform/desktop-bridge";

type Mutate = (intent: WorkspaceIntent) => Promise<CoreWorkspaceCommit>;

/** What Core's plan history would undo and redo, as Core last answered. */
export const usePlanHistory = create<PlanHistoryState>(() => ({
  undo: null,
  redo: null,
}));

/** Reads Core's plan history again, for a planner coming into view and after
 * a refused step; a committed one answers it itself. */
export async function readPlanHistory() {
  const bridge = getDesktopBridge();
  usePlanHistory.setState(
    bridge ? await bridge.planHistory() : { undo: null, redo: null },
  );
}

/** Commits a plan edit, Undo or Redo, and keeps the history Core answers. */
async function commitPlan(mutate: Mutate, intent: WorkspaceIntent) {
  const commit = await mutate(intent);
  if (commit.planHistory) usePlanHistory.setState(commit.planHistory);
  return commit;
}

/** Changes the draft plan as one step. With a `message`, the notice offers to
 * undo exactly that step. Answers the step Core recorded, for an Undo of its
 * own; none when the edit changed nothing. */
export async function editPlan(
  mutate: Mutate,
  edit: PlanEdit,
  message?: string,
): Promise<number | null> {
  const { planStep } = await commitPlan(mutate, { kind: "editPlan", edit });
  if (message && planStep !== null)
    notify.undoable(message, () => void stepPlan(mutate, true, planStep));
  return planStep;
}

/** Undo (`back`) or Redo of the plan's last step, or of `step` only.
 * Answers whether Core took it; a refusal is shown as an error. */
export async function stepPlan(
  mutate: Mutate,
  back: boolean,
  step: number | null = null,
): Promise<boolean> {
  try {
    await commitPlan(mutate, {
      kind: back ? "undoPlanEdit" : "redoPlanEdit",
      step,
    });
    return true;
  } catch (error) {
    notify.error(error);
    // A plan changed since leaves Core no step to go back to.
    await readPlanHistory();
    return false;
  }
}
