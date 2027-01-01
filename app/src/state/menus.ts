/** What can be done with an object, a class or a definition: their menus, and the places plugins show them in. */

import { invoke } from "@tauri-apps/api/core";
import { message, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { popupMenu, type MenuEntry } from "../nativeMenu";
import type { XmlFile } from "../Xml";
import { allExtensions, pageOf, type PageOf, type Place } from "../Plugins";
import type { Comparison } from "../Compare";
import type { ClassCount, Detail, Origin } from "./types";
import { set, s, project, inProblems } from "./store";
import { visit, select, newTab, showTable, define, show } from "./pages";
import { openFiles, hostOf, addKept } from "./files";
import { defineFromData, openForm, importProject } from "./studio";
import { goTo, listClass, copy, type, refresh } from "./list";
import { objectActions } from "./edit";
import { stem, docName } from "./window";

/** The whole model as tables, a class each: a folder of CSV files or one Excel workbook. Edits are part of it. */
export const exportModel = async (format: "csv" | "xlsx") => {
  const path =
    format === "xlsx"
      ? await saveDialog({ title: "Export the model as an Excel workbook", defaultPath: `${stem()}.xlsx`, filters: [{ name: "Excel workbook", extensions: ["xlsx"] }] })
      : await saveDialog({ title: "Export the model as a folder of CSV files", defaultPath: `${stem()} CSV` });
  if (!path) return;
  set({ exporting: true });
  try {
    const out = await invoke<{ classes: number; rows: number; cut: string[] }>("model_export", { path, format });
    const what = `${out.rows.toLocaleString()} objects of ${out.classes} classes`;
    const cut = out.cut.length > 0 ? `\n\nA sheet holds 1,048,575 rows; the rest was left out for: ${out.cut.join(", ")}.` : "";
    await message(`${what}, ${format === "xlsx" ? "a sheet" : "a file"} each. References are written as the mRID of what they point to.${cut}\n\n${path}`, {
      title: "Model exported",
      kind: out.cut.length > 0 ? "warning" : "info",
    });
  } catch (e) {
    await message(String(e), { title: "The model could not be exported", kind: "error" });
  } finally {
    set({ exporting: false });
  }
};

export const MODEL_FILES = [{ name: "CGMES (CIMXML or zip)", extensions: ["xml", "rdf", "zip"] }];
export const compareWith = async () => {
  const picked = await openDialog({ multiple: true, title: "Compare this model with", filters: MODEL_FILES });
  const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
  if (paths.length === 0) return;
  try {
    set({ comparison: await invoke<Comparison>("compare_open", { paths }) });
  } catch (e) {
    message(String(e), { title: "The models could not be compared", kind: "error" });
  }
};
/**
 * The model on show and another as one: the files of both, loaded together.
 * Objects both have become one object, so what they disagree on is said before.
 */
export const assembleWith = async () => {
  const o = s().opened;
  if (!o) return;
  const picked = await openDialog({ multiple: true, title: "Add files to this model", filters: MODEL_FILES });
  const paths = (Array.isArray(picked) ? picked : picked ? [picked] : []).filter((p) => !o.paths.includes(p));
  if (paths.length === 0) return;
  try {
    const c = await invoke<Comparison>("compare_open", { paths });
    await invoke("compare_close");
    const total = (await invoke<ClassCount[]>("classes")).reduce((n, k) => n + k.count, 0);
    const shared = total - c.removed;
    const lines = [`${c.added.toLocaleString()} objects come in new.`];
    if (shared > 0) lines.push(`${shared.toLocaleString()} objects are in both models and become one each.`);
    if (c.changed > 0) lines.push(`${c.changed.toLocaleString()} of those differ in ${c.values.toLocaleString()} values: the object will then carry both. Compare With… shows them.`);
    lines.push("The workspace then has the files of both as its data. Save Model As… writes the model with all of them to a folder of its own.");
    const go = "Add";
    const answer = await message(lines.join("\n"), { title: `Add ${c.name} to ${docName()}?`, kind: c.changed > 0 ? "warning" : "info", buttons: { ok: go, cancel: "Cancel" } });
    if (answer === go || answer === "Ok") openFiles([...o.paths, ...paths]);
  } catch (e) {
    message(String(e), { title: "The files could not be added", kind: "error" });
  }
};
export const endComparison = () => (set({ comparison: null }), invoke("compare_close"));
export const showXml = async (res: number, label: string, tag: string) => set({ xmlOf: { label, tag, files: await invoke<XmlFile[]>("object_xml", { res }) } });
/** Go to a page a plugin brought, showing `state`. */
export const showPage = (key: string, state?: unknown) => visit({ page: key, state });
/** The pages plugins brought, with the plugin each is of. */
const pluginPages = () => allExtensions().flatMap((x) => (x.pages ?? []).map((page) => ({ key: `${x.plugin}/${page.id}`, plugin: x.plugin, page })));
/** Those the top bar offers for the loaded model. */
export const offeredPages = (offered: string[]) => pluginPages().filter((x) => offered.includes(x.key));
/** Ask every plugin page whether the model has something for it. */
export const askPages = async () => {
  const [o, shape] = [s().opened, s().shape];
  const found = o ? await Promise.all(pluginPages().map(async (x) => ((x.page.offered ? await x.page.offered(hostOf(x.plugin)).catch(() => false) : true) ? x.key : null))) : [];
  if (s().opened === o && s().shape === shape) set({ offered: found.filter((k): k is string => k !== null) });
};
/** Where the object `d` can be pointed out on the pages on offer. `from` says where it was asked: on a plugin's page, that page is told what it shows. */
export const placesOf = async (d: Detail, from?: Origin) => {
  const on = s().page;
  const object = { res: d.res, path: d.path.map((a) => a.res) };
  const all = await Promise.all(
    pluginPages()
      .filter((x) => x.page.place && s().offered.includes(x.key))
      .map(async (x) => {
        const here = from === "plugin" && on?.kind === "plugin" && on.key === x.key ? { state: on.state } : undefined;
        return { key: x.key, page: x.page, here: !!here, places: await x.page.place!.find(hostOf(x.plugin), object, here).catch(() => [] as Place[]) };
      }),
  );
  return all.filter((x) => x.places.length > 0);
};
/** Point an object out on a page: there if it has one place, else after asking which. */
export const pointOut = (key: string, places: Place[]) => {
  const page = pageOf(key);
  if (places.length === 1) showPage(key, places[0].state);
  else if (places.length > 1) popupMenu(places.slice(0, 20).map((place) => ({ label: place.name, note: place.note, run: () => showPage(key, place.state) })), page?.place?.title);
};
/** Context menu entries that point an object out where it is laid out: on the map, in a diagram. */
const placeEntries = async (d: Detail, from: Origin): Promise<MenuEntry[]> =>
  (await placesOf(d, from)).map((x) => {
    const title = (x.page as PageOf).place!.title;
    // On the page itself what is offered is another place of the same kind, which is named.
    return { label: x.places.length > 1 ? `${title}…` : x.here ? `${title} ${x.places[0].name}` : title, run: () => pointOut(x.key, x.places) };
  });
/**
 * The context menu of an object. It is the same wherever the object is met (a list, the map,
 * a diagram, an answer of a query, its own page) and lists what the Go and Object menus do
 * for the object on show; only what would lead to where one already is, is left out.
 */
export const objectMenu = async (res: number, from: Origin, extra: MenuEntry[] = []) => {
  const d = await invoke<Detail | null>("object", { res });
  if (!d) return;
  const items: MenuEntry[] = [];
  if (from !== "page" && from !== "list") items.push({ label: "Show Object", run: () => select(res) });
  items.push({ label: "Open in New Tab", run: () => newTab({ res }) });
  items.push({ label: "Show in Hierarchy", divider: items.length > 1, run: () => goTo(res) });
  items.push(...(await placeEntries(d, from)));
  items.push({ label: "Show as XML", divider: true, run: () => showXml(res, d.label, d.class) });
  if (s().opened?.summary.schema) items.push(classEntry(d));
  items.push({ label: "List Objects of This Class", run: () => listClass(d.class) });
  items.push({ label: "Show Class as Table", run: () => showTable(d.class) });
  if (d.contains > 0) items.push({ label: "Filter to Contents", run: () => filterTo(d) });
  items.push({ label: "Copy Name", divider: true, run: () => copy(d.label) });
  items.push({ label: "Copy mRID", run: () => copy(d.id) });
  items.push(...extra);
  items.push(...objectActions(res, d.label, d.class));
  popupMenu(items);
};
/** The one entry that leads from an object to its class in the studio: shown there, or defined from the data where the schema lacks it. */
const classEntry = (d: Detail): MenuEntry => (d.class_known ? { label: SHOW_CLASS, run: () => define(d.class_iri) } : { label: DEFINE_CLASS, run: () => defineFromData([d.class_iri]) });
/** The same for an attribute or a definition of the schema. */
export const SHOW_CLASS = "Show Class in Studio";
export const DEFINE_CLASS = "Define Class in Studio…";
export const SHOW_ATTRIBUTE = "Show Attribute in Studio";
export const DEFINE_ATTRIBUTE = "Define Attribute in Studio…";
/** The menu of a class in the Classes list: what an object's menu offers for its class. */
export const classMenu = async (name: string) => {
  const items: MenuEntry[] = [
    { label: "Show Class as Table", run: () => showTable(name) },
    { label: "List Objects of This Class", run: () => listClass(name) },
  ];
  if (s().opened?.summary.schema) {
    // The schema knows a class by its IRI, which one of its objects tells.
    await invoke("search", { viewId: "quick", query: "", class: name, within: null, profiles: null });
    const first = (await invoke<{ rows: { res: number | null }[] }>("rows", { viewId: "quick", offset: 0, limit: 1 })).rows[0]?.res;
    const d = first != null ? await invoke<Detail | null>("object", { res: first }) : null;
    if (d) items.push({ ...classEntry(d), divider: true });
  }
  items.push({ label: "Copy Name", divider: true, run: () => copy(name) });
  popupMenu(items);
};
/** The menu of a class or an attribute in the studio's list. */
export const defMenu = (iri: string, label: string, kind: string) => {
  const items: MenuEntry[] = [{ label: "Open in New Tab", run: () => newTab({ iri }) }];
  const isClass = kind.includes("class");
  if (isClass && s().opened) {
    items.push({ label: "Show Class as Table", divider: true, run: () => showTable(label) });
    items.push({ label: "List Objects of This Class", run: () => listClass(label) });
  }
  if (isClass && project()) {
    const owner = { iri, name: label };
    items.push({ label: "Add Attribute…", divider: true, run: () => openForm({ kind: "attr", owner, assoc: false }) });
    items.push({ label: "Add Association…", run: () => openForm({ kind: "attr", owner, assoc: true }) });
    items.push({ label: "Add Subclass…", run: () => openForm({ kind: "class", enumeration: false, parent: label }) });
  }
  items.push({ label: "Copy Name", divider: true, run: () => copy(label) });
  items.push({ label: "Copy IRI", run: () => copy(iri) });
  popupMenu(items);
};
/** The menu of a group in the problems list: a rule, an attribute or a class. */
export const problemMenu = (label: string) =>
  popupMenu([
    { label: "Filter Problems to This", run: () => type(label) },
    { label: "Copy", divider: true, run: () => copy(label) },
  ]);
/** What can be added to the project in the studio. */
export const addMenu = () =>
  popupMenu([
    { label: "Class…", run: () => openForm({ kind: "class", enumeration: false }) },
    { label: "Enumeration…", run: () => openForm({ kind: "class", enumeration: true }) },
    { label: "Profile…", divider: true, run: () => openForm({ kind: "profile" }) },
  ]);
/** What is done to the project now and then: its name, and bringing others in. */
export const projectMenu = () => {
  const items: MenuEntry[] = [{ label: "Rename…", run: () => openForm({ kind: "project", rename: true }) }];
  items.push({ label: "Import a Project…", divider: true, run: () => importProject() });
  if (s().keptCount > 0) items.push({ label: "Add an Earlier Project…", run: () => addKept() });
  popupMenu(items);
};
/** List what an object contains; text and class narrow it further. */
export const filterTo = (d: Detail) => {
  set({ mode: "data" });
  if (inProblems()) set({ tab: s().opened!.summary.hierarchy_roots > 0 ? "hierarchy" : "classes" });
  set({ scope: { res: d.res, label: d.label } });
  refresh();
};

export const step = (by: number) => {
  const t = s().trail;
  const at = t.at + by;
  if (at < 0 || at >= t.items.length) return;
  set({ trail: { items: t.items, at } });
  show(t.items[at]);
};
