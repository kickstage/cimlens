import { CheckMenuItem, Menu, MenuItem, PredefinedMenuItem } from "@tauri-apps/api/menu";

export type MenuEntry = { label: string; run: () => void; check?: boolean; note?: string; divider?: boolean };

/** What a row of a dialog offers for the object it names: going there, and its name to take along. */
export const rowMenu = (label: string, id: string | null, show: () => void): MenuEntry[] => [
  { label: "Show Object", run: show },
  { label: "Copy Name", divider: true, run: () => void navigator.clipboard.writeText(label) },
  ...(id ? [{ label: "Copy mRID", run: () => void navigator.clipboard.writeText(id) }] : []),
];

/** Show the system's context menu at the pointer. A title heads it as an entry that cannot be chosen. */
export async function popupMenu(entries: MenuEntry[], title?: string) {
  const items: (MenuItem | CheckMenuItem | PredefinedMenuItem)[] = [];
  if (title) items.push(await MenuItem.new({ text: title, enabled: false }));
  for (const entry of entries) {
    if (entry.divider) items.push(await PredefinedMenuItem.new({ item: "Separator" }));
    const text = entry.note ? `${entry.label} (${entry.note})` : entry.label;
    const action = () => entry.run();
    items.push(entry.check === undefined ? await MenuItem.new({ text, action }) : await CheckMenuItem.new({ text, checked: entry.check, action }));
  }
  const menu = await Menu.new({ items });
  await menu.popup();
}
