import { workspaceActions } from "./workspace";

/** This device's on-demand choice, which the next launch reads. */
export const saveVpnOnDemand = (enabled: boolean) =>
  workspaceActions.setSettings({ campusVpnOnDemand: enabled });

/** This device's publisher list; `undefined` stores the default. */
export const saveVpnPublishers = (list: string[] | undefined) =>
  // `null` clears the stored list (Core: a null field is cleared).
  workspaceActions.setSettings({
    campusVpnPublishers: list ?? null,
  });
