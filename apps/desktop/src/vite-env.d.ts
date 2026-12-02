/// <reference types="vite/client" />

/** Chosen at build time from config/oauth-clients.yaml by Tauri target. */
declare const __GOOGLE_DRIVE_CLIENT_ID__: string;

/** package.json version, compiled in by Vite. */
declare const __APP_VERSION__: string;

interface ImportMetaEnv {
  /** The desktop OS this frontend is compiled for (vite.config.ts, from the
   * Tauri target). A branch on it is resolved at build time, so code only the
   * other OS runs is not bundled. */
  readonly ISCT_TARGET_OS: "macos" | "windows";
}
