/** Changes to the model: values, objects made, copied and deleted, and undoing them. */

import { invoke } from "@tauri-apps/api/core";
import { message } from "@tauri-apps/plugin-dialog";
import { type MenuEntry } from "../nativeMenu";
import type { EditState } from "../Changes";
import type { StudioState } from "../Studio";
import type { Summary, Prop, Missing, ClassCount, Stop, Click } from "./types";
import { set, bump, s, detail, reshaped } from "./store";
import { here, show, select, define, newTab } from "./pages";
import { SHOW_ATTRIBUTE, DEFINE_ATTRIBUTE } from "./menus";
import { check } from "./files";
import { defineFromData } from "./studio";
import { refresh, copy, popup } from "./list";

// Changes to the data.

/** Values changed: lists, the open page and the findings are read again. */
export const edited = async (state: EditState) => {
  set({ edit: state });
  await refresh();
  bump();
  const now = here();
  if (now) await show(now, true);
  // The findings follow when they are ready; the page does not wait for them.
  if (s().validation) check();
};

/**
 * Something of this window was changed from outside it, by a client of the MCP server: values or
 * objects of the model, the projects of the studio, or the findings. What is on show is read again,
 * as after the same change made here; an object the change was about is shown.
 */
export const changedOutside = async (e: { what: string; object: string | null }) => {
  if (e.what === "problems") return void check();
  if (e.what === "studio") {
    const [studio, summary] = await Promise.all([invoke<StudioState>("studio_state"), invoke<Summary | null>("summary")]);
    set({ studio });
    const o = s().opened;
    if (summary && o) set({ validation: null, ruleNote: null, effect: null, opened: { ...o, summary } });
    else if (summary) set({ bare: summary });
    await refresh();
    bump();
    const now = here();
    if (now) await show(now, true);
    if (o) check();
    return;
  }
  const state = await invoke<EditState | null>("edit_state");
  if (!state) return;
  const res = e.object ? await invoke<number | null>("plugin_object", { id: e.object }) : null;
  if (e.what === "model") return restructured({ state, res });
  set({ editing: null });
  if (res != null) select(res);
  await edited(state);
};

/** What the edit field starts with: an enumeration value goes by its name, the namespace stays. */
export const editText = (p: Prop) => (p.kind === "enum" ? p.raw.slice(p.raw.lastIndexOf("#") + 1) : p.raw);

export const startEdit = (prop: number) => set({ editError: null, editing: prop });
export const stopEdit = () => set({ editError: null, editing: null });
/** What the field holds as it opens. */
export const draft = (p: Prop) => (s().editError?.prop === p.prop ? s().editError!.draft : editText(p));

export const commit = async (p: Prop, text: string) => {
  if (s().editing !== p.prop) return;
  const refused = s().editError;
  stopEdit();
  // Leaving the field with the text that was refused gives the edit up.
  if (text === editText(p) || (refused?.prop === p.prop && refused.draft === text)) return;
  const value = p.kind === "enum" ? p.raw.slice(0, p.raw.lastIndexOf("#") + 1) + text.trim() : text;
  try {
    await edited(await invoke<EditState>("edit_set", { prop: p.prop, value }));
  } catch (e) {
    set({ editError: { prop: p.prop, draft: text, text: String(e) }, editing: p.prop });
  }
};

export const startAdd = (m: Missing) => (m.kind === "ref" ? set({ refNew: m }) : set({ adding: { iri: m.iri, draft: "", error: "" } }));
/** Write the attribute into the object. It is then a value like any other; undo takes it out again. */
export const commitAdd = async (m: Missing, value: string, target: number | null = null) => {
  const res = detail()?.res;
  if (res == null) return;
  if (target == null && s().adding?.iri !== m.iri) return;
  set({ adding: null, refNew: null });
  // Leaving the field empty, or with what was refused, gives it up.
  if (target == null && value === "") return;
  try {
    await restructured(await invoke<{ state: EditState; res: number | null }>("attribute_add", { res, iri: m.iri, value, target }));
  } catch (e) {
    if (target == null) set({ adding: { iri: m.iri, draft: value, error: String(e) } });
    else message(String(e), { title: "The model was not changed", kind: "error" });
  }
};

const revertProp = async (p: Prop) => edited(await invoke<EditState>("edit_revert", { props: [p.prop] }));

/** Undo or redo one step and show an object it touched. */
export const editStep = async (back: boolean) => {
  if (back ? !s().edit.can_undo : !s().edit.can_redo) return;
  set({ editing: null });
  const move = await invoke<{ state: EditState; res: number | null; rebuilt: boolean }>("edit_step", { back });
  if (move.rebuilt) return restructured(move);
  if (move.res != null) select(move.res);
  await edited(move.state);
};

/**
 * Objects were added or removed, or a reference was set: the model was read again and every
 * object has a new number. What is on show is fetched anew, and the trail starts over.
 */
