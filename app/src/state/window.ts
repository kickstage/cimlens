/** The window as a whole: its name, saving, the application menu, and setting it going. */

import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { message, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { MAC } from "../keys";
import type { DataSource } from "../Source";
import { loadExtensions, type Listed } from "../Plugins";
import { handed, queryHistory } from "../Query";
import type { Found } from "../About";
import { FILTER, type KeptProject, type Ws } from "../workspace";
import type { Sheet, RuleProgress, Sharing } from "./types";
import { set, s, project, overlay, showChanges, detail, searchBox, holds, inSchema, inProblems, filtering, hasSchema, boxText, type State, refreshStudio, TABS, marks, useApp, refreshUpdate } from "./store";
import { closeTab, define, newTab, showTable, switchMode, stepTab, visit, pageTitle } from "./pages";
import { askPages, showPage, pointOut, showXml, filterTo, assembleWith, exportModel, step, compareWith, DEFINE_CLASS, SHOW_CLASS, placesOf } from "./menus";
import { syncUi, open, settle, askPlugin, saveWorkspace, refreshWs } from "./files";
import { studioStep, exportProject, defineFromData } from "./studio";
import { browse, copy, listClass, refineFilter, clearFilters, goTo, refresh } from "./list";
import { editStep, newLike, deleteObject, duplicate_, changedOutside } from "./edit";

/** How much of this window AI clients get to see, as it is now. */
export const askSharing = async () => set({ sharing: await invoke<Sharing>("mcp_sharing").catch(() => null) });
/** The user's answer for this workspace: clients may work with its data, may not, or (null) are to ask again. */
export const share = async (allow: boolean | null) => set({ sharing: await invoke<Sharing>("mcp_share", { allow }).catch(() => null) });

/** What the plugins bring as they are now: data sources, entries, file formats and their own user interfaces. */
const brought = async () => {
  set({ sources: await invoke<DataSource[]>("sources_list") });
  const listed = await invoke<Listed>("plugins_list");
  set({ entries: listed.entries.filter((e) => !e.standard), formats: listed.extensions });
  await loadExtensions();
  void askPages();
  // The menu was made again and knows nothing of this window yet.
  set((st) => ({ focused: st.focused + 1 }));
};

/** The data on show, by its file or files. */
export const dataName = () => {
  const o = s().opened;
  const names = (o?.paths ?? []).map((p) => p.split(/[\\/]/).pop() ?? p);
  if (o?.origin) return o.origin.title;
  return names.length === 0 ? "" : names.length === 1 ? names[0] : `${names[0]} and ${names.length - 1} more`;
};
/** What the window is named after: the workspace once it has a file, till then its data. */
export const docName = () => {
  const w = s().ws;
  if (w && !w.untitled) return w.name;
  return dataName() || (s().bare || (w && !w.empty) ? "Untitled" : "CIMlens");
};

/** The model's name without the file ending, to name what is made from it. */
export const stem = () => {
  const o = s().opened;
  return (o?.origin?.title.replace(/[\\/:]/g, " ") ?? ((o?.paths[0] ?? "").split(/[\\/]/).pop() ?? "").replace(/\.(xml|rdf|zip)$/i, "")) || (o ? "Model" : (project()?.title ?? "Workspace"));
};
const failed = (title: string) => (e: unknown) => message(String(e), { title, kind: "error" });

/** Write the model as it stands, changes included, as files of its own. The workspace stays with the files it has. */
const saveModel = async () => {
  const o = s().opened;
  if (!o || s().loading) return;
  const single = o.summary.files === 1;
  const target = await saveDialog({
    title: single ? "Save the model as" : "Save the model's files into a new folder",
    defaultPath: single ? `${stem()}.xml` : stem(),
    filters: single ? [{ name: "CIMXML", extensions: ["xml"] }] : undefined,
  });
  if (!target) return;
  try {
    const written = await invoke<string>("save_model", { target });
    message(`${written}\n\nThe workspace still has the files it was opened with, and its changes. To go on with the written files, open them in a new workspace.`, { title: "Model written", kind: "info" });
  } catch (e) {
    failed("The model could not be written")(e);
  }
};

/** Another window with a copy of this workspace, not saved anywhere yet. */
const duplicate = async () => {
  await syncUi();
  invoke("workspace_duplicate").catch(failed("The workspace could not be duplicated"));
};

export const browseWorkspace = async () => {
  const picked = await openDialog({ title: "Open a workspace", filters: FILTER });
  if (picked && !Array.isArray(picked)) open([picked]);
};

// The workspace follows what is done in the window. A draft of it is kept a moment after each change,
// so that quitting, or the app going down, loses nothing.
let draftTimer: number | undefined;
const keepDraft = async () => {
  window.clearTimeout(draftTimer);
  if (s().loading || !s().ws || s().ws!.empty) return;
  await syncUi();
  await invoke("workspace_draft").catch(() => {});
};
const draftSoon = () => {
  window.clearTimeout(draftTimer);
  draftTimer = window.setTimeout(keepDraft, 2000);
};

const inField = () => document.activeElement instanceof HTMLInputElement || document.activeElement instanceof HTMLTextAreaElement;

/** An entry of the application menu was chosen. */
const fromMenu = async (id: string) => {
  if (id === "quit") {
    // Every window with something to lose is asked in turn; one that declines calls the quitting off.
    const answer = await settle();
    if (answer === "cancel") invoke("stay");
    else invoke("quit", { discard: answer === "discard" });
  } else if (id === "close") {
    // With several tabs open the shortcut closes the one in front, as in a browser.
    if (s().pageTabs.length > 1 && !overlay()) closeTab(s().front);
    else {
      const answer = await settle();
      if (answer !== "cancel") invoke("close_window", { discard: answer === "discard" });
    }
  } else if (id === "undo" || id === "redo") {
    // Inside a text field the entry belongs to the field's own history.
    if (inField()) document.execCommand(id);
    else if (queryHistory(id === "undo")) return;
    else if (overlay()) return;
    else if (s().mode === "studio") studioStep(id === "undo");
    else editStep(id === "undo");
  } else if (overlay()) {
    // A dialog is up: the window behind it stays as it is.
  } else if (id === "open") {
    browse();
  } else if (id === "open_workspace") {
    browseWorkspace();
  } else if (id.startsWith("source:")) {
    open([`@${id.slice(7)}`]);
  } else if (id.startsWith("plugin:")) {
    askPlugin(id.slice(7));
  } else if (id === "save" || id === "save_as") {
    // Saving is the workspace's, on either side: the data's changes and the studio's profiles go into its file.
    saveWorkspace(id === "save_as");
  } else if (id === "save_model") {
    saveModel();
  } else if (id === "export_project") {
    if (project()) exportProject();
  } else if (id === "duplicate") {
    duplicate();
  } else if (id === "apply_difference") {
    showChanges("import");
  } else if (id === "export_files") {
    showChanges("export-files");
  } else if (id === "export_differences") {
    showChanges("export-differences");
  } else if (id in MENU_PAGES) {
    showPage(MENU_PAGES[id]);
  } else if (id in MENU_PLACES || id.startsWith("obj_")) {
    const d = detail();
    if (!d) return;
    if (id in MENU_PLACES) pointOut(MENU_PLACES[id], s().places.find((x) => x.key === MENU_PLACES[id])?.places ?? []);
    else if (id === "obj_new") newLike(d.res, d.class);
    else if (id === "obj_delete") deleteObject(d.res);
    else if (id === "obj_xml") showXml(d.res, d.label, d.class);
    else if (id === "obj_definition") d.class_known ? define(d.class_iri) : defineFromData([d.class_iri]);
    else if (id === "obj_open_tab") newTab({ res: d.res });
    else if (id === "obj_copy_name") copy(d.label);
    else if (id === "obj_list_class") listClass(d.class);
    else if (id === "obj_table") showTable(d.class);
    else if (id === "obj_contents") filterTo(d);
    else if (id === "obj_copy_mrid") copy(d.id);
    else duplicate_(d.res, d.label, id === "obj_duplicate_deep");
  } else if (id === "refine") {
    refineFilter();
  } else if (id === "assemble") {
    assembleWith();
  } else if (id === "export_csv" || id === "export_xlsx") {
    exportModel(id === "export_xlsx" ? "xlsx" : "csv");
  } else if (id === "export_table") {
    set((st) => ({ tableExport: st.tableExport + 1 }));
  } else if (id === "changes") {
    showChanges();
  } else if (id === "find") {
    searchBox.current?.focus();
    searchBox.current?.select();
  } else if (id === "clear_filters") {
    clearFilters();
  } else if (id === "tab_schema") {
    switchMode("studio");
  } else if (id.startsWith("tab_")) {
    switchMode("data");
    set({ tab: id.slice(4) });
  } else if (id === "back" || id === "forward") {
    step(id === "back" ? -1 : 1);
  } else if (id === "goto") {
    set({ palette: true });
  } else if (id === "reveal") {
    const d = detail();
    if (d) goTo(d.res);
  } else if (id === "new_tab") {
    newTab();
  } else if (id === "next_tab" || id === "prev_tab") {
    stepTab(id === "next_tab" ? 1 : -1);
  } else if (id === "query") {
    visit({ query: true });
  } else if (id === "compare") {
    compareWith();
  } else if (id === "rules") {
    set({ rulesDialog: true });
  } else if (id === "settings") {
    set({ settings: { section: "plugins" } });
  } else if (id === "about" || id === "updates") {
    set({ about: { look: id === "updates" } });
  }
};

/** What the application menu is told about this window: its title, and the entries that would do something. */
const menuState = () => {
  const st = s();
  const model = !!st.opened;
  const edits = st.edit.changes > 0;
  const field = st.editing !== null || st.adding !== null;
  const d = detail();
  return {
    title: `${docName()}${st.ws?.dirty ? " — Edited" : ""}`,
    // The entry says what it will do for the object on show.
    labels: { obj_definition: d && !d.class_known ? DEFINE_CLASS : SHOW_CLASS },
    enabled: {
      new_window: true,
      open: !st.loading,
      open_workspace: !st.loading,
      save: holds() && !st.loading,
      save_as: holds() && !st.loading,
      duplicate: holds() && !st.loading,
      save_model: model && !st.loading,
      export_project: !!project(),
      apply_difference: model,
      export_files: edits,
      export_differences: edits,
      export_table: st.page?.kind === "table" || st.page?.kind === "query",
      query: model,
      new_tab: model,
      next_tab: st.pageTabs.length > 1,
      prev_tab: st.pageTabs.length > 1,
      ...Object.fromEntries(Object.entries(MENU_PAGES).map(([item, key]) => [item, st.offered.includes(key)])),
      ...Object.fromEntries(Object.entries(MENU_PLACES).map(([item, key]) => [item, st.places.some((x) => x.key === key)])),
      refine: model && !inSchema() && !inProblems() && filtering(),
      obj_xml: !!d,
      obj_definition: !!d && hasSchema(),
      obj_list_class: !!d,
      obj_table: !!d,
      obj_contents: (d?.contains ?? 0) > 0,
      obj_copy_mrid: !!d,
      obj_copy_name: !!d,
      obj_open_tab: !!d,
      obj_new: !!d && !field,
      obj_duplicate: !!d && !field,
      obj_duplicate_deep: !!d && !field,
      obj_delete: !!d && !field,
      assemble: model && !st.loading,
      export_csv: model && !st.exporting,
      export_xlsx: model && !st.exporting,
      changes: model,
      undo: field || (st.mode === "studio" ? !!st.studio?.steps.can_undo : st.edit.can_undo),
      redo: field || (st.mode === "studio" ? !!st.studio?.steps.can_redo : st.edit.can_redo),
      find: model,
      clear_filters: model && (inSchema() || inProblems() ? boxText() !== "" : filtering()),
      tab_hierarchy: model && st.opened!.summary.hierarchy_roots > 0,
      tab_classes: model,
      tab_models: model,
      tab_schema: hasSchema(),
      tab_problems: model,
      back: st.trail.at > 0,
      forward: st.trail.at < st.trail.items.length - 1,
      goto: model,
      reveal: !!d,
      compare: model,
      rules: model && !st.ruleRun,
      ...Object.fromEntries(st.entries.map((e) => [`plugin:${e.key}`, !st.loading && (e.needs === "object" ? !!d : model)])),
    },
  };
};

export const dragSplit = (e: { clientX: number }) => {
  const startX = e.clientX;
  const startW = s().leftWidth;
  const move = (m: PointerEvent) => set({ leftWidth: Math.max(220, Math.min(window.innerWidth - 320, startW + m.clientX - startX)) });
  const up = () => {
    localStorage.setItem("cimlens.split", String(s().leftWidth));
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
};

/** The changes the workspace keeps that the data has no place for: look at them, or let them go. */
export const showOrphans = async () => {
  const all = await invoke<[string, string, string][]>("workspace_orphans");
  const drop = "Discard Them";
  const lines = all.slice(0, 12).map(([file, subject, what]) => `${subject}: ${what} (${file.split(/[\\/]/).pop()})`);
  const answer = await message(`${lines.join("\n")}${all.length > 12 ? `\n… and ${all.length - 12} more` : ""}\n\nThe objects they belong to are not in the data as it is now. They stay with the workspace and are made again when the data has them.`, {
    title: "Changes without a place",
    kind: "info",
    buttons: { ok: drop, cancel: "Keep" },
  });
  if (answer === drop || answer === "Ok") set({ ws: await invoke<Ws>("workspace_forget_orphans") });
};

// What follows a change of the state by itself.

/** The entries the application's menu has for the pages of the plugins that are part of CIMlens, and for pointing an object out on them. */
const MENU_PAGES: Record<string, string> = { show_diagrams: "diagrams/diagram", show_map: "map/map" };
const MENU_PLACES: Record<string, string> = { show_diagram: "diagrams/diagram", show_on_map: "map/map" };

/** What of the state `next` differs from `prev` in, by the names given. */
const changed = (next: State, prev: State | null, ...keys: (keyof State)[]) => !prev || keys.some((k) => next[k] !== prev[k]);
const detailOf = (st: State) => (st.page?.kind === "object" ? st.page.detail : null);
let menuSent = "";
let menuQueued = false;

function follow(next: State, prev: State | null) {
  // The tab in front follows what is on show.
  if (changed(next, prev, "trail", "page", "front")) {
    const t = next.trail;
    // While a page is being fetched the tab keeps the name it had.
    const title = next.page || t.at < 0 ? pageTitle(next.page) : null;
    const tab = next.pageTabs.find((x) => x.id === next.front);
    if (tab && (tab.items !== t.items || tab.at !== t.at || (title !== null && tab.title !== title))) {
      set((st) => ({ pageTabs: st.pageTabs.map((x) => (x.id === next.front ? { ...x, items: t.items, at: t.at, title: title ?? x.title } : x)) }));
    }
  }
  // What plugins have to show of the model, and where they can point the object on show out.
  if (changed(next, prev, "shape", "opened")) void askPages();
  const d = detailOf(next);
  if (!prev || d !== detailOf(prev) || next.offered !== prev.offered) {
    if (s().places.length > 0) set({ places: [] });
    if (d && next.offered.length > 0) placesOf(d).then((found) => detail()?.res === d.res && set({ places: found.map((x) => ({ key: x.key, places: x.places })) }));
  }
  // What of the project fits depends on the schema the model is read against: asked again whenever that changes,
  // also when a model is opened after the window was.
  if (!prev || next.opened?.summary.schema !== prev.opened?.summary.schema || next.bare?.schema !== prev.bare?.schema) {
    refreshStudio();
    invoke<KeptProject[]>("studio_library").then((kept) => set({ keptCount: kept.length }));
    invoke<Sheet[]>("schema_profiles").then((all) => {
      set({ sheets: all });
      // A profile that is no longer part of the schema cannot be filtered to.
      const left = s().sheetPick.filter((name) => all.some((x) => x.name === name));
      if (left.length !== s().sheetPick.length) (set({ sheetPick: left }), refresh());
    });
  }
  if (!prev || next.page !== prev.page || next.studio?.active !== prev.studio?.active) {
    const on = next.page;
    if (on?.kind !== "def" || !next.studio?.active) {
      if (s().preview) set({ preview: null });
    } else {
      const iri = on.iri;
      invoke<[string, string] | null>("studio_preview", { iri }).then((v) => {
        const now = s().page;
        if (now?.kind === "def" && now.iri === iri) set({ preview: v });
      });
    }
  }
  if (changed(next, prev, "edit", "studio", "opened", "bare", "pickedSchema")) {
    refreshWs();
    draftSoon();
  }
  if (changed(next, prev, "mode", "tab", "pageTabs", "front", "trail")) draftSoon();
  if (changed(next, prev, "opened", "tab") && next.opened && TABS.some((t) => t.id === next.tab)) localStorage.setItem("cimlens.tab", next.tab);
  // The menu follows the window: entries that would do nothing are greyed out. It is shared by all windows:
  // each says again what applies to it when it comes to the front.
  const again = changed(next, prev, "focused");
  if (again) menuSent = "";
  // The settings of the server are the application's: another window may have changed them meanwhile.
  if (again || changed(next, prev, "ws")) void askSharing();
  if (!menuQueued) {
    menuQueued = true;
    queueMicrotask(() => {
      menuQueued = false;
      const state = menuState();
      const text = JSON.stringify(state);
      if (text === menuSent) return;
      menuSent = text;
      invoke("menu_state", state);
    });
  }
}

let started = false;

/** Set the window going: what it listens to, and what it opens with. What it returns takes the listeners off again. */
export function start() {
  const off: (() => void)[] = [];
  let gone = false;
  const keep = (un: Promise<() => void>) => un.then((f) => (gone ? f() : off.push(f)));
  // Events are meant for one window: the menu acts on the one in front.
  const win = getCurrentWebviewWindow();
  // Leaving the window is a moment to keep what it holds; coming back, the menu follows it.
  keep(win.onFocusChanged((e) => (e.payload ? set((st) => ({ focused: st.focused + 1 })) : keepDraft())));
  keep(win.listen<string>("menu", (e) => fromMenu(e.payload)));
  // Files chosen outside the window: in the Finder, on the Dock icon, or from Open Recent.
  keep(win.listen("opened", async () => open(await invoke<string[]>("take_opened"))));
  // The look for a new version at the start, or one taken in another window meanwhile.
  keep(win.listen<Found>("update-found", (e) => set({ update: e.payload })));
  keep(win.listen<RuleProgress>("plugin-step", (e) => set((st) => ({ ruleRun: st.ruleRun && { ...st.ruleRun, progress: e.payload } }))));
  // Plugins are installed, switched and removed while the window is open: what they bring is looked at again.
  keep(win.listen("plugins-changed", brought));
  // A client of the MCP server changed something of this window.
  keep(win.listen<{ what: string; object: string | null }>("mcp-changed", (e) => changedOutside(e.payload)));
  // A client handed over a query: it is put where the user can look at it and run it.
  keep(
    win.listen<{ sparql: string; about: string | null }>("mcp-query", (e) => {
      handed(e.payload.sparql, e.payload.about);
      if (s().mode !== "data") switchMode("data");
      visit({ query: true });
    }),
  );
  // A client wants the data of this workspace and the user has not said yet: they are asked.
  keep(win.listen("mcp-ask", () => void askSharing()));
  void askSharing();
  keep(
    getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "drop") open(e.payload.paths);
    }),
  );
  // A click with Cmd (Ctrl elsewhere) held opens what it leads to in a new tab.
  const onAnyClick = (e: MouseEvent) => {
    marks.aside = (MAC ? e.metaKey : e.ctrlKey) && !!s().opened;
    if (marks.aside) setTimeout(() => (marks.aside = false), 0);
  };
  const onKey = (e: KeyboardEvent) => {
    // The shortcuts are the application menu's. Escape is the one key it does not list: it takes the filter off.
    if (overlay()) return;
    // Backspace goes back, as in a browser of old. Where text is being typed it deletes, as everywhere.
    const t = e.target;
    const typing = t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement || (t instanceof HTMLElement && t.isContentEditable);
    if (e.key === "Backspace" && !typing && !e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      step(e.shiftKey ? 1 : -1);
      return;
    }
    if (e.key === "Escape" && !e.defaultPrevented && (inSchema() || inProblems() ? boxText() !== "" : filtering())) clearFilters();
  };
  // The webview's own menu (Reload, Inspect) has no use here; rows bring their own.
  const noMenu = (e: MouseEvent) => {
    if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
  };
  window.addEventListener("click", onAnyClick, true);
  window.addEventListener("keydown", onKey);
  window.addEventListener("contextmenu", noMenu);
  off.push(() => {
    window.removeEventListener("click", onAnyClick, true);
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("contextmenu", noMenu);
  });
  off.push(useApp.subscribe(follow));
  follow(s(), null);

  // What the window opens with is asked for once, however often its listeners are set up.
  if (!started) {
    started = true;
    invoke<{ id: string; title: string }[]>("studio_bases").then((bases) => set({ bases }));
    refreshUpdate();
    brought().then(async () => open([...(await invoke<string[]>("initial_paths")), ...(await invoke<string[]>("take_opened"))]));
  }
  return () => {
    gone = true;
    off.forEach((f) => f());
  };
}
