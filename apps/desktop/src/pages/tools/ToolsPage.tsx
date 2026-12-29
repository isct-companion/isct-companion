import { Box, SimpleGrid } from "@mantine/core";
import type { ComponentType } from "react";
import { ScrollColumn } from "../../components/ScrollColumn";
import { TitleRow } from "../../components/TitleRow";
import { t } from "../../i18n";
import { detectPlatform } from "../../api/capabilities";
import { CampusPrinter } from "./CampusPrinter";
import { CampusVpn } from "./CampusVpn";
import { CampusWifi } from "./CampusWifi";
import { availableTools } from "../../api/available-tools";
import type { DesktopTool } from "../../api/desktop-bridge";
import styles from "./tools.module.scss";

const cards: Record<DesktopTool, ComponentType> = {
  "campus-wifi": CampusWifi,
  "campus-vpn": CampusVpn,
  "campus-printer": CampusPrinter,
};

/**
 * What the desktop app does on the campus network, as opposed to how it is
 * set up: one small card per tool, each acting when pressed.
 */
export function Tools() {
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
          {availableTools(detectPlatform()).map((tool) => {
            const Card = cards[tool];
            return <Card key={tool} />;
          })}
        </SimpleGrid>
      </Box>
    </ScrollColumn>
  );
}
