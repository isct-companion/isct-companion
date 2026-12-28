import { MantineProvider, Tooltip } from "@mantine/core";
import { LucideProvider } from "lucide-react";
import type { ReactNode } from "react";
import { cssVariablesResolver, theme } from "./theme";

/** Mantine asks its manager for the colour scheme to use; ours is fixed, so
 * nothing is read from or written to this window's storage. */
const fixedScheme = {
  get: () => "light" as const,
  set() {},
  subscribe() {},
  unsubscribe() {},
  clear() {},
};

/** The theme every control reads, the one line width of the app's icons, and
 * its one tooltip timing: moving between controls skips the delay. */
export function UiProvider({ children }: { children: ReactNode }) {
  return (
    <MantineProvider
      theme={theme}
      cssVariablesResolver={cssVariablesResolver}
      forceColorScheme="light"
      colorSchemeManager={fixedScheme}
      withGlobalClasses={false}
    >
      <LucideProvider strokeWidth={1.75}>
        <Tooltip.Group openDelay={500} closeDelay={100}>
          {children}
        </Tooltip.Group>
      </LucideProvider>
    </MantineProvider>
  );
}
