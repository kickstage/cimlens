import { Fragment, useCallback, type MouseEvent as ReactMouseEvent } from "react";
import { RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { ClassBadge, Pill } from "@/components/bits";
import { Hint } from "@/components/hint";
import { cn } from "@/lib/utils";
import Markup, { plain } from "./Markup";
import Lineage from "./Lineage";
import { isOwn, MULTIPLICITIES, type Project } from "./Studio";

export type DefRef = { iri: string; name: string; doc: string; abstract: boolean; count: number; subs: number };
/** A class an association of a class in the line of inheritance leads to. */
export type Related = { class: DefRef; at: string; iri: string; role: string; mult: string; back: string; out: boolean };
export type Member = {
  iri: string;
  name: string;
  owner: string;
  dtype: string;
  unit: string;
  mult: string;
  assoc: boolean;
  profiles: string[];
  doc: string;
  /** Objects of the class on show that set it. */
  set: number;
};
/** What the studio lets one do to a definition; absent where definitions are only read. */
export type StudioHooks = {
  project: Project | null;
  onAdd: (owner: { iri: string; name: string }, assoc: boolean) => void;
  onEdit: (iri: string) => void;
  onDrop: (iri: string) => void;
  /** Set a multiplicity; `null` gives an attribute of the standard back to the standard. */
  onMult: (iri: string, mult: string | null) => void;
  /** Define something the loaded model uses from how the model uses it. */
  onInfer: (iri: string) => void;
  /** A new class inheriting from the one named. */
  onSubclass: (parent: string) => void;
};
export type Def = {
  kind: "class" | "attribute" | "association" | "value";
  iri: string;
  name: string;
  doc: string;
  version: string;
  profiles: string[];
  package: string;
  stereotypes: string[];
  class_kind: string;
  parents: DefRef[];
  subclasses: DefRef[];
  related: Related[];
  members: Member[];
  values: DefRef[];
  unit: string;
  primitive: string;
  instances: number;
  /** Objects of this class or one of its subclasses. */
  population: number;
  domain: DefRef | null;
  dtype: DefRef | null;
  range: DefRef | null;
  mult: string;
  inverse: string;
  fixed: string;
  used: boolean;
};

const MULT: Record<string, string> = {
  "1..1": "required, exactly one",
  "0..1": "optional, at most one",
  "0..n": "optional, any number",
  "1..n": "required, one or more",
};

const DETAIL = "cursor-auto px-[18px] pt-3.5 pb-8 select-text";
const H2 = "mb-1 text-lg font-semibold";
const H3 = "mt-5 mb-1 font-semibold";
const META = "m-0 flex flex-wrap items-center gap-2";
const MRID = "cursor-copy font-mono text-[12px] whitespace-nowrap text-muted-foreground";
const DOC =
  "mt-3 mb-1 max-w-[78ch] leading-normal whitespace-pre-line [&_ol]:my-1 [&_ol]:list-decimal [&_ol]:pl-5 [&_ol]:whitespace-normal [&_p]:mb-1.5 [&_sub]:leading-none [&_sup]:leading-none [&_ul]:my-1 [&_ul]:list-disc [&_ul]:pl-5 [&_ul]:whitespace-normal";
/** A cell of the tables of a definition; the heading cell of a row beside it. */
// No cell paints outside its column: what does not fit is cut, and says itself in full on hover.
const CELL = "overflow-hidden border-t py-[3px] pr-2 text-left align-top font-normal";
/** A multiplicity that differs by profile ("1..1 in EQ, SV · 0..1 in SSH") in short: "1..1 / 0..1". */
const shortMult = (mult: string) => [...new Set(mult.split(" · ").map((part) => part.split(" in ")[0]))].join(" / ");
const TH = cn(CELL, "truncate");
/** The members of a class come in a table per class they are inherited from: the same columns in each. */
const MEMBERS = "w-full table-fixed border-collapse";
const MEMBER_DOC = cn(CELL, "truncate text-muted-foreground");
const FACT_TH = cn(TH, "w-[150px] text-muted-foreground");
const FACT_TD = cn(CELL, "pr-6");

/** A class, attribute, association or enumeration value as the standard defines it. */
export default function Definition(props: {
  iri: string;
  def: Def | null;
  version: string;
  onDefine: (iri: string) => void;
  onListClass: (name: string) => void;
  onMenu: (e: ReactMouseEvent | MouseEvent, items: { label: string; run: () => void }[]) => void;
  studio?: StudioHooks;
  /** What a profile is, for hovering its short name. */
  profileTip?: (name: string) => string;
}) {
  const hooks = props.studio;
  const project = hooks?.project ?? null;
  // Stays the same while the project does, so that the diagram is not laid out again on every drawing.
  const own = useCallback((iri: string) => isOwn(project, iri), [project]);
  const stricter = (iri: string) => !!project?.overrides.some((o) => o.iri === iri);
  /** The multiplicity as a choice, where the project may set it. */
  const multOf = (iri: string, mult: string) =>
    !project ? (
      <span title={shortMult(mult) !== mult ? mult : undefined}>{shortMult(mult)}</span>
    ) : (
      <>
        <span className="inline-block max-w-full align-top">
          <NativeSelect
            className="h-[18px] rounded border-transparent focus-visible:ring-2 focus-visible:ring-inset bg-transparent pr-5 pl-0.5 text-[length:inherit] shadow-none hover:border-border hover:bg-background focus:border-border focus:bg-background dark:bg-transparent dark:hover:bg-background"
            value={mult}
            title={`${shortMult(mult) !== mult ? `${mult}\n` : ""}${own(iri) ? "The multiplicity your project gives it" : "Make the standard's multiplicity stricter in your project"}`}
            onClick={(e) => e.stopPropagation()}
            onChange={(e) => hooks!.onMult(iri, e.currentTarget.value)}
          >
            {!MULTIPLICITIES.includes(mult) ? <NativeSelectOption value={mult}>{shortMult(mult) || "not stated"}</NativeSelectOption> : null}
            {MULTIPLICITIES.map((m) => (
              <NativeSelectOption key={m} value={m}>
                {m}
              </NativeSelectOption>
            ))}
          </NativeSelect>
        </span>
        {stricter(iri) ? (
          <Hint text="Give the multiplicity back to the standard">
            <Button
              variant="ghost"
              size="icon-xs"
              className="float-right -my-px ml-2 text-muted-foreground opacity-35 group-hover/row:opacity-100 hover:text-primary focus-visible:opacity-100"
              onClick={(e) => (e.stopPropagation(), hooks!.onMult(iri, null))}
            >
              <RotateCcw />
            </Button>
          </Hint>
        ) : null}
      </>
    );
  const link = (to: DefRef) => (
    <a className="cursor-pointer text-primary hover:underline" onClick={() => props.onDefine(to.iri)}>
      {to.name}
    </a>
  );
  /** A class others can inherit from: not an enumeration or a datatype. */
  const extensible = (d: Def) => d.class_kind === "class" || d.class_kind === "abstract class";
  const copy = (text: string) => navigator.clipboard.writeText(text);
  /** Members grouped by the class that declares them, own class first. */
  const groups = (d: Def) => {
    const out: { owner: string; members: Member[] }[] = [];
    for (const m of d.members) {
      const last = out[out.length - 1];
      if (last && last.owner === m.owner) last.members.push(m);
      else out.push({ owner: m.owner, members: [m] });
    }
    return out;
  };

  /** A definition of the project that the schema in use has no place for: it is the project's, though the schema does not know it. */
  const stray = () => {
    const p = project;
    if (!p || !hooks) return null;
    const short = (iri: string) => iri.split("#").pop() ?? iri;
    const a = p.attributes.find((x) => x.iri === props.iri);
    if (a) return { what: `${a.assoc ? "association to" : "attribute of type"} ${short(a.datatype) || "any value"} · ${a.mult}`, needs: `its class ${a.class}`, drop: () => hooks.onDrop(a.iri) };
    const c = p.classes.find((x) => x.iri === props.iri);
    if (c) return { what: c.kind === "enumeration" ? "enumeration" : "class", needs: `the class it inherits from, ${c.parent}`, drop: () => hooks.onDrop(c.iri) };
    const o = p.overrides.find((x) => x.iri === props.iri);
    if (o) return { what: `multiplicity made ${o.mult}`, needs: "the attribute", drop: () => hooks.onMult(o.iri, null) };
    return null;
  };

  const d = props.def;
  if (!d) {
    const x = stray();
    return (
      <article className={DETAIL}>
        <h2 className={H2}>{props.iri.split("#").pop()}</h2>
        {x ? (
          <>
            <p className={META}>
              <ClassBadge own>{project!.title}</ClassBadge>
              <Pill variant="bad">not for this model</Pill>
              <span className="text-muted-foreground">{x.what}</span>
            </p>
            <p className="my-3 text-destructive">
              Your project defines it, but for another version of the standard: {x.needs} is not part of {props.version}, so the loaded model does not get it. It stays in the project for models of that version.
            </p>
            <p className="my-3">
              <Hint text="Take it out of the project. Undo brings it back.">
                <Button variant="outline" onClick={x.drop}>
                  Remove from {project!.title}…
                </Button>
              </Hint>
            </p>
          </>
        ) : (
          <>
            <p className="my-3 text-destructive">Not defined in {props.version}: a vendor or project extension, or a misspelled name.</p>
            {project ? (
              <p className="my-3">
                <Hint text="Define it in your project from how the loaded model uses it: the datatype from the values, the class from the name">
                  <Button variant="outline" onClick={() => hooks!.onInfer(props.iri)}>
                    Define from the loaded model
                  </Button>
                </Hint>
              </p>
            ) : null}
          </>
        )}
        <p className="my-3">
          <code className={MRID} title="Click to copy" onClick={() => copy(props.iri)}>
            {props.iri}
          </code>
        </p>
      </article>
    );
  }

  const isClass = d.kind === "class";
  return (
    <article className={DETAIL}>
      <p className="mb-1 text-xs text-muted-foreground">
        {d.version}
        {d.package ? ` · ${d.package}` : null}
        {d.domain && !isClass ? (
          <>
            {" · "}
            {link(d.domain)}
          </>
        ) : null}
      </p>
      <h2 className={H2}>{d.name}</h2>
      <p className={META}>
        <ClassBadge className="border border-primary bg-transparent font-normal">{isClass ? d.class_kind : d.kind === "value" ? "enumeration value" : d.kind}</ClassBadge>
        {d.profiles.map((p) => (
          <Pill key={p} title={props.profileTip?.(p)}>
            {p}
          </Pill>
        ))}
        {d.stereotypes.map((s) => (
          <span key={s} className="text-muted-foreground">
            «{s}»
          </span>
        ))}
        {own(d.iri) ? (
          <ClassBadge own title={`Defined in your project ${project!.title}`}>
            your project
          </ClassBadge>
        ) : null}
        {stricter(d.iri) ? (
          <ClassBadge own title={`Your project ${project!.title} sets its multiplicity`}>
            stricter in your project
          </ClassBadge>
        ) : null}
        <code className={MRID} title="Click to copy" onClick={() => copy(d.iri)} onContextMenu={(e) => props.onMenu(e, [{ label: "Copy IRI", run: () => copy(d.iri) }])}>
          {d.iri}
        </code>
        <span className="flex-1" />
        {own(d.iri) ? (
          <>
            <Button variant="outline" size="sm" onClick={() => hooks!.onEdit(d.iri)}>
              Edit…
            </Button>
            <Hint text="Take it out of the project">
              <Button variant="outline" size="sm" onClick={() => hooks!.onDrop(d.iri)}>
                Remove
              </Button>
            </Hint>
          </>
        ) : null}
        {project && isClass && extensible(d) ? (
          <>
            <Hint text={`Add an attribute of your own to ${d.name}`}>
              <Button variant="outline" size="sm" onClick={() => hooks!.onAdd({ iri: d.iri, name: d.name }, false)}>
                + Attribute
              </Button>
            </Hint>
            <Hint text={`Add a reference from ${d.name} to another class`}>
              <Button variant="outline" size="sm" onClick={() => hooks!.onAdd({ iri: d.iri, name: d.name }, true)}>
                + Association
              </Button>
            </Hint>
          </>
        ) : null}
        {isClass && d.instances > 0 ? (
          <Hint text="List the objects of this class in the loaded model">
            <Button variant="outline" size="sm" onClick={() => props.onListClass(d.name)}>
              Show {d.instances.toLocaleString()} objects
            </Button>
          </Hint>
        ) : null}
      </p>
      <Markup className={DOC} text={d.doc || "The standard gives no description."} />

      {d.kind === "attribute" || d.kind === "association" ? (
        <table className="mt-2.5 w-auto border-collapse">
          <tbody>
            <tr>
              <th className={FACT_TH}>Defined on</th>
              <td className={FACT_TD}>{link(d.domain!)}</td>
            </tr>
            {d.dtype ? (
              <tr>
                <th className={FACT_TH}>Type</th>
                <td className={FACT_TD}>
                  {link(d.dtype)}
                  {d.primitive ? <span className="text-muted-foreground"> ({d.primitive})</span> : null}
                </td>
              </tr>
            ) : null}
            {d.unit ? (
              <tr>
                <th className={FACT_TH}>Unit</th>
                <td className={FACT_TD}>{d.unit}</td>
              </tr>
            ) : null}
            {d.range ? (
              <tr>
                <th className={FACT_TH}>Points to</th>
                <td className={FACT_TD}>{link(d.range)}</td>
              </tr>
            ) : null}
            {d.mult ? (
              <tr className="group/row">
                <th className={FACT_TH}>Multiplicity</th>
                <td className={FACT_TD}>
                  {multOf(d.iri, d.mult)}
                  <span className="text-muted-foreground"> {MULT[d.mult] ?? ""}</span>
                </td>
              </tr>
            ) : null}
            {d.kind === "association" ? (
              <tr>
                <th className={FACT_TH}>Written to files</th>
                <td className={FACT_TD}>{d.used ? "yes, on this side" : "no, the other side carries the reference"}</td>
              </tr>
            ) : null}
            {d.inverse ? (
              <tr>
                <th className={FACT_TH}>Inverse</th>
                <td className={FACT_TD}>{d.inverse}</td>
              </tr>
            ) : null}
            {d.fixed ? (
              <tr>
                <th className={FACT_TH}>Fixed value</th>
                <td className={FACT_TD}>{d.fixed}</td>
              </tr>
            ) : null}
          </tbody>
        </table>
      ) : null}

      {isClass ? (
        <>
          {d.unit || d.primitive ? (
            <table className="mt-2.5 w-auto border-collapse">
              <tbody>
                {d.primitive ? (
                  <tr>
                    <th className={FACT_TH}>Value type</th>
                    <td className={FACT_TD}>{d.primitive}</td>
                  </tr>
                ) : null}
                {d.unit ? (
                  <tr>
                    <th className={FACT_TH}>Unit</th>
                    <td className={FACT_TD}>{d.unit}</td>
                  </tr>
                ) : null}
              </tbody>
            </table>
          ) : null}
          {d.parents.length + d.subclasses.length + d.related.length > 0 || (project && extensible(d)) ? (
            <>
              <h3 className={H3}>
                Inheritance
                {d.subclasses.length > 0 ? (
                  <span className="text-muted-foreground">
                    {" "}
                    · {d.subclasses.length} {d.subclasses.length === 1 ? "subclass" : "subclasses"}
                  </span>
                ) : null}
              </h3>
              <Lineage
                iri={d.iri}
                name={d.name}
                abstract={d.class_kind === "abstract class"}
                count={d.population}
                parents={d.parents}
                subclasses={d.subclasses}
                related={d.related}
                isOwn={own}
                selfOwn={own(d.iri)}
                onOpen={props.onDefine}
                onSubclass={project && extensible(d) ? () => hooks!.onSubclass(d.name) : undefined}
              />
            </>
          ) : null}
        </>
      ) : null}

      {d.values.length > 0 ? (
        <>
          <h3 className={H3}>
            Allowed values<span className="text-muted-foreground"> · {d.values.length}</span>
          </h3>
          <table className={MEMBERS}>
            <tbody>
              {d.values.map((v) => (
                <tr key={v.iri}>
                  <th className={cn(TH, "w-[26%]")}>{v.name}</th>
                  <td className={MEMBER_DOC} title={plain(v.doc)}>
                    {plain(v.doc)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      ) : null}

      {isClass && d.class_kind !== "datatype"
        ? groups(d).map((g) => (
            <Fragment key={g.owner}>
              <h3 className={H3}>
                {g.owner === d.name ? "Attributes and associations" : `Inherited from ${g.owner}`}
                <span className="text-muted-foreground"> · {g.members.length}</span>
              </h3>
              <table className={MEMBERS}>
                <tbody>
                  {g.members.map((m) => (
                    <tr key={m.iri} className={cn("group/row", (own(m.iri) || stricter(m.iri)) && "[&>td]:bg-own-tint [&>th]:bg-own-tint")}>
                      <th className={cn(TH, "w-[26%] cursor-pointer hover:text-primary")} title={plain(m.doc)} onClick={() => props.onDefine(m.iri)}>
                        {m.name}
                      </th>
                      <td className={cn(CELL, "w-[24%] pr-3 text-xs text-muted-foreground")}>
                        {m.profiles.map((p) => (
                          <Pill key={p} title={props.profileTip?.(p)}>
                            {p}
                          </Pill>
                        ))}
                        {m.assoc ? "→ " : ""}
                        {m.dtype}
                        {m.unit ? <span className="text-muted-foreground"> {m.unit}</span> : null}
                      </td>
                      <td className={cn(CELL, "w-[10%] min-w-[84px] pr-3 text-xs whitespace-nowrap tabular-nums", m.mult.startsWith("1") ? "text-foreground" : "text-muted-foreground")}>{multOf(m.iri, m.mult)}</td>
                      {d.population > 0 ? (
                        <td
                          className={cn(CELL, "w-[112px] text-xs whitespace-nowrap text-muted-foreground", m.set === 0 && "opacity-55")}
                          title={`Set on ${m.set.toLocaleString()} of the ${d.population.toLocaleString()} objects of this class in the loaded model`}
                        >
                          {m.set.toLocaleString()} of {d.population.toLocaleString()}
                        </td>
                      ) : null}
                      <td className={MEMBER_DOC} title={plain(m.doc)}>
                        {plain(m.doc)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </Fragment>
          ))
        : null}
    </article>
  );
}
