import { create } from "zustand";
import { t } from "@app/i18n";
import { errorText } from "@app/lib/error-text";

export type Notice = {
  id: string;
  message: string;
  action?: { label: string; run: () => void };
  undo?: boolean;
  /** An error is marked in the danger role; the shape stays the same. */
  tone?: "error";
  revision: number;
};

export const useNotices = create<{ items: Notice[] }>(() => ({ items: [] }));
let revision = 0;

const notifications = {
  show(notice: Omit<Notice, "revision">) {
    const entry = { ...notice, revision: ++revision };
    useNotices.setState(({ items }) => ({
      items: [...items.filter((item) => item.id !== entry.id), entry],
    }));
  },
};

export function closeNotice(notice: Notice) {
  const { items } = useNotices.getState();
  if (!items.includes(notice)) return false;
  useNotices.setState({ items: items.filter((item) => item !== notice) });
  return true;
}

export const useUndoAvailable = () =>
  useNotices(({ items }) => items.some((item) => item.undo));

type Action = { label: string; run: () => void };
const show = (message: string, action?: Action, tone?: "error") =>
  notifications.show({ id: "workspace-notice", message, action, tone });

let undoOperation = 0;

export const notify = {
  info: (message: string, action?: Action) => show(message, action),
  undoable: (message: string, undo: () => void) =>
    notifications.show({
      id: `undo-${++undoOperation}`,
      message,
      undo: true,
      action: { label: t("common.undo"), run: undo },
    }),
  error: (error: unknown, retry?: () => void) => {
    const message = errorText(error);
    show(
      message,
      retry && { label: t("app.retrySaving"), run: retry },
      "error",
    );
  },
};
