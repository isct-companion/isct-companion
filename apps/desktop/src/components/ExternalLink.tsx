import type { AnchorHTMLAttributes, MouseEvent, ReactNode } from "react";
import { openExternalUrl } from "../platform/external-url";
import { t } from "../i18n";
import { Tooltip } from "./ui";

/** The one cue that a control leaves the app for the system browser. In-app
 * navigation uses "›" instead. */
export const ExternalCue = () => (
  <span className="externalCue" aria-hidden>
    {" ↗"}
  </span>
);

/** An `<a>` that opens its `href` in the system browser. */
export function ExternalLink({
  href,
  onClick,
  ...props
}: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) {
  return (
    <a
      {...props}
      href={href}
      rel="noreferrer"
      onClick={(event: MouseEvent<HTMLAnchorElement>) => {
        onClick?.(event);
        if (event.defaultPrevented) return;
        event.preventDefault();
        void openExternalUrl(href).catch(() => undefined);
      }}
    />
  );
}

/** Opens in the app's Web page; the ↗ next to it opens the system browser. */
export function OfficialLink({
  url,
  label,
  openWeb,
}: {
  url: string;
  label: ReactNode;
  openWeb: (url: string) => void;
}) {
  return (
    <span className="officialLink">
      <button type="button" onClick={() => openWeb(url)}>
        {label}
      </button>
      <Tooltip label={t("common.openInBrowser")}>
        <button
          type="button"
          className="officialOutside"
          aria-label={t("common.openInBrowser")}
          onClick={() => void openExternalUrl(url).catch(() => undefined)}
        >
          ↗
        </button>
      </Tooltip>
    </span>
  );
}
