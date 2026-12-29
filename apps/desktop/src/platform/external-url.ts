import { desktopBridge } from "@app/api/desktop-bridge";

/**
 * Opens a URL in the system browser. A plain `target="_blank"` link does
 * nothing in the app, so this goes through the native opener.
 */
export const openExternalUrl = (url: string) => desktopBridge.openExternal(url);
