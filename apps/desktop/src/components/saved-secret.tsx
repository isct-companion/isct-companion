import { Check, Copy } from "lucide-react";
import { useEffect, useRef, useState, type ComponentProps } from "react";
import { useTimeout } from "usehooks-ts";
import type { SavedSecret } from "../generated/persistence";
import { t } from "../i18n";
import { desktopBridge } from "../platform/native";
import { errorCode } from "../platform/native-error";
import { notify } from "./notifications/notify";
import { Button, PasswordInput, Tooltip } from "./ui";

/** What a saved secret shows in its empty field. */
const SAVED_SECRET = "••••••••";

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
  // Counts the hidings: a prompt answered after one shows nothing.
  const hidings = useRef(0);
  const hide = () => {
    hidings.current += 1;
    setValue(null);
  };
  useEffect(() => {
    const hidden = () => {
      if (document.hidden) hide();
    };
    document.addEventListener("visibilitychange", hidden);
    const stop = desktopBridge?.onSavedSecretsHidden(hide);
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
    hide,
    show: () =>
      asking(async () => {
        const before = hidings.current;
        try {
          const text = (await desktopBridge?.readSavedSecret(secret)) ?? null;
          if (hidings.current === before) setValue(text);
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

/** A password field with a saved password behind it. While `kept` and empty it
 * stands for the saved one: the eye and the copy button then reach that, and
 * the first edit replaces it. */
export function SavedPasswordInput({
  saved,
  kept,
  value,
  onEdit,
  ...props
}: {
  saved: ReturnType<typeof useSavedSecret>;
  /** A password is saved. */
  kept: boolean;
  /** What was typed to replace it. */
  value: string;
  onEdit?: (value: string) => void;
} & Omit<
  ComponentProps<typeof PasswordInput>,
  | "value"
  | "onChange"
  | "placeholder"
  | "shown"
  | "onShownChange"
  | "revealing"
  | "trailing"
>) {
  const [typedShown, setTypedShown] = useState(false);
  const standing = kept && !value;
  return (
    <PasswordInput
      {...props}
      value={value || saved.value || ""}
      placeholder={kept ? SAVED_SECRET : ""}
      shown={standing ? saved.value !== null : typedShown}
      onShownChange={(shown) => {
        if (!standing) setTypedShown(shown);
        else if (shown) void saved.show();
        else saved.hide();
      }}
      revealing={saved.busy}
      trailing={
        standing && (
          <SecretCopyButton
            copied={saved.copied}
            disabled={saved.busy}
            onCopy={() => void saved.copy()}
          />
        )
      }
      onChange={(event) => {
        // Editing a password on screen keeps it there; a new one starts hidden.
        if (standing) setTypedShown(saved.value !== null);
        saved.hide();
        onEdit?.(event.target.value);
      }}
    />
  );
}
