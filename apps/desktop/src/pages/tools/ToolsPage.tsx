import type { ComponentType } from "react";
import { TitleRow } from "../../components/TitleRow";
import { t } from "../../i18n";
import type { Platform } from "../../platform/capabilities";
import { CampusPrinter } from "./CampusPrinter";
import { CampusVpn } from "./CampusVpn";
import { CampusWifi } from "./CampusWifi";
import { availableTools } from "../../platform/available-tools";
import type { DesktopTool } from "../../platform/desktop-bridge";
import styles from "./tools.module.scss";
import clsx from "clsx";
import shell from "../../app/shell.module.scss";

const cards: Record<
  DesktopTool,
  ComponentType<{ notify: (message: string) => void }>
> = {
  "campus-wifi": CampusWifi,
  "campus-vpn": CampusVpn,
  "campus-printer": CampusPrinter,
};

/**
 * What the desktop app does on the campus network, as opposed to how it is
 * set up: one small card per tool, each acting when pressed.
 */
export function Tools({
  platform,
  notify,
}: {
  platform: Platform;
  notify: (message: string) => void;
}) {
  return (
    <div className={clsx(shell.page, styles.tools)}>
      <TitleRow nav>
        <h1>{t("common.tools")}</h1>
      </TitleRow>
      <div className={clsx(styles.toolCards, shell.pageBody)}>
        {availableTools(platform).map((tool) => {
          const Card = cards[tool];
          return <Card key={tool} notify={notify} />;
        })}
      </div>
    </div>
  );
}
