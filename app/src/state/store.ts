/** The store itself: what it holds, what is read off it, and the plain switches. */

import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { XmlFile } from "../Xml";
import type { DataSource } from "../Source";
import { type Done, type Entry, type Place } from "../Plugins";
import type { Comparison } from "../Compare";
import type { ChangesStart, EditState } from "../Changes";
import type { Choices, Effect, Form, StudioState } from "../Studio";
import type { Section } from "../Settings";
import type { Found } from "../About";
import { type Ws } from "../workspace";
import { type Opened, type Summary, type Validation, type Page, type ClassCount, type RuleProgress, type Sheet, type Stop, type PageTab, type Missing, type Prop, type Sharing, UNEDITED } from "./types";

export const TABS = [
  { id: "hierarchy", label: "Hierarchy" },
  { id: "classes", label: "Classes" },
  { id: "models", label: "Models" },
] as const;

export type State = {
  opened: Opened | null;
  /** The workspace of the window: what Save writes. */
  ws: Ws | null;
  /** The schema on show while no model is loaded: the studio works without one. */
  bare: Summary | null;
  /** How many projects the app keeps from before workspaces that this workspace does not have. */
  keptCount: number;
  /** The standards the studio can be opened with. */
  bases: { id: string; title: string }[];
  /** The data source a workspace names, while its data has not been loaded from it yet. */
  waiting: { id: string; title: string; values: Record<string, string> } | null;
  loading: boolean;
  /** The data sources this build offers besides files, and the one whose form is up. */
  sources: DataSource[];
  sourceForm: { source: DataSource; values?: Record<string, string> } | null;
  /** What plugins brought besides data sources, the form that asks for an entry's parameters, and what running one came to. */
  entries: Entry[];
  pluginForm: Entry | null;
  pluginOwn: Entry | null;
  pluginDone: { title: string; done: Done } | null;
  error: string;
  tab: string;
  epoch: number;
  query: string;
  schemaQuery: string;
  problemQuery: string;
  validation: Validation | null;
  problemsLeft: number;
  found: { total: number; micros: number } | null;
  page: Page | null;
  leftWidth: number;
  classes: ClassCount[];
  klass: string;
  scope: { res: number; label: string } | null;
  /** Bit mask of the profiles to show; 0 shows all. */
  profiles: number;
  showUnset: boolean;
  palette: boolean;
  /** The settings on show: which part, and for Plugins a package to look at right away. */
  settings: { section: Section; install?: string } | null;
  /** What files may end in for a plugin's format to read them. */
  formats: string[];
  /** The About dialog; `look` when it opens to look for a new version. */
  about: { look: boolean } | null;
  /** A newer version of the app, once one was found. */
  update: Found | null;
  rulesDialog: boolean;
  edit: EditState;
  /** Store index of the attribute whose value is being typed. */
  editing: number | null;
  changesDialog: boolean;
  /** What the Changes dialog does as it opens, when a menu entry asked for more than a look. */
  changesStart: ChangesStart | undefined;
  /** Set while rules run: progress and the seconds gone by. */
  ruleRun: { progress: RuleProgress | null; seconds: number; stopping: boolean } | null;
  /** What the last rule run came to; shown until dismissed. */
  ruleNote: { text: string; details: string[]; bad: boolean } | null;
  /** Whether the dialog of the rule run is open; closed, the status bar has a line about the run. */
  ruleRunDialog: boolean;
  /** Schema chosen by hand for this model; null leaves it to the model's namespace. */
  pickedSchema: string | null;
  /** Data: the loaded model. Studio: the schema it is read against, and the profiles of one's own. */
  mode: "data" | "studio";
  studio: StudioState | null;
  /** What the project comes to on the loaded model; null while that is being worked out. */
  effect: Effect | null;
  choices: Choices;
  studioForm: Form | null;
  /** RDFS and SHACL of the definition on show, when it is the project's. */
  preview: [string, string] | null;
  /** The profiles the schema is made of, with what their files say about them: more than the data has kinds of file. */
  sheets: Sheet[];
  /** The ones the schema list is kept to; none shows all. */
  sheetPick: string[];
  jump: { index: number; nonce: number };
  trail: { items: Stop[]; at: number };
  /** The pages open side by side as tabs. Each has a history of its own; `trail` is that of the one in front. */
  pageTabs: PageTab[];
  front: number;
  /** The tab whose name is being typed. */
  renaming: number | null;
  exporting: boolean;
  /** The model on show compared with another: what the two differ in. */
  comparison: Comparison | null;
  /** The object whose XML is on show. */
  xmlOf: { label: string; tag: string; files: XmlFile[] } | null;
  /** Counts up whenever another model is loaded or the loaded one changes shape: what plugins fetched for one is stale for the next. */
  shape: number;
  /** The pages of plugins that have something to show of the loaded model, as `plugin/page`. */
  offered: string[];
  /** Where the object on show can be pointed out on such pages. */
  places: { key: string; places: Place[] }[];
  /** Counts up when the menu asks for the table's export. */
  tableExport: number;
  /** A value that was not taken: what was typed stays in the field, with the reason under it. */
  editError: { prop: number; draft: string; text: string } | null;
  /** The attribute, not set so far, that is being given a value: by its IRI, with what was refused. */
  adding: { iri: string; draft: string; error: string } | null;
  /** The association, not set so far, that is being pointed at an object. */
  refNew: Missing | null;
  /** The reference being pointed elsewhere. */
  refAt: Prop | null;
  /** Counts up when the window comes to the front: the menu is told again what applies to it. */
  focused: number;
  /** Whether AI clients may work with the data of this window; none until looked up. */
  sharing: Sharing | null;
};

