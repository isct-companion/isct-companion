import { getDesktopBridge } from "../platform/desktop-bridge";

function report(message: string) {
  void getDesktopBridge()
    ?.recordApplicationError?.(message)
    .catch(() => undefined);
}

export function listenForApplicationErrors() {
  const error = (event: ErrorEvent) => report(event.message);
  const rejection = (event: PromiseRejectionEvent) =>
    report(
      event.reason instanceof Error
        ? event.reason.message
        : String(event.reason),
    );
  window.addEventListener("error", error);
  window.addEventListener("unhandledrejection", rejection);
  return () => {
    window.removeEventListener("error", error);
    window.removeEventListener("unhandledrejection", rejection);
  };
}

/** React catches render failures before the global error listeners see them. */
export function reportPageCrash(
  page: string,
  error: Error,
  componentStack?: string | null,
) {
  const message = error?.message ?? String(error);
  const title = error?.name ? `${error.name}: ${message}` : message;
  // V8 repeats the exception before its frames. WebKit starts with a frame.
  const rawStack = error?.stack;
  const stack = rawStack?.startsWith(`${title}\n`)
    ? rawStack.slice(title.length + 1)
    : rawStack;
  // Reserve room for both stacks in the native log's 2048-character entry.
  report(
    [
      `[${page}] page crashed: ${title.slice(0, 400)}`,
      stack?.slice(0, 800),
      componentStack && `React:${componentStack.slice(0, 800)}`,
    ]
      .filter(Boolean)
      .join("\n"),
  );
  if (import.meta.env.ISCT_INTERACTION_TRACE)
    void import("./interaction-trace").then(({ traceEvent }) =>
      traceEvent("error", {
        source: `page ${page}`,
        message,
        stack: rawStack?.split("\n").slice(0, 12).join("\n"),
        componentStack: componentStack?.split("\n").slice(0, 25).join("\n"),
      }),
    );
}
