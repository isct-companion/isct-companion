import { CircleCheck, Eye, EyeOff, Pin } from "lucide-react";
import type { MenuAction } from "../../components/ui";
import type { AssignmentState } from "../../generated/persistence";
import { t, type MessageKey } from "../../i18n";
import { assignmentRowStatus } from "../../lib/academic";
import type { Assignment } from "../../lib/model";
import { notify } from "../../stores/notifications";
import { workspaceActions } from "../../stores/workspace";

type Mark = "hidden" | "pinned" | "done";
/** What the notice says once a mark is on or off. */
const said: Record<Mark, readonly [on: MessageKey, off: MessageKey]> = {
  hidden: ["app.hidTitle", "app.shownTitle"],
  pinned: ["app.pinnedTitle", "app.unpinnedTitle"],
  done: ["app.markedDoneTitle", "app.markedNotDoneTitle"],
};

/** Hides, pins or marks done an assignment on the person's own lists, with
 * an undo. */
export function markAssignment(
  { id, title }: Pick<Assignment, "id" | "title">,
  mark: Mark,
  on: boolean,
) {
  const set = (value: boolean) =>
    workspaceActions.mutate({
      kind: "setAssignmentMark",
      assignmentId: id,
      [mark]: value,
    });
  void set(on).then(
    () =>
      notify.undoable(
        t(said[mark][on ? 0 : 1], { title }),
        () => void set(!on).catch(notify.error),
      ),
    notify.error,
  );
}

/** The right-click menu of an assignment's row, as on the phones. */
export function assignmentMenu(
  assignment: Assignment,
  state: AssignmentState | undefined,
): MenuAction[] {
  const { finished, doneOffered } = assignmentRowStatus(state);
  const { hidden = false, pinned = false } = assignment;
  const done = state === "done";
  const action = (
    mark: Mark,
    on: boolean,
    label: string,
    icon: MenuAction["icon"],
  ): MenuAction => ({
    label,
    icon,
    run: () => markAssignment(assignment, mark, on),
  });
  if (hidden) return [action("hidden", false, t("common.restore"), Eye)];
  return [
    ...(doneOffered
      ? [
          action(
            "done",
            !done,
            t(done ? "common.markNotDone" : "common.markDone"),
            CircleCheck,
          ),
        ]
      : []),
    ...(pinned || !finished
      ? [
          action(
            "pinned",
            !pinned,
            t(pinned ? "common.unpin" : "common.pin"),
            Pin,
          ),
        ]
      : []),
    action("hidden", true, t("common.hide"), EyeOff),
  ];
}
