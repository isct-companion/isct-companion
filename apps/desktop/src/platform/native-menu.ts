import { LogicalPosition } from "@tauri-apps/api/dpi";
import {
  CheckMenuItem,
  Menu,
  MenuItem,
  PredefinedMenuItem,
  Submenu,
} from "@tauri-apps/api/menu";

/** One line of a native pop-up menu: a disabled fact, a divider, a choice
 * (`checked` marks the one in effect) or a menu of its own. */
export type NativeMenuEntry =
  | { kind: "label"; text: string }
  | { kind: "separator" }
  | { kind: "action"; text: string; checked?: boolean; run: () => void }
  | { kind: "menu"; text: string; entries: NativeMenuEntry[] };

const build = (entries: NativeMenuEntry[]) => Promise.all(entries.map(item));

async function item(
  entry: NativeMenuEntry,
): Promise<MenuItem | CheckMenuItem | PredefinedMenuItem | Submenu> {
  switch (entry.kind) {
    case "separator":
      return PredefinedMenuItem.new({ item: "Separator" });
    case "label":
      return MenuItem.new({ text: entry.text, enabled: false });
    case "menu":
      return Submenu.new({
        text: entry.text,
        items: await build(entry.entries),
      });
    case "action": {
      const options = { text: entry.text, enabled: true, action: entry.run };
      return entry.checked
        ? CheckMenuItem.new({ ...options, checked: true })
        : MenuItem.new(options);
    }
  }
}

/**
 * Opens a system menu at the pointer, or under `below` when a button drops
 * it. The school views are native views above the page, so a menu drawn in
 * HTML would hide under them; the system's own menu floats over every view
 * (Tauri's menu API, so no menu code of our own).
 */
export async function popupNativeMenu(
  entries: NativeMenuEntry[],
  below?: Element,
) {
  const menu = await Menu.new({ items: await build(entries) });
  const button = below?.getBoundingClientRect();
  await menu.popup(button && new LogicalPosition(button.left, button.bottom));
}
