/** Pages and their tabs: what is shown, the way there and back. */

import { invoke } from "@tauri-apps/api/core";
import type { TableInfo } from "../ClassTable";
import { pageOf } from "../Plugins";
import type { Def } from "../Definition";
import { type Stop, type Page, type Detail, studioStop, type Click, type PageTab } from "./types";
import { marks, set, hasSchema, s, pane, setRenaming } from "./store";
import { popup } from "./list";

// Pages, and the history of each tab.

export const show = async (stop: Stop, same = false) => {
  const mine = ++marks.pageSeq;
  const next: Page | null =
    "studio" in stop
      ? { kind: "studio" }
      : "query" in stop
        ? { kind: "query" }
        : "page" in stop
          ? pageOf(stop.page)
            ? { kind: "plugin", key: stop.page, state: stop.state }
            : null
          : "table" in stop
              ? await invoke<TableInfo | null>("table_open", { class: stop.table }).then((info) => (info ? { kind: "table", info: { ...info, nonce: ++tableSeq } } : null))
              : "res" in stop
                ? await invoke<Detail | null>("object", { res: stop.res }).then((d) => (d ? { kind: "object", detail: d } : null))
                : { kind: "def", iri: stop.iri, def: await invoke<Def | null>("define", { iri: stop.iri }) };
  if (mine !== marks.pageSeq) return;
  set({ page: next });
  if (!same) {
    // Going somewhere takes the mode along: a definition is the studio's, an object the data's.
    set({ mode: (studioStop(stop) && hasSchema()) || !s().opened ? "studio" : "data" });
    pane.current?.scrollTo(0, 0);
  }
};

/** Change sides. Each shows what it showed last. */
export const switchMode = (to: "data" | "studio") => {
  if (to === s().mode || (to === "studio" && !hasSchema()) || (to === "data" && !s().opened)) return;
  const t = s().trail;
  const fits = (stop: Stop) => studioStop(stop) === (to === "studio");
  const last = [...t.items.slice(0, t.at + 1)].reverse().find(fits);
  set({ mode: to });
  if (last) visit(last);
  else if (to === "studio") visit({ studio: true });
};

export const pageTitle = (p: Page | null) =>
  !p
    ? "New Tab"
    : p.kind === "object"
      ? p.detail.label
      : p.kind === "def"
        ? (p.def?.name ?? p.iri.split(/[#/]/).at(-1) ?? p.iri)
        : p.kind === "studio"
          ? "Studio"
          : p.kind === "table"
            ? p.info.class
            : p.kind === "plugin"
              ? (pageOf(p.key)?.name?.(p.state) ?? pageOf(p.key)?.title ?? "Page")
              : "Query";

export const switchTab = (id: number) => {
  const target = s().pageTabs.find((t) => t.id === id);
  if (!target || id === s().front) return;
  marks.pageSeq++;
  set({ front: id, trail: { items: target.items, at: target.at }, page: null });
  const now = target.items[target.at];
  if (now) show(now);
};
/** A new tab next to the one in front, showing `stop` or nothing yet. */
export const newTab = (stop?: Stop) => {
  const id = ++marks.tabSeq;
  const tabs = s().pageTabs;
  const at = tabs.findIndex((t) => t.id === s().front);
  set({ pageTabs: [...tabs.slice(0, at + 1), { id, items: stop ? [stop] : [], at: stop ? 0 : -1, title: "" }, ...tabs.slice(at + 1)] });
  switchTab(id);
};
export const closeTab = (id: number) => {
  const tabs = s().pageTabs;
  const at = tabs.findIndex((t) => t.id === id);
  if (at < 0) return;
  if (tabs.length === 1) {
    // The last tab stays, empty.
    marks.pageSeq++;
    set({ trail: { items: [], at: -1 }, page: null });
    return;
  }
  if (id === s().front) switchTab((tabs[at + 1] ?? tabs[at - 1]).id);
  set((st) => ({ pageTabs: st.pageTabs.filter((t) => t.id !== id) }));
};
/** Give a tab a name of its own; an empty one hands the naming back to the page. */
export const renameTab = (id: number, name: string) => set((st) => ({ pageTabs: st.pageTabs.map((t) => (t.id === id ? { ...t, name: name.trim() || undefined } : t)), renaming: null }));
/** Set when a tab was dragged, so that letting go of it is not taken for a click. */
let draggedTab = false;
export const wasDragged = () => draggedTab;
/** Drag a tab along the bar: it takes the place of the tab the pointer is over. */
export const dragTab = (e: { button: number; clientX: number }, id: number) => {
  if (e.button !== 0 || s().renaming !== null) return;
  const startX = e.clientX;
  draggedTab = false;
  const move = (m: PointerEvent) => {
    if (!draggedTab && Math.abs(m.clientX - startX) < 6) return;
    draggedTab = true;
    const over = (document.elementFromPoint(m.clientX, m.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-tab]");
    const target = Number(over?.dataset.tab);
    if (!over || !target || target === id) return;
    const tabs = s().pageTabs;
    const from = tabs.findIndex((t) => t.id === id);
    const to = tabs.findIndex((t) => t.id === target);
    // Only once the pointer is past the middle of the other tab: tabs of different widths would otherwise swap back and forth.
    const box = over.getBoundingClientRect();
    const past = to > from ? m.clientX > box.left + box.width / 2 : m.clientX < box.left + box.width / 2;
    if (from < 0 || to < 0 || !past) return;
    const next = tabs.slice();
    next.splice(to, 0, next.splice(from, 1)[0]);
    set({ pageTabs: next });
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    // The click that follows the release comes first; after it a click is a click again.
    setTimeout(() => (draggedTab = false), 0);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
};
export const tabMenu = (e: Click, t: PageTab) =>
  popup(e, [
    { label: "Rename Tab…", run: () => setRenaming(t.id) },
    ...(t.name ? [{ label: "Use the Page's Name", run: () => renameTab(t.id, "") }] : []),
    { label: "Close Tab", run: () => closeTab(t.id) },
    { label: "Close Other Tabs", run: () => (switchTab(t.id), set((st) => ({ pageTabs: st.pageTabs.filter((x) => x.id === t.id) }))) },
  ]);
export const stepTab = (by: number) => {
  const tabs = s().pageTabs;
  const at = tabs.findIndex((t) => t.id === s().front);
  switchTab(tabs[(at + by + tabs.length) % tabs.length].id);
};

export const visit = (stop: Stop) => {
  if (marks.aside) {
    marks.aside = false;
    return newTab(stop);
  }
  const t = s().trail;
  const now = t.items[t.at];
  if (now && JSON.stringify(now) === JSON.stringify(stop)) return;
  set({ trail: { items: [...t.items.slice(0, t.at + 1), stop].slice(-200), at: Math.min(t.at + 1, 199) } });
  show(stop);
};
export const select = (res: number) => visit({ res });
export const define = (iri: string) => visit({ iri });
export const showTable = (name: string) => visit({ table: name });
/** The name the table of the problems goes by; the backend knows it by the same. */
const PROBLEMS_TABLE = "?problems";
let tableSeq = 0;
/** The problems as a table: what the list shows with its filter, a finding a row, to sort and to export. */
export const showProblemsTable = () => visit({ table: PROBLEMS_TABLE });
/** The problems changed, or their filter: a table of them on show is made again. */
export const problemsChanged = () => {
  const on = s().page;
  if (on?.kind === "table" && on.info.problems) show({ table: PROBLEMS_TABLE }, true);
};
export const showStudio = () => visit({ studio: true });
export const showQuery = () => visit({ query: true });
export const here = () => s().trail.items[s().trail.at];