export const useApp = create<State>(() => ({
  opened: null,
  ws: null,
  bare: null,
  keptCount: 0,
  bases: [],
  waiting: null,
  loading: false,
  sources: [],
  sourceForm: null,
  entries: [],
  pluginForm: null,
  pluginOwn: null,
  pluginDone: null,
  error: "",
  tab: "hierarchy",
  epoch: 0,
  query: "",
  schemaQuery: "",
  problemQuery: "",
  validation: null,
  problemsLeft: 0,
  found: null,
  page: null,
  leftWidth: Number(localStorage.getItem("cimlens.split")) || 420,
  classes: [],
  klass: "",
  scope: null,
  profiles: 0,
  showUnset: false,
  palette: false,
  settings: null,
  formats: [],
  about: null,
  update: null,
  rulesDialog: false,
  edit: UNEDITED,
  editing: null,
  changesDialog: false,
  changesStart: undefined,
  ruleRun: null,
  ruleNote: null,
  ruleRunDialog: false,
  pickedSchema: null,
  mode: "data",
  studio: null,
  effect: null,
  choices: { types: [], classes: [], profiles: [] },
  studioForm: null,
  preview: null,
  sheets: [],
  sheetPick: [],
  jump: { index: 0, nonce: 0 },
  trail: { items: [], at: -1 },
  pageTabs: [{ id: 1, items: [], at: -1, title: "" }],
  front: 1,
  renaming: null,
  exporting: false,
  comparison: null,
  xmlOf: null,
  shape: 0,
  offered: [],
  places: [],
  tableExport: 0,
  editError: null,
  adding: null,
  refNew: null,
  refAt: null,
  focused: 0,
  sharing: null,
}));

export const s = useApp.getState;
export const set = useApp.setState;
export const bump = () => set((st) => ({ epoch: st.epoch + 1 }));
/** The model is another one, or has another shape: plugins ask again what they kept of it. */
export const reshaped = () => set((st) => ({ shape: st.shape + 1 }));

/** The filter box, and the pane that shows the page: it scrolls as a whole, so a new page would otherwise open wherever the last one was left. */
export const searchBox: { current: HTMLInputElement | null } = { current: null };
export const pane: { current: HTMLElement | null } = { current: null };

/**
 * What several parts of the state count with: the page and the tab asked for last, and `aside`, set while a
 * click with Cmd or Ctrl held is being handled: what it opens goes to a new tab.
 */
export const marks = { pageSeq: 0, tabSeq: 1, aside: false };

// What follows from the state, asked as it stands.

