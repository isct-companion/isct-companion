import { listen } from "@tauri-apps/api/event";
import type { Presentation } from "../generated/persistence";
import { desktopBridge } from "./native";
import { invoke } from "./native-error";

/** Hands over each place the app is asked to show, one asked for before the
 * page listened included. */
export function onPresentation(show: (presentation: Presentation) => void) {
  if (!desktopBridge) return;
  let active = true;
  const listener = listen<Presentation>("present", (event) => {
    if (active) show(event.payload);
  });
  void listener
    .then(async () => {
      // What waited is handed over once, so a listener already gone must
      // not ask for it.
      if (!active) return;
      const waiting = await invoke<Presentation | null>("present_ready");
      if (waiting) show(waiting);
    })
    .catch((error) => console.error("A place was not shown", error));
  return () => {
    active = false;
    void listener.then(
      (dispose) => dispose(),
      () => {},
    );
  };
}
