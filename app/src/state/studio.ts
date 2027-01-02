/** The studio, the schema in use and rule runs. */

import { invoke } from "@tauri-apps/api/core";
import { message, open as openDialog } from "@tauri-apps/plugin-dialog";
import { type Checked } from "../Plugins";
import type { StudioHooks } from "../Definition";
import type { Choices, Form, StudioState } from "../Studio";
import { type Summary, type Validation, clock } from "./types";
import { set, s, bump, project, setStandards, refreshStudio } from "./store";
import { here, show, define, visit, switchMode } from "./pages";
import { check, showBare, checked } from "./files";
import { refresh } from "./list";

// The studio.

/**
 * Run a command of the studio. Where it changed a project, the model is read against the
 * new schema: lists, the page on show and the findings follow.
 */
export const studioRun = async (command: string, args: Record<string, unknown> = {}) => {
  const out = await invoke<StudioState & { summary: Summary | null }>(command, args);
  set({ studio: out });
  const o = s().opened;
  if (out.summary && o) {
    set({ validation: null, ruleNote: null, effect: null, opened: { ...o, summary: out.summary } });
    if (!out.summary.schema) set({ mode: "data" });
    await refresh();
    bump();
    const now = here();
    if (now) await show(now, true);
    check();
  } else if (out.summary) {
    // No model: the schema alone follows the project.
    set({ bare: out.summary });
    await refresh();
    bump();
    const now = here();
    if (now) await show(now, true);
  }
  return out;
};
/** The same, with what goes wrong said in a dialog. */
export const studioTry = (command: string, args: Record<string, unknown> = {}) => studioRun(command, args).catch((e) => (message(String(e), { title: "The project was not changed", kind: "error" }), null));
export const studioStep = (back: boolean) => studioTry("studio_step", { back });
export const studioSelect = (id: string) => studioRun("studio_select", { id });

export const openForm = async (form: Form) => {
  // Everything but a project needs a project to go to.
  if (form.kind !== "project" && !project()) return set({ studioForm: { kind: "project", rename: false } });
  try {
    set({ choices: await invoke<Choices>("studio_choices") });
  } catch (e) {
    // An app built before the studio existed has no such command: say so instead of doing nothing.
    return void message(String(e), { title: "The studio is not available in this build of the app", kind: "error" });
  }
  set({ studioForm: form });
};
/** What was asked to be defined before there was a project to define it in. */
let pendingInfer: string[] | null = null;
/** Define classes and attributes the model uses from how it uses them; one of them is then shown. */
export const defineFromData = async (iris: string[]) => {
  if (!project()) {
    pendingInfer = iris;
    return openForm({ kind: "project", rename: false });
  }
  const out = await studioTry("studio_infer", { iris });
  if (out && iris.length === 1) define(iris[0]);
  else if (out) visit({ studio: true });
};
export const defineOne = (iri: string) => defineFromData([iri]);
/** A form was filled in. The definition it made or renamed is shown. */
export const submitForm = async (command: string, args: Record<string, unknown>) => {
  const out = await studioRun(command, args);
  const p = out.active;
  const op = (args.op ?? {}) as { op?: string; class?: { iri: string; name: string }; attr?: { iri: string; class: string; name: string }; was?: string | null };
  if (command === "studio_create") {
    const waiting = pendingInfer;
    pendingInfer = null;
    if (waiting) defineFromData(waiting);
    else visit({ studio: true });
  } else if (p && op.op === "put_class" && op.class) {
    define(op.class.iri || p.namespace + op.class.name.trim());
  } else if (p && op.op === "put_attr" && op.attr && op.was) {
    const iri = op.attr.iri || `${p.namespace}${op.attr.class.split("#").pop()}.${op.attr.name.trim()}`;
    const on = s().page;
    if (on?.kind === "def" && on.iri === op.was && iri !== op.was) define(iri);
  }
};
/** What a definition's page can do to the project. The functions stay the same; `project` is the one at the time of asking. */
const hooks: Omit<StudioHooks, "project"> = {
  onAdd: (owner, assoc) => openForm({ kind: "attr", owner, assoc }),
  onSubclass: (parent) => openForm({ kind: "class", enumeration: false, parent }),
  onEdit: (iri) => {
    const c = project()?.classes.find((x) => x.iri === iri);
    const a = project()?.attributes.find((x) => x.iri === iri);
    if (c) openForm({ kind: "class", enumeration: c.kind === "enumeration", edit: c });
    else if (a) openForm({ kind: "attr", owner: { iri: a.class, name: a.class.split("#").pop() ?? a.class }, assoc: a.assoc, edit: a });
  },
  onDrop: async (iri) => {
    const c = project()?.classes.find((x) => x.iri === iri);
    const with_ = c ? project()!.attributes.filter((a) => a.class === iri).length : 0;
    const go = "Remove";
    const answer = await message(`${with_ > 0 ? `Its ${with_} ${with_ === 1 ? "attribute goes" : "attributes go"} with it. ` : ""}Undo brings it back.`, {
      title: `Remove ${iri.split("#").pop()} from ${project()?.title}?`,
      kind: "warning",
      buttons: { ok: go, cancel: "Cancel" },
    });
    if (answer !== go && answer !== "Ok") return;
    if (await studioTry("studio_apply", { op: { op: "drop", iri } })) visit({ studio: true });
  },
  onMult: (iri, mult) => {
    const a = project()?.attributes.find((x) => x.iri === iri);
    if (a && mult) studioTry("studio_apply", { op: { op: "put_attr", attr: { ...a, mult }, was: iri } });
    else if (!a) studioTry("studio_apply", { op: { op: "override", iri, mult } });
  },
  onInfer: (iri) => defineFromData([iri]),
};
export const studioHooks = (): StudioHooks => ({ project: project(), ...hooks });
export const exportProject = async () => {
  const dir = await openDialog({ directory: true, title: `Export ${project()?.title} into a folder` });
  if (!dir || Array.isArray(dir)) return;
  try {
    const written = await invoke<string[]>("studio_export", { dir });
    await message(`RDFS per profile, the constraints as SHACL, and the project file:\n\n${written.join("\n")}`, { title: "Project exported", kind: "info" });
  } catch (e) {
    message(String(e), { title: "The project could not be exported", kind: "error" });
  }
};
export const importProject = async () => {
  const path = await openDialog({ title: "Import a project", filters: [{ name: "Project file", extensions: ["json"] }] });
  if (path && !Array.isArray(path) && (await studioTry("studio_import", { path }))) visit({ studio: true });
};
export const removeProject = async (id: string) => {
  const title = s().studio?.projects.find((x) => x.id === id)?.title ?? id;
  const go = "Remove";
  const answer = await message("The project and everything it defines is taken out of this workspace. Export it first to keep a copy.", { title: `Remove ${title}?`, kind: "warning", buttons: { ok: go, cancel: "Cancel" } });
  if (answer === go || answer === "Ok") studioTry("studio_remove", { id });
};
export const enableProject = (id: string, enabled: boolean) => studioTry("studio_enable", { id, enabled });
export const dropProfile = (name: string) => studioTry("studio_apply", { op: { op: "drop_profile", name } });
/** A project of the Standards dialog is opened in the studio. */
export const openProject = async (id: string) => {
  setStandards(false);
  await studioRun("studio_select", { id });
  set({ mode: "studio" });
  visit({ studio: true });
};

