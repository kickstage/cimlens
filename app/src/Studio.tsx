import { useState } from "react";
import { ChevronDown, Plus, Redo2, Undo2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Select, SelectContent, SelectItem, SelectSeparator, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { ClassBadge, Level, Pill, Twisty } from "@/components/bits";
import { Hint } from "@/components/hint";
import { Segmented } from "@/components/segmented";
import { cn } from "@/lib/utils";
import Dialog, { DialogError, DialogForm } from "./Dialog";
import type { Def } from "./Definition";

export type PValue = { name: string; doc: string };
export type PClass = { iri: string; name: string; doc: string; kind: "class" | "abstract" | "enumeration"; parent: string; package: string; profile: string; values: PValue[] };
export type PAttr = { iri: string; class: string; name: string; doc: string; datatype: string; assoc: boolean; mult: string; profile: string };
export type PProfile = { name: string; uri: string; keyword: string; doc: string };
export type Project = {
  id: string;
  title: string;
  namespace: string;
  prefix: string;
  enabled: boolean;
  profiles: PProfile[];
  classes: PClass[];
  attributes: PAttr[];
  overrides: { iri: string; mult: string }[];
};
export type StudioState = {
  projects: { id: string; title: string; enabled: boolean; definitions: number }[];
  /** The project this window works on. */
  active: Project | null;
  steps: { changes: number; can_undo: boolean; can_redo: boolean };
  added: number;
  /** Definitions of the active project the schema in use has no place for. */
  misplaced: string[];
};
export type Finding = { level: "error" | "warning" | "info"; title: string; subject: string; iri: string; count: number };
export type Undefined = { iri: string; name: string; kind: "class" | "attribute"; uses: number };
export type Effect = { findings: Finding[]; undefined: Undefined[]; micros: number };
export type Choice = { iri: string; name: string; kind: string; unit: string };
export type Choices = { types: Choice[]; classes: Choice[]; profiles: string[] };
/** A form of the studio that is open, and what it starts from. */
export type Form =
  | { kind: "project"; rename: boolean }
  | { kind: "profile"; edit?: PProfile }
  | { kind: "class"; enumeration: boolean; edit?: PClass; parent?: string }
  | { kind: "attr"; owner: { iri: string; name: string }; assoc: boolean; edit?: PAttr };

export const MULTIPLICITIES = ["0..1", "1..1", "0..n", "1..n"];
const local = (iri: string) => iri.slice(iri.lastIndexOf("#") + 1);

/** How a definition of the project is called where a prefix helps to tell it from the standard's. */
export const ownName = (p: Project | null, iri: string) => (p && iri.startsWith(p.namespace) ? `${p.prefix}:${local(iri)}` : local(iri));
export const isOwn = (p: Project | null, iri: string) => !!p && (p.classes.some((c) => c.iri === iri) || p.attributes.some((a) => a.iri === iri));

const DETAIL = "cursor-auto px-[18px] pt-3.5 pb-8 select-text";
const H2 = "mb-1 text-lg font-semibold";
const H3 = "mt-5 mb-1 font-semibold";
const DIM = "text-muted-foreground";
const REF = "cursor-pointer text-primary hover:underline";
const TABLE = "w-full border-collapse";
const CELL = "overflow-hidden border-t py-[3px] pr-2 text-left align-top font-normal";
const TH = cn(CELL, "w-2/5 max-w-[360px] truncate");
const TH_LINK = cn(TH, "group/link cursor-pointer hover:text-primary");
/** What the standard says of an attribute: its datatype and how often it may stand, a column each. */
const SPEC = cn(CELL, "w-[130px] max-w-[130px] truncate pr-3 text-xs text-muted-foreground last:pr-0");
const SPEC_END = cn(CELL, "w-20 pr-3 text-right text-xs whitespace-nowrap text-muted-foreground last:pr-0");
const MEMBER_DOC = cn(CELL, "w-3/5 max-w-0 truncate text-muted-foreground");
const mult = (m: string) => cn(CELL, "w-10 pr-3 text-xs whitespace-nowrap tabular-nums last:pr-0", m.startsWith("1") ? "text-foreground" : "text-muted-foreground");
const LIBRARY_TIP = "Projects made before workspaces existed are kept by the app. This takes a copy into the workspace.";
const IMPORT_TIP = "A .project.json file an export wrote";
/** What stands for "New project…" among the projects to choose from. */
const NEW = "+";

/** The head of the left pane in studio mode: which project is worked on, and what can be added to it. */
export function StudioSide(props: {
  state: StudioState | null;
  home: boolean;
  onSelect: (id: string) => void;
  onForm: (form: Form) => void;
  /** Offer what can be added to the project: a class, an enumeration, a profile. */
  onAdd: () => void;
  onStep: (back: boolean) => void;
  onHome: () => void;
}) {
  const p = props.state?.active ?? null;
  return (
    <div className="flex flex-col gap-1.5 border-b bg-muted px-2 py-1.5">
      {p ? (
        <>
          <div className="flex items-center gap-1.5">
            <Select value={p.id} onValueChange={(id) => (id === NEW ? props.onForm({ kind: "project", rename: false }) : props.onSelect(id))}>
              <Hint text="The project new definitions go to">
                <SelectTrigger size="sm" className="min-w-0 flex-1 bg-background font-semibold text-own">
                  <SelectValue />
                </SelectTrigger>
              </Hint>
              <SelectContent>
                {props.state!.projects.map((x) => (
                  <SelectItem key={x.id} value={x.id}>
                    {x.title}
                    {x.enabled ? "" : " (off)"}
                  </SelectItem>
                ))}
                <SelectSeparator />
                <SelectItem value={NEW}>New project…</SelectItem>
              </SelectContent>
            </Select>
            <Hint text="Take the last change to the project back">
              <Button variant="ghost" size="icon-sm" disabled={!props.state!.steps.can_undo} onClick={() => props.onStep(true)}>
                <Undo2 />
              </Button>
            </Hint>
            <Hint text="Redo">
              <Button variant="ghost" size="icon-sm" disabled={!props.state!.steps.can_redo} onClick={() => props.onStep(false)}>
                <Redo2 />
              </Button>
            </Hint>
          </div>
          <div className="flex items-center gap-1.5">
            <Hint text="The project as a whole: what it defines, what the loaded model still lacks, export">
              <Button variant="outline" size="xs" className={cn(props.home && "border-primary/45 bg-selected text-primary hover:bg-selected hover:text-primary dark:border-primary/45 dark:bg-selected dark:hover:bg-selected")} onClick={props.onHome}>
                Overview
              </Button>
            </Hint>
            <span className="flex-1" />
            <Hint text="Add a class or an enumeration to the project, or a profile: a kind of file of your own, beside EQ, SSH and the others of the standard">
              <Button variant="outline" size="xs" onClick={props.onAdd}>
                <Plus />
                Add
                <ChevronDown />
              </Button>
            </Hint>
          </div>
        </>
      ) : (
        <div className="flex items-center gap-1.5">
          <span className={cn(DIM, "flex-1")}>No project of your own yet. The standards can be read here as they are.</span>
          <Button variant="outline" size="xs" onClick={() => props.onForm({ kind: "project", rename: false })}>
            New project…
          </Button>
        </div>
      )}
    </div>
  );
}

/** Findings of the schema checks about the project, each leading to the objects in question. */
function Findings(props: { findings: Finding[]; onProblems: (subject: string) => void }) {
  return (
    <ul className="m-0 max-h-[180px] list-none overflow-auto rounded-md border bg-muted p-0">
      {props.findings.map((f, i) => (
        <li key={i} className="py-[3px] [overflow-wrap:anywhere]" title={f.title}>
          <Level level={f.level} />
          <b>{f.count.toLocaleString()}</b> × {f.title.toLowerCase()}: {f.subject}{" "}
          <a className={REF} onClick={() => props.onProblems(f.subject)}>
            Show in Data
          </a>
        </li>
      ))}
    </ul>
  );
}

/** The project as a whole. Shown in studio mode while no definition is open. */
export function StudioHome(props: {
  state: StudioState | null;
  effect: Effect | null;
  schema: string;
  /** Whether data is loaded: without it the studio shows a standard and the projects, and checks nothing. */
  hasModel: boolean;
  /** Add a project the app kept from before workspaces; left out when there is none. */
  onLibrary?: () => void;
  onForm: (form: Form) => void;
  /** Offer what is done to the project now and then: rename it, import another. */
  onMore: () => void;
  onDefine: (iri: string) => void;
  onInfer: (iris: string[]) => void;
  onEnable: (id: string, enabled: boolean) => void;
  onRemove: (id: string) => void;
  onExport: () => void;
  onImport: () => void;
  onProblems: (subject: string) => void;
  onDropProfile: (name: string) => void;
}) {
  const p = props.state?.active ?? null;
  const inProfile = (name: string) => (p?.classes.filter((c) => c.profile === name).length ?? 0) + (p?.attributes.filter((a) => a.profile === name).length ?? 0);
  const undefinedOnes = props.effect?.undefined ?? [];
  const misplaced = props.state?.misplaced ?? [];
  const one = misplaced.length === 1;
  /** Marks a definition made for another version of the standard than the loaded model's. */
  const elsewhere = (iri: string, what: string) =>
    misplaced.includes(iri) ? (
      <Pill variant="bad" className="mr-0 ml-2" title={`${what} is not part of ${props.schema}, so the loaded model does not get this definition. It is for models of the standard it was made for.`}>
        not for this model
      </Pill>
    ) : null;
  return (
    <article className={DETAIL}>
      <p className={cn(DIM, "mb-1 text-xs")}>Studio · read against {props.schema}</p>
      {p ? (
        <>
          <h2 className={H2}>{p.title}</h2>
          <p className="m-0 flex flex-wrap items-center gap-2">
            <ClassBadge own>your project</ClassBadge>
            <code className="cursor-copy font-mono text-[12px] whitespace-nowrap text-muted-foreground" title="New definitions get this namespace. Click to copy" onClick={() => void navigator.clipboard.writeText(p.namespace)}>
              {p.prefix}: {p.namespace}
            </code>
            <span className="flex-1" />
            <Hint text="Rename the project, or bring another one into the workspace">
              <Button variant="outline" size="sm" onClick={props.onMore}>
                More
                <ChevronDown />
              </Button>
            </Hint>
            <Hint text="Write the project as RDFS per profile, its constraints as SHACL, and the project file">
              <Button variant="outline" size="sm" onClick={props.onExport} disabled={p.classes.length + p.attributes.length + p.overrides.length === 0}>
                Export…
              </Button>
            </Hint>
          </p>
        </>
      ) : (
        <>
          <h2 className={H2}>Profiles of your own</h2>
          <p className="mt-3 mb-1 max-w-[78ch] leading-normal whitespace-pre-line">
            The list on the left is {props.hasModel ? "the schema the loaded model is read against" : `${props.schema}, with no data loaded`}. A project adds classes, enumerations, attributes and associations of your own to it, or makes a
            multiplicity of the standard stricter. {props.hasModel ? "The loaded model is checked against it as you go." : "Open files from the File menu to check a model against it as you go."} The project belongs to this workspace and
            is saved with it.
          </p>
          <p className="my-3">
            <Button onClick={() => props.onForm({ kind: "project", rename: false })}>New project…</Button>{" "}
            <Hint text={IMPORT_TIP}>
              <Button variant="outline" onClick={props.onImport}>
                Import a project…
              </Button>
            </Hint>{" "}
            {props.onLibrary ? (
              <Hint text={LIBRARY_TIP}>
                <Button variant="outline" onClick={props.onLibrary}>
                  Add an earlier project…
                </Button>
              </Hint>
            ) : null}
          </p>
        </>
      )}

      {p && misplaced.length > 0 ? (
        <p className="my-2.5 rounded-md border border-destructive px-2.5 py-2 text-destructive">
          {one ? "One definition was" : `${misplaced.length} definitions were`} made for another version of the standard and {one ? "does" : "do"} not reach the loaded model, which is read against {props.schema}.{" "}
          {one ? "It is" : "They are"} marked below. To have {one ? "it" : "them"} here, define {one ? "it" : "them"} on the classes of this version.
        </p>
      ) : null}

      {undefinedOnes.length > 0 ? (
        <>
          <h3 className={H3}>
            Used by the loaded model, defined nowhere<span className={DIM}> · {undefinedOnes.length}</span>
            {p ? (
              <Hint text="Define each of them from how the model uses it: datatype from the values, class from the name. Review the result afterwards.">
                <Button variant="outline" size="xs" className="ml-2 font-normal" onClick={() => props.onInfer([])}>
                  Define all
                </Button>
              </Hint>
            ) : null}
          </h3>
          <table className={TABLE}>
            <tbody>
              {undefinedOnes.slice(0, 200).map((u) => (
                <tr key={u.iri}>
                  <th className={TH}>{u.name}</th>
                  <td className={SPEC}>{u.kind}</td>
                  <td className={cn(CELL, DIM)}>
                    {u.uses.toLocaleString()} {u.kind === "class" ? (u.uses === 1 ? "object" : "objects") : u.uses === 1 ? "value" : "values"}
                  </td>
                  <td className={SPEC_END}>
                    <Button variant="outline" size="xs" className="ml-2 font-normal" onClick={() => props.onInfer([u.iri])}>
                      Define
                    </Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      ) : null}

      {p && (props.effect?.findings.length ?? 0) > 0 ? (
        <>
          <h3 className={H3}>What the project comes to on the loaded model</h3>
          <Findings findings={props.effect!.findings} onProblems={props.onProblems} />
        </>
      ) : null}
      {p && props.effect && props.effect.findings.length === 0 && props.effect.undefined.length === 0 && p.classes.length + p.attributes.length + p.overrides.length > 0 ? (
        <p className="my-3 text-primary">The loaded model has no findings about this project.</p>
      ) : null}

      {p ? (
        <>
          {p.profiles.length > 0 ? (
            <>
              <h3 className={H3}>
                Profiles<span className={DIM}> · {p.profiles.length}</span>
              </h3>
              <table className={TABLE}>
                <tbody>
                  {p.profiles.map((x) => {
                    const held = inProfile(x.name);
                    return (
                      <tr key={x.name}>
                        <th className={cn(TH_LINK, "w-[1%] whitespace-nowrap")} onClick={() => props.onForm({ kind: "profile", edit: x })} title="Edit the profile">
                          <Pill>{x.name}</Pill>
                          {held} {held === 1 ? "definition" : "definitions"}
                        </th>
                        <td className={cn(CELL, "pr-3 text-xs whitespace-nowrap text-muted-foreground")} title={`Files that name this address as their profile are ${x.name} files`}>
                          <code className="font-mono">{x.uri}</code>
                        </td>
                        <td className={cn(CELL, DIM)}>{x.keyword ? `or “${x.keyword}” in the file name` : ""}</td>
                        <td className={MEMBER_DOC}>{x.doc}</td>
                        <td className={SPEC_END}>
                          <Hint text={held > 0 ? "Move what is in it to another profile first" : "Take the profile out of the project"}>
                            {/* The span takes the pointer where the button, switched off, does not. */}
                            <span className="ml-2 inline-block">
                              <Button variant="outline" size="xs" className="font-normal" disabled={held > 0} onClick={() => props.onDropProfile(x.name)}>
                                Remove
                              </Button>
                            </span>
                          </Hint>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </>
          ) : null}
          {p.classes.length > 0 ? (
            <>
              <h3 className={H3}>
                Classes and enumerations<span className={DIM}> · {p.classes.length}</span>
              </h3>
              <table className={TABLE}>
                <tbody>
                  {p.classes.map((c) => (
                    <tr key={c.iri}>
                      <th className={TH_LINK} onClick={() => props.onDefine(c.iri)}>
                        {c.name}
                        {elsewhere(c.iri, `The class it inherits from, ${c.parent}`)}
                      </th>
                      <td className={SPEC}>
                        <Pill>{c.profile}</Pill>
                        {c.kind === "enumeration" ? `enumeration · ${c.values.length} values` : c.kind === "abstract" ? "abstract class" : "class"}
                      </td>
                      <td className={cn(CELL, DIM)}>{c.parent ? `inherits ${local(c.parent)}` : ""}</td>
                      <td className={MEMBER_DOC}>{c.doc}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          ) : null}
          {p.attributes.length > 0 ? (
            <>
              <h3 className={H3}>
                Attributes and associations<span className={DIM}> · {p.attributes.length}</span>
              </h3>
              <table className={TABLE}>
                <tbody>
                  {p.attributes.map((a) => (
                    <tr key={a.iri}>
                      <th className={TH_LINK} onClick={() => props.onDefine(a.iri)} title={`${a.iri}\non ${a.class}`}>
                        <span className={cn(DIM, "group-hover/link:text-inherit")}>{local(a.class)}.</span>
                        {a.name}
                        {elsewhere(a.iri, `Its class, ${a.class}`)}
                      </th>
                      <td className={SPEC}>
                        <Pill>{a.profile}</Pill>
                        {a.assoc ? "→ " : ""}
                        {local(a.datatype) || "any value"}
                      </td>
                      <td className={mult(a.mult)}>{a.mult}</td>
                      <td className={MEMBER_DOC}>{a.doc}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          ) : null}
          {p.overrides.length > 0 ? (
            <>
              <h3 className={H3}>
                Multiplicities made stricter<span className={DIM}> · {p.overrides.length}</span>
              </h3>
              <table className={TABLE}>
                <tbody>
                  {p.overrides.map((o) => (
                    <tr key={o.iri}>
                      <th className={TH_LINK} onClick={() => props.onDefine(o.iri)}>
                        {local(o.iri)}
                        {elsewhere(o.iri, `The attribute ${o.iri}`)}
                      </th>
                      <td className={mult(o.mult)}>{o.mult}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          ) : null}
          {p.classes.length + p.attributes.length + p.overrides.length + p.profiles.length === 0 ? (
            <p className={cn(DIM, "my-3")}>Nothing defined yet. Add a class or an enumeration from the left, or open a class of the standard and add an attribute to it. Right-click an attribute or a class in Data to get here.</p>
          ) : null}
        </>
      ) : null}

      {(props.state?.projects.length ?? 0) > 0 ? (
        <>
          <h3 className={H3}>Projects</h3>
          <p className={cn(DIM, "my-3")}>Every ticked project is part of the schema this workspace reads its data against. Projects belong to the workspace and are saved with it.</p>
          {props.state!.projects.map((x) => (
            <div key={x.id} className="flex items-center gap-2.5 border-t py-1.5">
              <Checkbox className="flex-none" checked={x.enabled} onCheckedChange={(on) => props.onEnable(x.id, on === true)} />
              <div className="min-w-0 flex-1">
                <b className={cn(!x.enabled && "font-normal")}>{x.title}</b>
                {x.id === p?.id ? (
                  <Pill variant="used" className="ml-2">
                    being edited
                  </Pill>
                ) : null}
                <div className={cn(DIM, "truncate text-xs")}>
                  {x.definitions} {x.definitions === 1 ? "definition" : "definitions"}
                </div>
              </div>
              <div className="flex flex-none items-center gap-1.5">
                <Button variant="outline" size="sm" onClick={() => props.onRemove(x.id)}>
                  Remove…
                </Button>
              </div>
            </div>
          ))}
        </>
      ) : null}
    </article>
  );
}

/** Beside a definition: what the project comes to on the loaded model, and what an export writes for it. */
export function StudioPanel(props: {
  iri: string;
  def: Def | null;
  state: StudioState | null;
  effect: Effect | null;
  /** RDFS and SHACL of the definition on show, when it is the project's. */
  preview: [string, string] | null;
  hasModel: boolean;
  onProblems: (subject: string) => void;
  onHome: () => void;
}) {
  const effect = props.effect;
  /** The definition on show and, for a class, its members. */
  const here = new Set([props.iri, ...(props.def?.members.map((m) => m.iri) ?? [])]);
  const mine = (effect?.findings ?? []).filter((f) => here.has(f.iri));
  const others = (effect?.findings ?? []).length - mine.length;
  const unknown = effect?.undefined.length ?? 0;
  const project = props.state?.active ?? null;
  const h3 = "mb-1.5 font-semibold not-first:mt-4";
  const [written, setWritten] = useState(false);
  // Without a project of one's own, or without data, there is nothing to say beside the definition.
  const checks = !!project && props.hasModel;
  if (!checks && !props.preview) return null;
  const code = "mt-0.5 mb-2 cursor-auto overflow-auto rounded-md border bg-background px-2.5 py-2 font-mono text-xs leading-normal [overflow-wrap:anywhere] whitespace-pre-wrap select-text";
  return (
    <aside className="w-[300px] flex-none self-stretch border-l bg-muted px-3.5 py-3">
      {checks ? <h3 className={h3}>Effect on the loaded model</h3> : null}
      {!checks ? null : effect ? (
        <>
          {mine.length > 0 ? (
            <Findings findings={mine} onProblems={props.onProblems} />
          ) : (
            <p className="my-3 text-primary">No findings about what the project defines here.</p>
          )}
          {others > 0 || unknown > 0 ? (
            <p className={cn(DIM, "my-3 text-xs")}>
              {others > 0 ? `${others} more ${others === 1 ? "kind of finding" : "kinds of findings"} elsewhere in the project. ` : null}
              {unknown > 0 ? `The model uses ${unknown} ${unknown === 1 ? "class or attribute" : "classes and attributes"} no schema defines. ` : null}
              <a className={REF} onClick={props.onHome}>
                Overview
              </a>
            </p>
          ) : null}
          <p className={cn(DIM, "my-3 text-xs")}>Checked again after every change, in {(effect.micros / 1000).toFixed(0)} ms.</p>
        </>
      ) : (
        <p className={cn(DIM, "my-3")}>Checking the model…</p>
      )}
      {props.preview ? (
        <>
          <h3 className={cn(h3, "flex cursor-pointer items-center gap-0.5 select-none")} onClick={() => setWritten(!written)}>
            <Twisty open={written} />
            What an export writes
          </h3>
          {written && props.preview[0] ? (
            <>
              <div className={cn(DIM, "text-xs")}>RDFS</div>
              <pre className={code}>{props.preview[0]}</pre>
            </>
          ) : null}
          {written && props.preview[1] ? (
            <>
              <div className={cn(DIM, "text-xs")}>SHACL</div>
              <pre className={code}>{props.preview[1]}</pre>
            </>
          ) : null}
        </>
      ) : null}
    </aside>
  );
}

/** How a choice is written into a field: its name, with its namespace where another choice has the same name. */
const apart = (choices: Choice[], c: Choice) => (choices.some((o) => o.name === c.name && o.iri !== c.iri) ? `${c.name} (${c.iri.slice(0, c.iri.lastIndexOf("#") + 1)})` : c.name);
/** The same for an IRI the project holds: one of the project's by its prefix, one of the choices as the field writes it. */
const written = (choices: Choice[], p: Project | null, iri: string) => {
  const c = choices.find((x) => x.iri === iri);
  return c ? apart(choices, c) : ownName(p, iri);
};

/** Find what was typed among the choices: by name, with or without a prefix, or by IRI. */
const resolve = (choices: Choice[], project: Project | null, text: string): string | null => {
  const t = text.trim();
  if (!t) return "";
  if (t.includes("://")) return t;
  // A name two standards share is told apart by its namespace: "IdentifiedObject (http://…#)".
  const told = choices.find((c) => apart(choices, c) === t);
  if (told) return told.iri;
  const name = t.includes(":") ? t.slice(t.indexOf(":") + 1) : t;
  const own = project?.classes.find((c) => c.name === name);
  if (own && (t.includes(":") || !choices.some((c) => c.name === name))) return own.iri;
  return choices.find((c) => c.name === name)?.iri ?? own?.iri ?? null;
};

type FormProps = {
  form: Form;
  project: Project | null;
  choices: Choices;
  /** The namespace of the standard in use, to propose one beside it. */
  onClose: () => void;
  /** Runs the change; rejects with what is wrong. */
  onSubmit: (command: string, args: Record<string, unknown>) => Promise<void>;
};

/** Hand a form's change over and close the form, or say what is wrong with it. */
function useSubmit(props: FormProps) {
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = async (command: string, args: Record<string, unknown>) => {
    setBusy(true);
    setError("");
    try {
      await props.onSubmit(command, args);
      props.onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return { error, setError, busy, submit };
}

const FIELD = "font-normal";

function Profiles(props: { profiles: string[]; value: string; onChange: (v: string) => void }) {
  return (
    <Select value={props.value} onValueChange={props.onChange}>
      <Hint text="The profile whose files carry it. A required attribute is only due in files of that profile.">
        <SelectTrigger className="w-full">
          <SelectValue />
        </SelectTrigger>
      </Hint>
      <SelectContent>
        {props.profiles.map((x) => (
          <SelectItem key={x} value={x}>
            {x}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/** The classes a field proposes: the standard's, and those of the project by their prefixed name. */
function ClassChoices(props: { choices: Choices; project: Project | null }) {
  return (
    <datalist id="studio-classes">
      {props.choices.classes.map((x) => (
        <option key={x.iri} value={apart(props.choices.classes, x)}>
          {x.kind}
        </option>
      ))}
      {(props.project?.classes ?? [])
        .filter((x) => x.kind !== "enumeration")
        .map((x) => (
          <option key={x.iri} value={`${props.project!.prefix}:${x.name}`}>
            your project
          </option>
        ))}
    </datalist>
  );
}

function ProjectForm(props: FormProps & { form: Extract<Form, { kind: "project" }> }) {
  const { error, busy, submit } = useSubmit(props);
  const p = props.form.rename ? props.project : null;
  const [title, setTitle] = useState(p?.title ?? "");
  const [namespace, setNamespace] = useState(p?.namespace ?? "http://example.org/cim/ext#");
  const [prefix, setPrefix] = useState(p?.prefix ?? "ext");
  const go = () => (p ? submit("studio_apply", { op: { op: "rename", title, namespace, prefix } }) : submit("studio_create", { title, namespace, prefix }));
  return (
    <Dialog
      title={p ? "Rename the project" : "New project"}
      size="form"
      onClose={props.onClose}
      dismiss="Cancel"
      note={p ? "What is already defined keeps the address it has." : "The project belongs to this workspace and is saved with it."}
      primary={
        <Button disabled={busy || !title.trim()} onClick={go}>
          {p ? "Rename" : "Create"}
        </Button>
      }
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogForm>
        <Label className={FIELD} htmlFor="studio-title">
          Name
        </Label>
        <Input id="studio-title" value={title} placeholder="TSO extension" autoFocus onChange={(e) => setTitle(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && title.trim() && go()} />
        <Label className={FIELD} htmlFor="studio-namespace">
          Namespace
        </Label>
        <Hint text="Where new classes and attributes live. An address of your own, ending in #.">
          <Input id="studio-namespace" value={namespace} spellCheck={false} onChange={(e) => setNamespace(e.currentTarget.value)} />
        </Hint>
        <Label className={FIELD} htmlFor="studio-prefix">
          Prefix
        </Label>
        <Hint text="The short form of the namespace in files: ext:Class.attribute">
          <Input id="studio-prefix" value={prefix} spellCheck={false} onChange={(e) => setPrefix(e.currentTarget.value)} />
        </Hint>
      </DialogForm>
    </Dialog>
  );
}

function ProfileForm(props: FormProps & { form: Extract<Form, { kind: "profile" }> }) {
  const { error, busy, submit } = useSubmit(props);
  const x = props.form.edit;
  const [name, setName] = useState(x?.name ?? "");
  const [uri, setUri] = useState(x?.uri ?? "");
  const [keyword, setKeyword] = useState(x?.keyword ?? "");
  const [doc, setDoc] = useState(x?.doc ?? "");
  const ready = name.trim() !== "" && uri.trim() !== "";
  const go = () => submit("studio_apply", { op: { op: "put_profile", profile: { name: name.trim().toUpperCase(), uri, keyword, doc }, was: x?.name ?? null } });
  return (
    <Dialog
      title={x ? `Edit the profile ${x.name}` : "New profile"}
      size="form"
      onClose={props.onClose}
      dismiss="Cancel"
      note="A profile is a kind of file. What you define in it is expected in its files only."
      primary={
        <Button disabled={busy || !ready} onClick={go}>
          {x ? "Save" : "Add"}
        </Button>
      }
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogForm>
        <Label className={FIELD} htmlFor="studio-name">
          Short name
        </Label>
        <Hint text="As EQ and SSH are for the standard's: two to eight capital letters and digits">
          <Input id="studio-name" value={name} placeholder="AS" spellCheck={false} maxLength={8} autoFocus onChange={(e) => setName(e.currentTarget.value)} />
        </Hint>
        <Label className={FIELD} htmlFor="studio-uri">
          Profile address
        </Label>
        <Hint text="What files of this profile name in their header, as md:Model.profile. That is how they are recognised.">
          <Input id="studio-uri" value={uri} placeholder="http://example.org/cim/Asset/1.0" spellCheck={false} onChange={(e) => setUri(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && ready && go()} />
        </Hint>
        <Label className={FIELD} htmlFor="studio-keyword">
          File name word
        </Label>
        <Hint text="For files without a header: a word in the file name that tells the profile, as _EQ_ does for the standard's">
          <Input id="studio-keyword" value={keyword} placeholder="optional, e.g. asset" spellCheck={false} onChange={(e) => setKeyword(e.currentTarget.value)} />
        </Hint>
        <Label className={FIELD} htmlFor="studio-doc">
          Description
        </Label>
        <Textarea id="studio-doc" className="resize-y" rows={2} value={doc} onChange={(e) => setDoc(e.currentTarget.value)} />
      </DialogForm>
    </Dialog>
  );
}

function ClassForm(props: FormProps & { form: Extract<Form, { kind: "class" }> }) {
  const { error, setError, busy, submit } = useSubmit(props);
  const f = props.form;
  const c = f.edit;
  const [name, setName] = useState(c?.name ?? "");
  const [kind, setKind] = useState<string>(c?.kind ?? (f.enumeration ? "enumeration" : "class"));
  const [parent, setParent] = useState(c ? (c.parent ? written(props.choices.classes, props.project, c.parent) : "") : (f.parent ?? ""));
  const [pkg, setPkg] = useState(c?.package ?? props.project?.title ?? "");
  const [profile, setProfile] = useState(c?.profile ?? "EQ");
  const [doc, setDoc] = useState(c?.doc ?? "");
  const [values, setValues] = useState(() => (c?.values ?? []).map((v) => (v.doc ? `${v.name}: ${v.doc}` : v.name)).join("\n"));
  const isEnum = kind === "enumeration";
  const go = () => {
    const parentIri = isEnum ? "" : resolve(props.choices.classes, props.project, parent);
    if (parentIri === null) return setError(`There is no class ${parent} to inherit from.`);
    const list: PValue[] = values
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean)
      .map((line) => {
        const at = line.indexOf(":");
        return at < 0 ? { name: line, doc: "" } : { name: line.slice(0, at).trim(), doc: line.slice(at + 1).trim() };
      });
    // A new name gives a new address; the project moves what pointed at the old one.
    const iri = c && c.name === name.trim() ? c.iri : "";
    submit("studio_apply", { op: { op: "put_class", class: { iri, name, doc, kind, parent: parentIri, package: pkg, profile, values: isEnum ? list : [] }, was: c?.iri ?? null } });
  };
  return (
    <Dialog
      title={c ? `Edit ${c.name}` : isEnum ? "New enumeration" : "New class"}
      size="form"
      onClose={props.onClose}
      dismiss="Cancel"
      note={`${props.project?.prefix}:${name || "Name"} in ${props.project?.title}`}
      primary={
        <Button disabled={busy || !name.trim()} onClick={go}>
          {c ? "Apply" : "Add"}
        </Button>
      }
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogForm>
        <Label className={FIELD} htmlFor="studio-name">
          Name
        </Label>
        <Input id="studio-name" value={name} spellCheck={false} placeholder={isEnum ? "CoolingKind" : "Gadget"} autoFocus onChange={(e) => setName(e.currentTarget.value)} />
        <Label className={FIELD}>Kind</Label>
        <Select value={kind} onValueChange={setKind}>
          <SelectTrigger className="w-full">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="class">class: objects can be of it</SelectItem>
            <SelectItem value="abstract">abstract class: only inherited from</SelectItem>
            <SelectItem value="enumeration">enumeration: a fixed list of values</SelectItem>
          </SelectContent>
        </Select>
        {isEnum ? (
          <>
            <Label className={FIELD} htmlFor="studio-values">
              Values
            </Label>
            <Hint text="One value per line; a description may follow a colon.">
              <Textarea id="studio-values" className="resize-y" rows={6} spellCheck={false} value={values} placeholder={"ONAN\nONAF: forced air"} onChange={(e) => setValues(e.currentTarget.value)} />
            </Hint>
          </>
        ) : (
          <>
            <Label className={FIELD} htmlFor="studio-parent">
              Inherits from
            </Label>
            <Hint text="A class of the standard or of the project, whose attributes come along. Leave it empty for a class that inherits from nothing.">
              <Input id="studio-parent" value={parent} spellCheck={false} list="studio-classes" placeholder="none" onChange={(e) => setParent(e.currentTarget.value)} />
            </Hint>
          </>
        )}
        <Label className={FIELD}>Profile</Label>
        <Profiles profiles={props.choices.profiles} value={profile} onChange={setProfile} />
        <Label className={FIELD} htmlFor="studio-package">
          Package
        </Label>
        <Hint text="The group the class is listed under">
          <Input id="studio-package" value={pkg} onChange={(e) => setPkg(e.currentTarget.value)} />
        </Hint>
        <Label className={FIELD} htmlFor="studio-doc">
          Description
        </Label>
        <Textarea id="studio-doc" className="resize-y" rows={3} value={doc} onChange={(e) => setDoc(e.currentTarget.value)} />
      </DialogForm>
      <ClassChoices choices={props.choices} project={props.project} />
    </Dialog>
  );
}

function AttrForm(props: FormProps & { form: Extract<Form, { kind: "attr" }> }) {
  const { error, setError, busy, submit } = useSubmit(props);
  const f = props.form;
  const a = f.edit;
  const [name, setName] = useState(a?.name ?? "");
  const [assoc, setAssoc] = useState(a?.assoc ?? f.assoc);
  const [type, setType] = useState(a ? written(a.assoc ? props.choices.classes : props.choices.types, props.project, a.datatype) : f.assoc ? "" : "String");
  const [mult, setMult] = useState(a?.mult ?? "0..1");
  const [profile, setProfile] = useState(a?.profile ?? "EQ");
  const [doc, setDoc] = useState(a?.doc ?? "");
  const go = () => {
    const datatype = resolve(assoc ? props.choices.classes : props.choices.types, props.project, type);
    if (datatype === null || (assoc && !datatype)) return setError(assoc ? `There is no class ${type || "given"} to point to.` : `There is no datatype or enumeration ${type}.`);
    const iri = a && a.name === name.trim() ? a.iri : "";
    submit("studio_apply", { op: { op: "put_attr", attr: { iri, class: a?.class ?? f.owner.iri, name, doc, datatype, assoc, mult, profile }, was: a?.iri ?? null } });
  };
  return (
    <Dialog
      title={a ? `Edit ${f.owner.name}.${a.name}` : `New ${assoc ? "association" : "attribute"} of ${f.owner.name}`}
      size="form"
      onClose={props.onClose}
      dismiss="Cancel"
      note={`${props.project?.prefix}:${f.owner.name}.${name || "name"} in ${props.project?.title}`}
      primary={
        <Button disabled={busy || !name.trim()} onClick={go}>
          {a ? "Apply" : "Add"}
        </Button>
      }
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogForm>
        <Label className={FIELD} htmlFor="studio-name">
          Name
        </Label>
        <Input id="studio-name" value={name} spellCheck={false} placeholder={assoc ? "Substation" : "assetOwner"} autoFocus onChange={(e) => setName(e.currentTarget.value)} />
        <Label className={FIELD}>Kind</Label>
        <Segmented
          className="justify-self-start"
          value={assoc ? "assoc" : "attr"}
          options={[
            { value: "attr", label: "Attribute" },
            { value: "assoc", label: "Association" },
          ]}
          onChange={(v) => (setAssoc(v === "assoc"), setType(v === "assoc" ? "" : "String"))}
        />
        <Label className={FIELD} htmlFor="studio-type">
          {assoc ? "Points to" : "Datatype"}
        </Label>
        <Hint text={assoc ? "The class the reference must point to" : "A primitive (String, Float, Boolean ...), a datatype with a unit (Voltage) or an enumeration"}>
          <Input id="studio-type" value={type} spellCheck={false} list={assoc ? "studio-classes" : "studio-types"} placeholder={assoc ? "a class" : "any value"} onChange={(e) => setType(e.currentTarget.value)} />
        </Hint>
        <Label className={FIELD}>Multiplicity</Label>
        <Select value={mult} onValueChange={setMult}>
          <SelectTrigger className="w-full">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="0..1">0..1 optional, at most one</SelectItem>
            <SelectItem value="1..1">1..1 required, exactly one</SelectItem>
            <SelectItem value="0..n">0..n optional, any number</SelectItem>
            <SelectItem value="1..n">1..n required, one or more</SelectItem>
          </SelectContent>
        </Select>
        <Label className={FIELD}>Profile</Label>
        <Profiles profiles={props.choices.profiles} value={profile} onChange={setProfile} />
        <Label className={FIELD} htmlFor="studio-doc">
          Description
        </Label>
        <Textarea id="studio-doc" className="resize-y" rows={3} value={doc} onChange={(e) => setDoc(e.currentTarget.value)} />
      </DialogForm>
      <datalist id="studio-types">
        {props.choices.types.map((x) => (
          <option key={x.iri} value={x.name}>
            {x.unit ? `${x.kind}, ${x.unit}` : x.kind}
          </option>
        ))}
        {(props.project?.classes ?? [])
          .filter((x) => x.kind === "enumeration")
          .map((x) => (
            <option key={x.iri} value={`${props.project!.prefix}:${x.name}`}>
              your enumeration
            </option>
          ))}
      </datalist>
      <ClassChoices choices={props.choices} project={props.project} />
    </Dialog>
  );
}

/** The forms of the studio: a project, a class or enumeration, an attribute or association. */
export function StudioForm(props: FormProps) {
  const f = props.form;
  if (f.kind === "project") return <ProjectForm {...props} form={f} />;
  if (f.kind === "profile") return <ProfileForm {...props} form={f} />;
  if (f.kind === "class") return <ClassForm {...props} form={f} />;
  return <AttrForm {...props} form={f} />;
}
