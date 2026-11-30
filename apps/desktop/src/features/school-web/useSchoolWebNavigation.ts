import {
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Page } from "../../lib/route-contract";

type WebContext = {
  page?: Page;
  url: string;
  request: number;
  agentOperationId?: number;
};

type PendingOpen = { operationId: number; url: string };

export function abandonSchoolWebOpen(operationId: number, failed: boolean) {
  void invoke("abandon_school_web_open", { operationId, failed }).catch(
    (error) => console.error("School web route cleanup failed", error),
  );
}

/** In-app links and MCP requests share the foreground Web tab and its return path. */
export function useSchoolWebNavigation(
  ready: boolean,
  page: Page,
  showWeb: () => void | Promise<void>,
) {
  const [webContext, setWebContext] = useState<WebContext | null>(null);
  const previousPage = useRef(page);
  const failWebOpen = useCallback((operationId: number) => {
    abandonSchoolWebOpen(operationId, true);
    setWebContext((current) =>
      current?.agentOperationId === operationId ? null : current,
    );
  }, []);
  const clearWebContext = () => {
    if (webContext?.agentOperationId)
      abandonSchoolWebOpen(webContext.agentOperationId, false);
    setWebContext(null);
  };
  const leftAgentRoute = useEffectEvent(() => {
    if (webContext?.agentOperationId) clearWebContext();
  });
  useEffect(() => {
    if (previousPage.current === "web" && page !== "web") leftAgentRoute();
    previousPage.current = page;
  }, [page]);
  const open = (
    url: string,
    from: Page | undefined,
    agentOperationId?: number,
  ) => {
    setWebContext({
      page: from,
      url,
      request: agentOperationId ?? Date.now(),
      agentOperationId,
    });
    void Promise.resolve(showWeb()).catch((error) => {
      if (agentOperationId) failWebOpen(agentOperationId);
      console.error("School web navigation failed", error);
    });
  };
  const present = useEffectEvent((request: PendingOpen) =>
    open(
      request.url,
      page === "web" ? webContext?.page : page,
      request.operationId,
    ),
  );
  useEffect(() => {
    if (!ready || !isTauri()) return;
    let active = true;
    let latest = 0;
    const read = async () => {
      const request = await invoke<PendingOpen | null>(
        "pending_school_web_open",
      );
      if (active && request && request.operationId > latest) {
        latest = request.operationId;
        present(request);
      }
    };
    const report = (error: unknown) =>
      console.error("School web route delivery failed", error);
    const listener = listen(
      "agent-school-web-open",
      () => void read().catch(report),
    );
    void listener
      .then(() => {
        if (active) return read();
      })
      .catch(report);
    return () => {
      active = false;
      void listener.then((dispose) => dispose(), report);
    };
  }, [ready]);

  return {
    webContext,
    clearWebContext,
    failWebOpen,
    openWeb: (url: string, from: "home" | "lectures" = "home") => {
      if (webContext?.agentOperationId)
        abandonSchoolWebOpen(webContext.agentOperationId, false);
      open(url, from);
    },
  };
}
