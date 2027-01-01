/** On a Mac the toolbar is the title bar, and shortcuts are written with the key signs. */
export const MAC = navigator.userAgent.includes("Mac");

/**
 * A shortcut as the platform writes it: `shortcut("mod+shift+K")` is ⇧⌘K on a Mac and Ctrl+Shift+K elsewhere.
 * `mod` is Cmd on a Mac and Ctrl elsewhere, as in the application menu.
 */
export function shortcut(combo: string): string {
  const parts = combo.split("+");
  const key = parts.pop()!;
  const has = (m: string) => parts.includes(m);
  if (MAC) return (has("alt") ? "⌥" : "") + (has("shift") ? "⇧" : "") + (has("mod") ? "⌘" : "") + (key === "Enter" ? "↵" : key === "Backspace" ? "⌫" : key);
  return [has("mod") && "Ctrl", has("alt") && "Alt", has("shift") && "Shift", key].filter(Boolean).join("+");
}
