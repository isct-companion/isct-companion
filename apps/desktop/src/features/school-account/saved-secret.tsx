import { Check, Copy, Eye, EyeOff } from "lucide-react";
import { useEffect, useRef, useState, type ComponentProps } from "react";
import type { SavedSecret } from "../../generated/persistence";
import { t } from "../../i18n";
import { desktopBridge } from "../../api/native";
import { errorCode } from "../../api/native-error";
import { notify } from "../../stores/notifications";
import {
  ActionIcon,
  type ActionIconProps,
  PasswordInput,
  Tooltip,
} from "@mantine/core";
import { IconButton } from "../../components/ui";
import { useBriefFlag } from "../../hooks/use-brief-flag";

const SAVED_SECRET = "••••••••";

/** Runs a copy and says so for two seconds. Closing the system's prompt is
 * the person's own answer, so it says nothing. */
export function useSecretCopy() {
  const [copied, setCopied] = useBriefFlag();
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
 * more. It is hidden again when the window is hidden or the page is left.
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
      // A page left keeps its state (KeptPage) but hears of no hiding.
      hide();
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
    value,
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

export function SecretCopyButton({
  copied,
  disabled,
  onCopy,
  label = t("settings.schoolAccounts.copy"),
  size,
}: {
  copied: boolean;
  disabled: boolean;
  onCopy: () => void;
  label?: string;
  size?: ActionIconProps["size"];
}) {
  const shown = copied ? t("settings.credentialImport.copied") : label;
  const Glyph = copied ? Check : Copy;
  return (
    <Tooltip label={shown}>
      <ActionIcon
        size={size}
        aria-label={shown}
        disabled={disabled}
        onClick={onCopy}
      >
        <Glyph size={16} strokeWidth={1.75} aria-hidden />
      </ActionIcon>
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
  kept: boolean;
  value: string;
  onEdit?: (value: string) => void;
} & Omit<
  ComponentProps<typeof PasswordInput>,
  "value" | "onChange" | "placeholder" | "visible" | "onVisibilityChange"
>) {
  const [typedShown, setTypedShown] = useState(false);
  const standing = kept && !value;
  return (
    <PasswordInput
      {...props}
      value={value || saved.value || ""}
      placeholder={kept ? SAVED_SECRET : ""}
      visible={standing ? saved.value !== null : typedShown}
      onVisibilityChange={setTypedShown}
      // The system must let a saved password out first, which can take a
      // moment, so its eye is ours; the copy button goes after it.
      rightSectionWidth={standing ? 64 : undefined}
      rightSection={
        standing && (
          <>
            <IconButton
              size="sm"
              label={t(
                saved.value === null
                  ? "common.showPassword"
                  : "common.hidePassword",
              )}
              aria-pressed={saved.value !== null}
              disabled={props.disabled || saved.busy}
              onClick={() =>
                saved.value === null ? void saved.show() : saved.hide()
              }
            >
              {saved.value === null ? (
                <Eye size={16} strokeWidth={1.75} aria-hidden />
              ) : (
                <EyeOff size={16} strokeWidth={1.75} aria-hidden />
              )}
            </IconButton>
            <SecretCopyButton
              copied={saved.copied}
              disabled={saved.busy}
              onCopy={() => void saved.copy()}
            />
          </>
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
