/** Opening and keeping: models, workspaces, data sources, and what plugins are run for. */

import { invoke } from "@tauri-apps/api/core";
import { message, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { popupMenu } from "../nativeMenu";
import { dialogFor, type Checked, type Done, type Entry, type Host, type ObjectInfo } from "../Plugins";
import type { EditState } from "../Changes";
import type { Effect } from "../Studio";
import { isPlugin } from "../PluginManager";
import { FILTER, isWorkspace, replayNote, type KeptProject, type Ws, type WsOpened, type WsUi } from "../workspace";
import { type Opened, type Summary, studioStop, type Stop, type Validation, UNEDITED, type ClassCount, allProblems } from "./types";
import { set, s, bump, marks, hasSchema, TABS, detail, reshaped } from "./store";
import { here, show, visit, select, define } from "./pages";
import { MODEL_FILES, objectMenu, showPage } from "./menus";
import { studioTry } from "./studio";
import { refresh, goTo } from "./list";
import { edited } from "./edit";
import { stem } from "./window";

// The workspace.

export const refreshWs = () => invoke<Ws>("workspace_state").then((ws) => set({ ws }));

/** Save the workspace: where it was saved before, or (`as`, or never saved) where the user says. Whether it was saved. */
export const saveWorkspace = async (as = false) => {
  const now = await invoke<Ws>("workspace_state");
  if (now.empty || s().loading) return false;
  let target: string | null = null;
  if (as || now.untitled) {
    target = await saveDialog({ title: "Save the workspace", defaultPath: `${now.untitled ? stem() : now.name}.cimlens`, filters: FILTER });
    if (!target) return false;
  }
  try {
    await syncUi();
    set({ ws: await invoke<Ws>("workspace_save", { target }) });
    return true;
  } catch (e) {
    await message(String(e), { title: "The workspace could not be saved", kind: "error" });
    return false;
  }
};

/** Before the window goes: what becomes of what the workspace holds and its file does not. */
export const settle = async (): Promise<"saved" | "discard" | "cancel"> => {
  const now = await invoke<Ws>("workspace_state");
  set({ ws: now });
  if (!now.dirty) return "saved";
  const save = now.untitled ? "Save…" : "Save";
  const discard = "Don't Save";
  const changes = s().edit.changes;
  const what = [changes > 0 ? `${changes} ${changes === 1 ? "change" : "changes"} to the data` : "", now.projects > 0 ? "the profiles of the studio" : ""].filter(Boolean).join(" and ");
  const answer = await message(`${now.untitled ? "This workspace has not been saved yet" : "The workspace has changed since it was saved"}${what ? `: ${what}` : ""}. Saving writes the workspace file only; the loaded files stay as they are.`, {
    title: `Save ${now.untitled ? "the workspace" : now.name}?`,
    kind: "warning",
    buttons: { yes: save, no: discard, cancel: "Cancel" },
  });
  if (answer === save || answer === "Yes") return (await saveWorkspace()) ? "saved" : "cancel";
  return answer === discard || answer === "No" ? "discard" : "cancel";
};

/**
 * Open what `paths` name. A workspace file opens as the workspace of a window; other files are data.
 * A window that has data already keeps it: what is opened then gets a window of its own.
 */
export const open = async (paths: string[]) => {
  // A plugin is not something to show: it is asked about and installed.
  const plugin = paths.find(isPlugin);
  if (plugin) set({ settings: { section: "plugins", install: plugin } });
  paths = paths.filter((p) => !isPlugin(p));
  if (paths.length === 0 || s().loading) return;
  let where: string;
  try {
    where = await invoke<string>("workspace_route", { paths });
  } catch (e) {
    return void message(String(e), { title: "Nothing to open", kind: "info" });
  }
  if (where !== "here") return;
  // A model from a data source, as Open Recent keeps it: its form comes back filled in.
  if (paths[0].startsWith("@")) return askSource(paths[0].slice(1), Object.fromEntries(paths.slice(2).map((p) => p.split(/=(.*)/s).slice(0, 2))));
  if (paths.length === 1 && isWorkspace(paths[0])) return openWorkspace(paths[0]);
  await openFiles(paths);
};

/** Load files as the data of this window's workspace. Changes the workspace holds are made on them again. */
export const openFiles = async (paths: string[]) => {
  try {
    await load(() => invoke<Opened>("open", { paths }));
  } catch (e) {
    // With a model on show the failure is said in a dialog; the empty window has room for it.
    if (s().opened || s().bare) message(String(e), { title: "The files could not be opened", kind: "error" });
    else set({ error: String(e) });
  }
};

/** Show the schema alone: the studio without a model. */
export const showBare = async (summary: Summary) => {
  set({ bare: summary, mode: "studio" });
  await refresh();
  bump();
  const now = here();
  if (now && studioStop(now)) show(now, true);
  else visit({ studio: true });
};

/** Open the studio on a standard, with no model: the one given, the one the workspace had, or one to choose. */
export const openStudio = async (id?: string) => {
  const base = id ?? s().ws?.base;
  if (!base) return popupMenu(s().bases.map((b) => ({ label: b.title, run: () => openStudio(b.id) })), "Show the studio with");
  try {
    await showBare(await invoke<Summary>("workspace_standard", { id: base }));
    refreshWs();
  } catch (e) {
    message(String(e), { title: "The studio could not be opened", kind: "error" });
  }
};

/** Open a workspace file in this window: its data, the changes made to it, its profiles, and the pages it was left with. */
const openWorkspace = async (path: string) => {
  type Out = WsOpened<Opened, Summary, Stop>;
  set({ loading: true, error: "" });
  let out: Out;
  try {
    out = await invoke<Out>("workspace_open", { path });
  } catch (e) {
    set({ error: String(e) });
    return;
  } finally {
    set({ loading: false });
  }
  set({ ws: out.state });
  if (out.opened) await load(async () => out.opened!);
  else if (out.bare) await showBare(out.bare);
  await restoreUi(out.ui);
  if (out.ask) {
    set({ waiting: out.ask });
    askSource(out.ask.id, out.ask.values);
  }
  if (out.missing.length > 0) locate(out.missing);
  if (out.needs) message(out.needs, { title: "A plugin of this workspace is not there", kind: "info" });
  refreshWs();
};

/** Files of the workspace are not where it says: ask where they are now. */
const locate = async (missing: string[]) => {
  const go = "Locate…";
  const answer = await message(`${missing.slice(0, 8).join("\n")}${missing.length > 8 ? `\n… and ${missing.length - 8} more` : ""}\n\nChoose the files or the folder they are in now. The changes of the workspace are made on them again.`, {
    title: `${missing.length === 1 ? "A file" : `${missing.length} files`} of this workspace ${missing.length === 1 ? "was" : "were"} not found`,
    kind: "warning",
    buttons: { ok: go, cancel: "Not Now" },
  });
  if (answer === go || answer === "Ok") relink();
};

/** Point the workspace at other files for its data. Its changes are made on them again; what has no place there is kept. */
const relink = async () => {
  const picked = await openDialog({ multiple: true, title: "The files of this workspace", filters: MODEL_FILES });
  if (picked) await openFiles(Array.isArray(picked) ? picked : [picked]);
};

/** Put the window back the way the workspace was left: the side, the list, and the pages open as tabs. */
const restoreUi = async (ui: WsUi<Stop>) => {
  if (ui.tabs.length === 0) return;
  const usable = ui.tabs.filter((stop) => s().opened || studioStop(stop));
  if (usable.length === 0) return;
  const ids = usable.map(() => ++marks.tabSeq);
  const at = Math.min(Math.max(ui.tabs.slice(0, ui.front + 1).filter((stop) => usable.includes(stop)).length - 1, 0), usable.length - 1);
  marks.pageSeq++;
  set({ pageTabs: usable.map((stop, i) => ({ id: ids[i], items: [stop], at: 0, title: "" })), front: ids[at], trail: { items: [usable[at]], at: 0 }, page: null });
  await show(usable[at]);
  if (s().opened && (ui.mode === "data" || ui.mode === "studio")) set({ mode: ui.mode === "studio" && hasSchema() ? "studio" : "data" });
  if (s().opened && [...TABS.map((t) => t.id as string), "problems"].includes(ui.tab)) set({ tab: ui.tab });
};

/** Tell the workspace how the window stands, so that Save and the draft keep it. */
export const syncUi = () => {
  const { trail: t, pageTabs: tabs, front, mode, tab } = s();
  const stops = tabs.map((x) => (x.id === front ? t.items[t.at] : x.items[x.at]));
  const kept = stops.filter((stop): stop is Stop => !!stop);
  const now = stops[tabs.findIndex((x) => x.id === front)];
  return invoke("workspace_ui", { ui: { mode, tab, tabs: kept, front: Math.max(now ? kept.indexOf(now) : 0, 0) } }).catch(() => {});
};

// Data sources and what plugins bring.

/** Bring up the form of the data source `id`. */
export const askSource = (id: string, values?: Record<string, string>) => {
  const source = s().sources.find((x) => x.id === id);
  if (source) set({ sourceForm: { source, values } });
  else message(`There is no data source "${id}": the plugin that brings it is not installed or is switched off (Settings → Plugins).`, { title: "The model could not be opened", kind: "error" });
};

/** Load from a data source with what its form holds. A failure stays with the form. */
export const openSource = async (id: string, values: Record<string, string>) => {
  if (s().loading) return;
  await load(() => invoke<Opened>("open_source", { id, values }));
  set({ waiting: null, sourceForm: null });
};

/** The object on show, as plugins are told about it. */
export const shownObject = (): ObjectInfo | null => {
  const d = detail();
  return d ? { id: d.id, label: d.label, class: d.class } : null;
};

/** A menu entry of a plugin was chosen: its own dialog where it has one, the form where it asks for something, else it runs. */
export const askPlugin = (key: string) => {
  const entry = s().entries.find((e) => e.key === key);
  if (!entry || !s().opened || (entry.needs === "object" && !detail())) return;
  if (dialogFor(key)) set({ pluginOwn: entry });
  else if (entry.params.length > 0) set({ pluginForm: entry });
  else runPlugin(entry, {}).catch((e) => message(String(e), { title: entry.title, kind: "error" }));
};

/** Findings of a check are in: the lists and the page follow, and the problems come to the front. */
export const checked = async (validation: Validation) => {
  set({ validation });
  await refresh();
  bump();
  const now = here();
  if (now) show(now, true);
  set({ mode: "data", tab: "problems" });
};

/** Run what a plugin brought, with the values its form holds. A failure is the caller's to show. */
export const runPlugin = async (entry: Entry, values: Record<string, string>) => {
  const args = { key: entry.key, values, selected: detail()?.id ?? null };
  if (entry.kind === "exporter") {
    const dir = await openDialog({ directory: true, title: `Export ${entry.title}` });
    if (typeof dir !== "string") return;
    const paths = await invoke<string[]>("plugin_export", { ...args, dir });
    set({ pluginForm: null, pluginDone: { title: entry.title, done: { message: `${paths.length} ${paths.length === 1 ? "file" : "files"} written.`, table: { columns: ["File"], rows: paths.map((p) => [p]), res: paths.map(() => null) }, reveal: null, changes: null } } });
  } else if (entry.kind === "check") {
    const out = await invoke<Checked>("plugin_check", args);
    set({ pluginForm: null });
    await checked(out.validation as Validation);
    set({ ruleNote: { text: `${entry.title}: ${out.findings.toLocaleString()} ${out.findings === 1 ? "finding" : "findings"}`, details: out.notes, bad: false } });
  } else {
    const [done, state] = await invoke<[Done, EditState]>("plugin_command", args);
    set({ pluginForm: null });
    if (done.changes) await edited(state);
    if (done.reveal !== null) await goTo(done.reveal);
    // Changes that all went in show in the model and under Review Changes; only what was left out needs saying.
    const told = done.changes !== null && (done.changes.conflicts.length > 0 || done.changes.skipped_total > 0 || done.changes.applied === 0);
    if (done.message || done.table || told) set({ pluginDone: { title: entry.title, done } });
  }
};

/** What the components of the plugin `plugin` can ask of this window. One per plugin, so that what is handed to them stays the same. */
const hosts = new Map<string, Host>();
export const hostOf = (plugin: string): Host => {
  let host = hosts.get(plugin);
  if (!host) {
    host = {
      call: (method, payload) => invoke("plugin_call", { plugin, method, payload: payload ?? null, selected: detail()?.id ?? null }),
      run: async (id, values) => {
        const entry = s().entries.find((e) => e.key === `${plugin}/${id}`);
        if (!entry) throw new Error(`${plugin} has nothing called ${id}`);
        await runPlugin(entry, values ?? {});
      },
      goTo: async (id) => {
        const res = await invoke<number | null>("plugin_object", { id });
        if (res !== null) await goTo(res);
      },
      close: () => set({ pluginOwn: null }),
      select: (res) => void select(res),
      menu: (res) => void objectMenu(res, "plugin"),
      show: (page, state) => showPage(`${plugin}/${page}`, state),
      save: async (file, text) => {
        const target = await saveDialog({ title: file.title, defaultPath: file.name, filters: [{ name: file.kind, extensions: [file.extension] }] });
        const made = target ? text() : null;
        if (target && made !== null) await invoke("plugin_save_text", { path: target, text: made });
      },
      model: () => s().shape,
      define: (iri) => void (hasSchema() && define(iri)),
      place: (ask) => saveDialog({ title: ask.title, defaultPath: `${stem()} ${ask.name}` }),
    };
    hosts.set(plugin, host);
  }
  return host;
};

/** Put the model `fetch` loads on show. */
const load = async (fetch: () => Promise<Opened>) => {
  set({ loading: true, error: "" });
  try {
    const o = await fetch();
    set({ bare: null });
    // A workspace brings its changes along: they are made on the model as it loads.
    set({ edit: (await invoke<EditState | null>("edit_state")) ?? UNEDITED });
    set({ editing: null, query: "", schemaQuery: "", problemQuery: "", validation: null, effect: null, mode: "data", klass: "", scope: null, profiles: 0, found: null, page: null });
    reshaped();
    set({ classes: await invoke<ClassCount[]>("classes") });
    set((st) => ({ trail: { items: [], at: -1 }, pageTabs: st.pageTabs.filter((t) => t.id === st.front) }));
    // The list last looked at comes back, where the model has it.
    const last = localStorage.getItem("cimlens.tab");
    set({ tab: last === "classes" || last === "models" ? last : o.summary.hierarchy_roots > 0 ? "hierarchy" : "classes" });
    set({ pickedSchema: (await invoke<Ws>("workspace_state")).picked });
    set({ opened: o });
    bump();
    check();
    const note = o.replayed && replayNote(o.replayed);
    if (note) message(note, { title: "Not every change of the workspace fits the data as it is now", kind: "warning" });
    offerKept();
  } finally {
    set({ loading: false });
  }
};

/** Projects made before workspaces existed are kept by the app. Those that fit the model are offered to a workspace that has none. */
const offerKept = async () => {
  if (localStorage.getItem("cimlens.kept-projects") === "never" || (await invoke<Ws>("workspace_state")).projects > 0) return;
  const fitting = (await invoke<KeptProject[]>("studio_library")).filter((k) => k.fits);
  if (fitting.length === 0) return;
  const add = "Add";
  const never = "Don't Ask Again";
  const answer = await message(`${fitting.map((k) => k.title).join(", ")}\n\nProfiles now belong to a workspace and are saved with it. ${fitting.length === 1 ? "This one was" : "These were"} made before and ${fitting.length === 1 ? "fits" : "fit"} this model. The studio can add ${fitting.length === 1 ? "it" : "them"} later too.`, {
    title: `Add your ${fitting.length === 1 ? "profile" : "profiles"} to this workspace?`,
    kind: "info",
    buttons: { yes: add, no: never, cancel: "Not Now" },
  });
  if (answer === add || answer === "Yes") await studioTry("studio_adopt", { ids: fitting.map((k) => k.id) });
  else if (answer === never || answer === "No") localStorage.setItem("cimlens.kept-projects", "never");
};

/** Add projects the app kept from before workspaces: all of them when there is one, else the one chosen. */
export const addKept = async () => {
  const kept = await invoke<KeptProject[]>("studio_library");
  const take = async (ids: string[]) => {
    if (!(await studioTry("studio_adopt", { ids }))) return;
    set({ keptCount: (await invoke<KeptProject[]>("studio_library")).length });
    visit({ studio: true });
  };
  if (kept.length === 0) message("There are no projects from before workspaces that this workspace does not have.", { title: "Nothing to add", kind: "info" });
  else if (kept.length === 1) take([kept[0].id]);
  else popupMenu(kept.map((k) => ({ label: k.title, note: `${k.definitions} ${k.definitions === 1 ? "definition" : "definitions"}`, run: () => take([k.id]) })), "Add to this workspace");
};

/** Validation runs after the model is on screen; the lists do not wait for it. */
export const check = () =>
  invoke<Validation | null>("validate").then((v) => {
    set({ validation: v, problemsLeft: v ? allProblems(v) : 0 });
    bump();
    const now = here();
    if (now) show(now, true);
    invoke<Effect | null>("studio_effect").then((effect) => set({ effect }));
  });