export const restructured = async (r: { state: EditState; res: number | null }) => {
  set({ editing: null, adding: null, refAt: null, refNew: null, edit: r.state, scope: null });
  set({ classes: await invoke<ClassCount[]>("classes") });
  const was = here();
  const stop: Stop | null = r.res != null ? { res: r.res } : was && !("res" in was) ? was : null;
  // The other tabs keep what does not go by an object's number; a tab left with nothing closes.
  set((st) => ({
    trail: stop ? { items: [stop], at: 0 } : { items: [], at: -1 },
    pageTabs: st.pageTabs
      .map((t) => {
        if (t.id === st.front) return t;
        // A plugin's page stays, without what it showed: that was named by the numbers of the model as it was.
        const items = t.items.filter((x) => !("res" in x)).map((x) => ("page" in x ? { page: x.page } : x));
        return { ...t, items, at: items.length - 1 };
      })
      .filter((t) => t.id === st.front || t.items.length > 0),
  }));
  // The hierarchy is folded again: open it down to the object, as it was before.
  const index = r.res != null && s().tab === "hierarchy" && !s().query && !s().klass ? await invoke<number | null>("reveal", { res: r.res }) : null;
  await refresh();
  bump();
  if (index != null) set((st) => ({ jump: { index, nonce: st.jump.nonce + 1 } }));
  if (stop) await show(stop, true);
  else set({ page: null });
  // The counts of the status bar are the new model's.
  const summary = await invoke<Summary | null>("summary");
  if (summary && s().opened) set({ opened: { ...s().opened!, summary } });
  reshaped();
  if (s().validation) check();
};

/** Run a change to the model's objects; what goes wrong is said in a dialog. */
export const restructure = async (command: string, args: Record<string, unknown>) => {
  try {
    await restructured(await invoke<{ state: EditState; res: number | null }>(command, args));
  } catch (e) {
    message(String(e), { title: "The model was not changed", kind: "error" });
  }
};

export const duplicate_ = (res: number, label: string, deep: boolean) => restructure("object_copy", { res, deep, name: `${label} copy` });
export const newLike = (res: number, cls: string) => restructure("object_copy", { res, deep: false, name: `New ${cls}` });

/** Ask what goes with the object, then delete. */
export const deleteObject = async (res: number) => {
  const plan = await invoke<{ label: string; class: string; owned: [string, number][]; owned_total: number; references: number; references_cascade: number } | null>("object_delete_plan", { res });
  if (!plan) return;
  const title = `Delete ${plan.class} ${plan.label}?`;
  const refs = (n: number) => (n > 0 ? `${n.toLocaleString()} ${n === 1 ? "reference" : "references"} to what is deleted will be taken out of other objects. ` : "");
  if (plan.owned_total === 0) {
    const go = "Delete";
    const answer = await message(`${refs(plan.references)}Undo brings it back.`, { title, kind: "warning", buttons: { ok: go, cancel: "Cancel" } });
    if (answer === go || answer === "Ok") restructure("object_delete", { res, cascade: false });
    return;
  }
  const shown = plan.owned.slice(0, 6).map(([c, n]) => `${n.toLocaleString()} ${c}`).join(", ") + (plan.owned.length > 6 ? " and more" : "");
  const all = `Delete with ${plan.owned_total.toLocaleString()} ${plan.owned_total === 1 ? "Object" : "Objects"}`;
  const one = "Delete Only This";
  const answer = await message(
    `${plan.owned_total.toLocaleString()} ${plan.owned_total === 1 ? "object belongs" : "objects belong"} to it: ${shown}.\n\n${refs(plan.references_cascade)}Deleting only this object leaves them in the model without it. Undo brings everything back.`,
    { title, kind: "warning", buttons: { yes: all, no: one, cancel: "Cancel" } },
  );
  if (answer === all || answer === "Yes") restructure("object_delete", { res, cascade: true });
  else if (answer === one || answer === "No") restructure("object_delete", { res, cascade: false });
};

/** What can be done to an object as a whole. */
export const objectActions = (res: number, label: string, cls: string): MenuEntry[] => [
  { label: `New ${cls} Like This`, divider: true, run: () => newLike(res, cls) },
  { label: "Duplicate", run: () => duplicate_(res, label, false) },
  { label: "Duplicate with Contents", run: () => duplicate_(res, label, true) },
  { label: "Delete…", run: () => deleteObject(res) },
];

export const propMenu = (e: Click, p: Prop) => {
  const items: MenuEntry[] = [];
  if (p.editable) items.push({ label: "Edit Value", run: () => startEdit(p.prop) });
  if (p.was != null) items.push({ label: "Revert to the File's Value", run: () => revertProp(p) });
  if (s().opened?.summary.schema) items.push(p.known ? { label: SHOW_ATTRIBUTE, run: () => define(p.iri) } : { label: DEFINE_ATTRIBUTE, run: () => defineFromData([p.iri]) });
  if (p.kind === "ref" && p.target != null) {
    const target = p.target;
    items.push({ label: "Open Referenced Object", run: () => select(target) });
    items.push({ label: "Open in New Tab", run: () => newTab({ res: target }) });
  }
  if (p.kind === "ref" || p.kind === "dangling") items.push({ label: "Point at Another Object…", run: () => set({ refAt: p }) });
  items.push({ label: "Copy Value", run: () => copy(p.value) });
  items.push({ label: "Copy Attribute Name", run: () => copy(p.name) });
  items.push({ label: "Copy Attribute IRI", run: () => copy(p.iri) });
  popup(e, items);
};
