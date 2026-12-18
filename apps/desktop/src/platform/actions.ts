import { t } from "../i18n";
import type { Platform } from "./capabilities";
export type AppAction =
  | "change-local-preference"
  | "edit-academic-data"
  | "edit-calendar-advanced"
  | "customize-school-site";
export type ActionDecision = { allowed: boolean; reason: string };
export function can(action: AppAction, platform: Platform): ActionDecision {
  if (platform === "browser-preview" && action === "edit-academic-data")
    return {
      allowed: false,
      reason: t("platformAction.theBrowserPreviewIsRead"),
    };
  if (
    platform !== "native-desktop" &&
    (action === "edit-calendar-advanced" || action === "customize-school-site")
  )
    return {
      allowed: false,
      reason: t("platformAction.thisAdvancedWorkflowIsAvailable"),
    };
  return { allowed: true, reason: t("platformAction.availableOnThisPlatform") };
}
export function requireAction(action: AppAction, platform: Platform): void {
  const decision = can(action, platform);
  if (!decision.allowed) throw new Error(decision.reason);
}
export async function performAction<T>(
  action: AppAction,
  platform: Platform,
  operation: () => T | Promise<T>,
): Promise<T> {
  requireAction(action, platform);
  return operation();
}