export const project = () => s().studio?.active ?? null;
/** What a profile is, for hovering its short name. */
export const profileTip = (name: string) => {
  const sheet = s().sheets.find((x) => x.name === name);
  if (!sheet) return name;
  return [`${sheet.name} · ${sheet.title}${sheet.version ? ` ${sheet.version}` : ""}`, sheet.doc, sheet.uri].filter(Boolean).join("\n");
};
/** The schema on show, by its title: the one the model is read against, or the one the studio was opened with. */
export const schemaTitle = () => s().opened?.summary.schema ?? s().bare?.schema ?? null;
export const hasSchema = () => !!schemaTitle();
/** Whether the workspace holds anything: data, profiles or a standard on show. */
export const holds = () => !!s().ws && !s().ws!.empty;
export const inSchema = () => s().mode === "studio";
export const filtering = () => s().query.trim() !== "" || s().klass !== "" || s().scope !== null || s().profiles !== 0;
export const inProblems = () => s().tab === "problems";
export const view = () => (inSchema() ? "schema" : inProblems() ? "problems" : filtering() ? "search" : s().tab);
/** The filter box belongs to the list on show. */
export const boxText = () => (inSchema() ? s().schemaQuery : inProblems() ? s().problemQuery : s().query);
export const detail = () => {
  const p = s().page;
  return p?.kind === "object" ? p.detail : null;
};
export const problemsOf = (iri: string) => (detail()?.problems ?? []).filter((p) => p.iri === iri);
export const profileOn = (names: string[]) => {
  const mask = s().profiles;
  if (mask === 0) return true;
  const all = s().opened?.summary.profiles ?? [];
  return names.some((n) => all.some((p) => p.name === n && (p.bit & mask) !== 0));
};
/** Attributes the standard defines for the object on show that no file sets, within the chosen profiles. */
export const unset = () => (detail()?.missing ?? []).filter((m) => profileOn(m.profiles));
export const overlay = () => {
  const st = s();
  return !!st.sourceForm || !!st.pluginForm || !!st.pluginOwn || !!st.pluginDone || !!st.studioForm || !!st.about || !!st.settings || st.rulesDialog || (st.ruleRunDialog && (!!st.ruleRun || !!st.ruleNote)) || st.changesDialog || st.palette || !!st.xmlOf || !!st.comparison || !!st.refAt || !!st.refNew || !!st.sharing?.asking;
};

// Simple switches.

export const setTab = (tab: string) => set({ tab });
export const setStandards = (on: boolean) => set({ settings: on ? { section: "standards" } : null });
export const setSettings = (settings: State["settings"]) => set({ settings });
export const setPalette = (palette: boolean) => set({ palette });
export const setAbout = (about: State["about"]) => set({ about });
export const setRulesDialog = (rulesDialog: boolean) => set({ rulesDialog });
export const setChangesDialog = (changesDialog: boolean) => set({ changesDialog });
export const showChanges = (start?: ChangesStart) => set({ changesStart: start, changesDialog: true });
export const setRuleNote = (ruleNote: State["ruleNote"]) => set({ ruleNote });
export const setRuleRunDialog = (ruleRunDialog: boolean) => set({ ruleRunDialog });
export const setRenaming = (renaming: number | null) => set({ renaming });
export const setXmlOf = (xmlOf: State["xmlOf"]) => set({ xmlOf });
export const setSourceForm = (sourceForm: State["sourceForm"]) => set({ sourceForm });
export const setPluginForm = (pluginForm: Entry | null) => set({ pluginForm });
export const setPluginDone = (pluginDone: State["pluginDone"]) => set({ pluginDone });
export const setStudioForm = (studioForm: Form | null) => set({ studioForm });
export const setRefAt = (refAt: Prop | null) => set({ refAt });
export const setRefNew = (refNew: Missing | null) => set({ refNew });
export const setAdding = (adding: State["adding"]) => set({ adding });
export const setMode = (mode: "data" | "studio") => set({ mode });
export const toggleUnset = () => set((st) => ({ showUnset: !st.showUnset }));
export const refreshStudio = () => invoke<StudioState>("studio_state").then((studio) => set({ studio }));
export const refreshUpdate = () => invoke<{ found: Found | null }>("about").then((info) => set({ update: info.found }));
