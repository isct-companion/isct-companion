import { useState } from "react";
import type { Page } from "../../lib/route-contract";

/** The diagnostic build selects its own presenter at Vite resolution time. */
export type WebContext = {
  page?: Page;
  url: string;
  request: number;
  agentOperationId?: number;
};
export type WebNavigation = {
  webContext: WebContext | null;
  clearWebContext: () => void;
  openWeb: (url: string, from?: "home" | "lectures") => void;
  failWebOpen?: (id: number) => void;
};
export const presentSchoolWebOpen:
  | typeof import("./useDiagnosticSchoolWebNavigation").presentSchoolWebOpen
  | undefined = undefined;
export const abandonSchoolWebOpen:
  ((id: number, failed: boolean) => void) | undefined = undefined;

export function useSchoolWebNavigation(
  _ready: boolean,
  _page: Page,
  showWeb: () => void | Promise<void>,
): WebNavigation {
  const [webContext, setWebContext] = useState<WebContext | null>(null);
  return {
    webContext,
    clearWebContext: () => setWebContext(null),
    openWeb(url, from = "home") {
      setWebContext({ page: from, url, request: Date.now() });
      void showWeb();
    },
  };
}
