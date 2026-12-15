import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";
import type { SchoolOtpCode as OtpCode } from "../generated/persistence";
import { t } from "../i18n";
import { desktopBridge } from "../platform/native";
import { useSecretCopy } from "./saved-secret";
import { Button, Text, Tooltip } from "./ui";

/** The current code in the settings row, always in view: the digits and the
 * button both copy it, and the ring counts down to the next one. */
export function SchoolOtpCode({ disabled }: { disabled: boolean }) {
  const [current, setCurrent] = useState<OtpCode | null>(null);
  const [seconds, setSeconds] = useState(0);
  const [unavailable, setUnavailable] = useState(false);
  const { copied, copy } = useSecretCopy();

  useEffect(() => {
    let shown: OtpCode | null = null;
    let timer: ReturnType<typeof setTimeout>;
    // Only the latest round goes on; the ones before it end at their await.
    let round = 0;
    const tick = async (own: number) => {
      if (!shown || shown.expiresAt * 1000 <= Date.now()) {
        const next = await desktopBridge?.schoolOtpCode().catch(() => null);
        if (own !== round) return;
        shown = next ?? null;
        setCurrent(shown);
        setUnavailable(!shown);
        if (!shown) return;
      }
      const now = Date.now();
      setSeconds(Math.max(0, Math.ceil((shown.expiresAt * 1000 - now) / 1000)));
      timer = setTimeout(() => void tick(own), 1000 - (now % 1000));
    };
    // Timers stand still while the window is hidden or the computer sleeps,
    // so a window coming back starts over at once.
    const restart = () => {
      clearTimeout(timer);
      round += 1;
      if (document.hidden) {
        shown = null;
        setCurrent(null);
      } else void tick(round);
    };
    restart();
    document.addEventListener("visibilitychange", restart);
    window.addEventListener("focus", restart);
    return () => {
      round += 1;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", restart);
      window.removeEventListener("focus", restart);
    };
  }, []);

  if (unavailable)
    return (
      <Text role="status" size="sm">
        {t("settings.otp.codeUnavailable")}
      </Text>
    );
  const copyCode = () =>
    current &&
    void copy(() =>
      desktopBridge?.copyShownSecret(current.otp, current.expiresAt),
    );
  // Grouped as authenticators show it: 123 456.
  const half = current ? Math.floor(current.otp.length / 2) : 3;
  const otp = current?.otp ?? "······";
  const copyLabel = t(
    copied ? "settings.credentialImport.copied" : "settings.otp.copyCode",
  );
  return (
    <div className="schoolOtpCode" aria-busy={!current || undefined}>
      <button
        type="button"
        className="schoolOtpCodeDigits"
        aria-label={
          current
            ? `${t("settings.otp.currentCode")} ${otp}, ${t("settings.otp.copyCode")}`
            : t("common.loading")
        }
        data-pending={!current || undefined}
        data-trace-sensitive
        disabled={disabled || !current}
        onClick={copyCode}
      >
        <span>{otp.slice(0, half)}</span>
        <span>{otp.slice(half)}</span>
      </button>
      {current ? (
        <OtpCountdown
          key={current.expiresAt}
          expiresAt={current.expiresAt}
          seconds={seconds}
          period={current.period}
        />
      ) : (
        <div className="schoolOtpCountdown" />
      )}
      <Tooltip label={copyLabel}>
        <Button
          size="xs"
          variant="subtle"
          color="gray"
          className="uiInputAction"
          aria-label={copyLabel}
          disabled={disabled || !current}
          onClick={copyCode}
        >
          {copied ? (
            <Check size={16} strokeWidth={1.75} aria-hidden />
          ) : (
            <Copy size={16} strokeWidth={1.75} aria-hidden />
          )}
        </Button>
      </Tooltip>
    </div>
  );
}

/** What is left of the time step, as a ring that empties with the seconds
 * inside it. The ring runs on one CSS animation per code, started at the
 * share already spent, so it moves smoothly between the once-a-second
 * renders; it turns to the danger colour for the last five seconds. */
function OtpCountdown({
  expiresAt,
  seconds,
  period,
}: {
  expiresAt: number;
  seconds: number;
  period: number;
}) {
  const [spent] = useState(() =>
    Math.max(0, period - (expiresAt * 1000 - Date.now()) / 1000),
  );
  return (
    <div
      className="schoolOtpCountdown"
      role="timer"
      aria-label={t("settings.otp.expiresIn", { seconds })}
      data-ending={seconds <= 5 || undefined}
    >
      <svg viewBox="0 0 36 36" aria-hidden="true">
        <circle className="schoolOtpCountdownTrack" cx="18" cy="18" r="16" />
        <circle
          className="schoolOtpCountdownLeft"
          cx="18"
          cy="18"
          r="16"
          pathLength={1}
          style={{
            animationDuration: `${period}s`,
            animationDelay: `-${spent}s`,
          }}
        />
      </svg>
      <span aria-hidden="true">{seconds}</span>
    </div>
  );
}