/** The findings about one attribute or class, in the data's problems list. */
export const showProblemsOf = (subject: string) => {
  switchMode("data");
  set({ tab: "problems", problemQuery: subject });
  refresh();
};

/** The standards changed: read the loaded model against the new selection. */
export const reloadSchema = async (pick?: string | null) => {
  const o = s().opened;
  if (!o) {
    // No model: the schema on show is read again.
    const again = s().bare && (await invoke<Summary | null>("reload_schema"));
    if (again) await showBare(again);
    return;
  }
  if (pick !== undefined) set({ pickedSchema: pick });
  const summary = pick !== undefined ? await invoke<Summary | null>("pick_schema", { id: pick }) : await invoke<Summary | null>("reload_schema");
  if (!summary) return;
  set({ validation: null, ruleNote: null, opened: { ...o, summary } });
  if (!summary.schema) set({ mode: "data" });
  await refresh();
  bump();
  const now = here();
  if (now) show(now, true);
  check();
};
export const standardsChanged = () => (reloadSchema(), refreshStudio());

// Rules.

/** Run the chosen rule files; the lists stay usable meanwhile. */
export const runRules = async (chosen: string[]) => {
  set({ rulesDialog: false });
  if (s().ruleRun || chosen.length === 0) return;
  set({ ruleNote: null });
  const started = Date.now();
  set({ ruleRun: { progress: null, seconds: 0, stopping: false }, ruleRunDialog: true });
  const tick = setInterval(() => set((st) => ({ ruleRun: st.ruleRun && { ...st.ruleRun, seconds: (Date.now() - started) / 1000 } })), 500);
  try {
    // The run is a check the Rules plugin brings; which files it runs is the check's one value.
    const done = await invoke<Checked>("plugin_check", { key: "rules/run", values: { files: chosen.join("\n") }, selected: null });
    await checked(done.validation as Validation);
    const files = `${chosen.length} rule ${chosen.length === 1 ? "file" : "files"}`;
    set({
      ruleNote: {
        text: `${done.stopped ? "Rule run stopped" : "Rules done"}: ${done.findings.toLocaleString()} findings from ${files} in ${done.seconds < 10 ? done.seconds.toFixed(1) + " s" : clock(done.seconds)}`,
        details: done.notes,
        bad: done.notes.some((note) => note.includes("could not be run")),
      },
    });
  } catch (e) {
    message(String(e), { title: "The rules could not be run", kind: "error" });
  } finally {
    clearInterval(tick);
    set({ ruleRun: null });
  }
};

export const stopRules = () => {
  set((st) => ({ ruleRun: st.ruleRun && { ...st.ruleRun, stopping: true } }));
  invoke("plugin_cancel");
};
