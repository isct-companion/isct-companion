import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";
import { useTimeout } from "usehooks-ts";
import type { SavedSecret } from "../generated/persistence";
import { t } from "../i18n";
import { desktopBridge } from "../platform/native";
import { errorCode } from "../platform/native-error";
import { notify } from "./notifications/notify";
import { Button, Tooltip } from "./ui";

/** What a saved secret shows in its empty field. */
export const SAVED_SECRET = "••••••••";

/** Runs a copy and says so for two seconds. Closing the system's prompt is
 * the person's own answer, so it says nothing. */
export function useSecretCopy() {
  const [copied, setCopied] = useState(false);
  useTimeout(() => setCopied(false), copied ? 2000 : null);
  const copy = async (run: () => Promise<void> | undefined) => {
    try {
      await run();
      setCopied(true);
    } catch (error) {
      setCopied(false);
      if (errorCode(error) !== "cancelled") notify.error(error);
    }
  };
  return { copied, copy };
}

/**
 * A saved secret the person can show or copy. Core reads it only after the
 * system confirmed the device's owner; once shown, copying it asks nothing
 * more. It is hidden again when the window is, and gone with the page.
 */
export function useSavedSecret(secret: SavedSecret) {
  const [value, setValue] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { copied, copy } = useSecretCopy();
  useEffect(() => {
    const hidden = () => {
      if (document.hidden) setValue(null);
    };
    document.addEventListener("visibilitychange", hidden);
    const stop = desktopBridge?.onSavedSecretsHidden(() => setValue(null));
    return () => {
      document.removeEventListener("visibilitychange", hidden);
      stop?.();
    };
  }, []);
  const asking = async (run: () => Promise<void>) => {
    setBusy(true);
    try {
      await run();
    } finally {
      setBusy(false);
    }
  };
  return {
    /** The plain text while it is shown. */
    value,
    /** The system's prompt is open. */
    busy,
    copied,
    hide: () => setValue(null),
    show: () =>
      asking(async () => {
        try {
          setValue((await desktopBridge?.readSavedSecret(secret)) ?? null);
        } catch (error) {
          if (errorCode(error) !== "cancelled") notify.error(error);
        }
      }),
    copy: () =>
      asking(() =>
        copy(() =>
          value === null
            ? desktopBridge?.copySavedSecret(secret)
            : desktopBridge?.copyShownSecret(value),
        ),
      ),
  };
}

/** The copy button after the eye in a password field. */
export function SecretCopyButton({
  copied,
  disabled,
  onCopy,
}: {
  copied: boolean;
  disabled: boolean;
  onCopy: () => void;
}) {
  const label = t(
    copied
      ? "settings.credentialImport.copied"
      : "settings.schoolAccounts.copy",
  );
  const Glyph = copied ? Check : Copy;
  return (
    <Tooltip label={label}>
      <Button
        variant="subtle"
        color="gray"
        className="uiInputAction"
        aria-label={label}
        disabled={disabled}
        onClick={onCopy}
      >
        <Glyph size={16} strokeWidth={1.75} aria-hidden />
      </Button>
    </Tooltip>
  );
}
