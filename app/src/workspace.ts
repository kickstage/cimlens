/**
 * The workspace of a window, as the window knows it: where its data comes from, what was
 * changed and the profiles of the studio are kept by the app and saved as one file.
 */

/** Where the workspace stands. `dirty`: it holds something its file does not. */
export type Ws = {
  name: string;
  path: string | null;
  untitled: boolean;
  dirty: boolean;
  /** Nothing was put into it yet. */
  empty: boolean;
  projects: number;
  /** Changes kept that the loaded model has no place for. */
  orphans: number;
  /** The standard the studio shows while no model is loaded. */
  base: string | null;
  /** Schema chosen for the model by hand. */
  picked: string | null;
};

/** How the window was left: the side, the list and the pages open as tabs. */
export type WsUi<Stop> = { mode: string; tab: string; tabs: Stop[]; front: number };

/** What opening a workspace file came to. */
export type WsOpened<Opened, Summary, Stop> = {
  state: Ws;
  opened: Opened | null;
  /** The schema alone, where the workspace has no data. */
  bare: Summary | null;
  /** Files of the workspace that are not where it says. */
  missing: string[];
  /** The data comes from a source that asks first. */
  ask: { id: string; title: string; values: Record<string, string> } | null;
  /** What the workspace cannot get its model without: a plugin that is not there. */
  needs: string | null;
  ui: WsUi<Stop>;
};

/** A project the app kept itself, before projects belonged to workspaces. */
export type KeptProject = { id: string; title: string; definitions: number; fits: boolean };

export const EXTENSION = "cimlens";
export const FILTER = [{ name: "CIMlens workspace", extensions: [EXTENSION] }];
export const isWorkspace = (path: string) => path.toLowerCase().endsWith(`.${EXTENSION}`);

/** What a load says about the workspace's changes it made on the model again; nothing when all of them went in. */
export const replayNote = (r: { applied: number; conflicts: string[]; skipped: string[]; skipped_total: number }) => {
  const lines: string[] = [];
  if (r.conflicts.length > 0) lines.push(`${r.conflicts.length} ${r.conflicts.length === 1 ? "change was" : "changes were"} made although the data had another value than when the change was first made:`, ...r.conflicts.slice(0, 8), "");
  if (r.skipped_total > 0) lines.push(`${r.skipped_total} ${r.skipped_total === 1 ? "change has" : "changes have"} no place in the data any more. They are kept with the workspace:`, ...r.skipped.slice(0, 8));
  return lines.length > 0 ? lines.join("\n") : null;
};
