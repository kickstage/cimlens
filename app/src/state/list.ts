/** The list beside the page: what is typed, the filters, and where it stands. */

import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { popupMenu, type MenuEntry } from "../nativeMenu";
import { refine } from "../Query";
import type { SchemaChoice } from "./types";
import { s, set, filtering, inSchema, inProblems, setStandards } from "./store";
import { problemsChanged, visit, select } from "./pages";
import { open } from "./files";
import { reloadSchema } from "./studio";

let searchSeq = 0;

export const browse = async () => {
  const formats = s().formats;
  const picked = await openDialog({
    multiple: true,
    title: "Open CGMES files",
    filters: [{ name: formats.length > 0 ? "Models" : "CGMES (CIMXML or zip)", extensions: ["xml", "rdf", "zip", ...formats] }],
  });
  if (picked) open(Array.isArray(picked) ? picked : [picked]);
};

// The lists and their filters.

/** Re-run the list filter with the current text, class, profiles and container. */
export const refresh = async () => {
  const mine = ++searchSeq;
  // The schema list goes by the schema's own profiles; the data's are for the data.
  await invoke("schema_filter", { query: s().schemaQuery, profiles: null, sheets: s().sheetPick.length ? s().sheetPick : null });
  const left = await invoke<number>("problems_filter", { query: s().problemQuery, profiles: s().profiles || null });
  if (mine === searchSeq) (set({ problemsLeft: left }), problemsChanged());
  if (!filtering()) {
    if (mine !== searchSeq) return;
    set((st) => ({ found: null, epoch: st.epoch + 1 }));
    return;
  }
  const r = await invoke<{ total: number; micros: number }>("search", {
    viewId: "search",
    query: s().query,
    class: s().klass || null,
    within: s().scope?.res ?? null,
    profiles: s().profiles || null,
  });
  if (mine !== searchSeq) return;
  set((st) => ({ found: r, epoch: st.epoch + 1 }));
};

export const type = (text: string) => {
  if (inSchema()) set({ schemaQuery: text });
  else if (inProblems()) set({ problemQuery: text });
  else set({ query: text });
  refresh();
};
export const pickClass = (klass: string) => (set({ klass }), refresh());
export const toggleSheet = (name: string) => (set((st) => ({ sheetPick: st.sheetPick.includes(name) ? st.sheetPick.filter((n) => n !== name) : [...st.sheetPick, name] })), refresh());
export const toggleProfile = (bit: number) => (set((st) => ({ profiles: st.profiles ^ bit })), refresh());
export const clearScope = () => (set({ scope: null }), refresh());

/** Go on from the list filter in the query builder, where conditions and columns can be added. */
export const refineFilter = async () => {
  const sc = s().scope;
  const iri = sc ? await invoke<string | null>("object_iri", { res: sc.res }) : null;
  refine({ klass: s().klass, text: s().query, within: sc && iri ? { iri, label: sc.label } : null });
  visit({ query: true });
};

export const clearFilters = () => {
  if (inSchema()) set({ schemaQuery: "", sheetPick: [] });
  else if (inProblems()) set({ problemQuery: "" });
  else set({ query: "", klass: "", scope: null, profiles: 0 });
  refresh();
};

/** Select an object and show where it sits in the hierarchy. */
export const goTo = async (res: number) => {
  set({ palette: false });
  select(res);
  const index = await invoke<number | null>("reveal", { res });
  if (index == null) return;
  set({ mode: "data", tab: "hierarchy", query: "", klass: "", scope: null, profiles: 0 });
  await refresh();
  set((st) => ({ jump: { index, nonce: st.jump.nonce + 1 } }));
};

/** List the objects of one class. */
export const listClass = (name: string) => {
  set({ mode: "data" });
  if (inProblems()) set({ tab: "classes" });
  set({ query: "", scope: null, klass: name });
  refresh();
};

export const popup = (e: { preventDefault(): void }, items: MenuEntry[]) => {
  e.preventDefault();
  popupMenu(items);
};
export const copy = (text: string) => navigator.clipboard.writeText(text);

/** The schema picker of the status bar: opens upwards from the item clicked. */
export const schemaMenu = async () => {
  const all = await invoke<SchemaChoice[]>("standards_list");
  const inUse = s().opened?.summary.schema_packages ?? [];
  const picked = s().pickedSchema;
  const items: MenuEntry[] = [
    { label: "Auto", note: "the schema of the model's namespace", check: picked === null, run: () => reloadSchema(null) },
    ...all
      .filter((x) => x.kind === "schema" && x.state !== "available")
      .map((x) => ({ label: x.title, note: x.state === "bundled" ? "" : "added", check: picked === x.id || (picked === null && inUse.includes(x.id)), run: () => reloadSchema(x.id) })),
    { label: "Manage Standards…", note: "download, update, add your own", divider: true, run: () => setStandards(true) },
  ];
  popupMenu(items, "Read this model against");
};
