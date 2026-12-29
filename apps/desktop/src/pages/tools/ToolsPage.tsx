import { Box, SimpleGrid } from "@mantine/core";
import type { ComponentType } from "react";
import { ScrollColumn } from "../../components/ScrollColumn";
import { TitleRow } from "../../components/TitleRow";
import { t } from "../../i18n";
import type { Platform } from "../../api/capabilities";
import { CampusPrinter } from "./CampusPrinter";
import { CampusVpn } from "./CampusVpn";
import { CampusWifi } from "./CampusWifi";
import { availableTools } from "../../api/available-tools";
import type { DesktopTool } from "../../api/desktop-bridge";
import styles from "./tools.module.scss";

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
    <ScrollColumn
      head={
        <TitleRow nav>
          <h1>{t("common.tools")}</h1>
        </TitleRow>
      }
    >
      <Box className={styles.tools}>
        <SimpleGrid minColWidth={260} spacing="space6" maw={960}>
          {availableTools(platform).map((tool) => {
            const Card = cards[tool];
            return <Card key={tool} notify={notify} />;
          })}
        </SimpleGrid>
      </Box>
    </ScrollColumn>
  );
}
