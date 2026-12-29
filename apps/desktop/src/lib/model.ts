import { EMPTY_WORKSPACE } from "@app/generated/persistence";
import type { Quarter, Workspace } from "@app/generated/persistence";

export type * from "@app/generated/persistence";

export type TermId = `${number}-${Quarter}`;

function newDeviceId() {
  return (
    globalThis.crypto?.randomUUID?.() ??
    `device-${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`
  );
}

/** Core supplies every default, the term included; the shell only fills
 * launch-local identity and time. */
export function seedWorkspace(): Workspace {
  const workspace = structuredClone(EMPTY_WORKSPACE);
  workspace.deviceId = newDeviceId();
  return workspace;
}
