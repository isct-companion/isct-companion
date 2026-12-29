import { MonitorDown } from "lucide-react";
import { EmptyState } from "@mantine/core";
import { t } from "@app/i18n";

/** What `yarn dev` shows in a browser, where no Core answers. */
export const DesktopOnly = () => (
  <EmptyState
    h="100dvh"
    icon={<MonitorDown />}
    title={t("app.useTheDesktopApp")}
    description={t("app.thisPageNeedsTheDesktop")}
  />
);
