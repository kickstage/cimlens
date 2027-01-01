/** One object: its values, what it leaves unset, and what points at it. */

import { Fragment as Group, useState, type CSSProperties } from "react";
import { ChevronDown, Pencil, Plus } from "lucide-react";
import { plain } from "./Markup";
import { shortcut } from "./keys";
import { pageOf, useAllExtensions } from "./Plugins";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Textarea } from "@/components/ui/textarea";
import { ClassBadge, Level, Pill, PropName, Twisty } from "@/components/bits";
import { Hint } from "@/components/hint";
import { cn } from "@/lib/utils";
import * as app from "./state";
import { useApp, type Detail, type Incoming, type Missing, type Prop } from "./state";

const firstSentence = (text: string) => {
  const end = text.search(/\.(\s|$)/);
  return end < 0 ? text : text.slice(0, end + 1);
};

const linkMenu = (e: { preventDefault(): void; stopPropagation(): void }, res: number) => (e.preventDefault(), e.stopPropagation(), app.objectMenu(res, "query"));

const LINK = "cursor-pointer text-primary hover:underline";

// The name and datatype columns are as wide as the longest of the page needs, the same in every table of it; the value gets the rest.
const TH = "w-(--name-w) max-w-(--name-w) truncate border-t py-[3px] pr-4 text-left align-top font-normal";
const TD = "border-t py-[3px] pr-2 align-top";
const SPEC = "w-(--spec-w) max-w-(--spec-w) truncate border-t py-[3px] pr-3 align-top text-xs whitespace-nowrap text-muted-foreground last:pr-0";
const MULT = "w-10 border-t py-[3px] pr-3 align-top text-xs whitespace-nowrap tabular-nums last:pr-0";
const H3 = "mt-5 mb-1 font-semibold";
const EDIT = "-my-0.5 h-auto w-full rounded-[3px] border-primary px-1 py-px shadow-none focus-visible:ring-0";
const VALUE: Record<Prop["kind"], string> = {
  literal: "font-mono text-[12px] break-words whitespace-pre-wrap",
  enum: "text-muted-foreground",
  dangling: "font-mono text-[12px]",
  ref: "",
};

function RefLink(p: { res: number; label: string; tag: string; menu?: boolean }) {
  return (
    <a className={LINK} onClick={() => app.select(p.res)} onContextMenu={p.menu ? (e) => linkMenu(e, p.res) : undefined}>
      <span>{p.label}</span>
      <span className="ml-1.5 text-xs text-muted-foreground">{p.tag}</span>
    </a>
  );
}

function Pen(props: { hint: string; add?: boolean; onClick?: () => void }) {
  return (
    <Hint text={props.hint}>
      <button className="float-right -my-[3px] ml-2 inline-flex size-6 items-center justify-center rounded-md border border-transparent text-muted-foreground opacity-35 group-hover/row:opacity-100 hover:border-border hover:text-primary focus-visible:opacity-100" onClick={props.onClick} aria-label={props.hint}>
        {props.add ? <Plus className="size-3.5" /> : <Pencil className="size-3" />}
      </button>
    </Hint>
  );
}

/** The page of an object: what its files say about it, a table per file, then what the standard and other objects add. */
export function ObjectPage({ d }: { d: Detail }) {
  const st = useApp();
  const extensions = useAllExtensions();
  const linked = app.hasSchema();
  const unset = app.unset();
  const object = app.shownObject()!;
  const props = d.fragments.flatMap((f) => f.props);
  const longest = (texts: string[], least: number, most: number) => Math.min(most, Math.max(least, ...texts.map((t) => t.length)));
  const widths = {
    // A letter of running text is narrower than the digit `ch` measures.
    "--name-w": `${(longest([...props.map((p) => p.name), ...unset.map((m) => m.name)], 14, 46) * 0.86 + 3).toFixed(1)}ch`,
    "--spec-w": `${(longest([...props.filter((p) => p.kind !== "ref" && p.kind !== "dangling").map((p) => p.dtype), ...unset.map((m) => (m.unit ? `${m.dtype} ${m.unit}` : m.dtype))], 6, 30) * 0.9 + 2).toFixed(1)}ch`,
  } as CSSProperties;
  return (
    <article className="cursor-auto px-[18px] pt-3.5 pb-8 select-text" style={widths}>
      {d.path.length > 0 ? (
        <p className="mb-1 text-xs">
          {d.path.map((a) => (
            <Group key={a.res}>
              <a className={LINK} title={a.tag} onClick={() => app.select(a.res)} onContextMenu={(e) => linkMenu(e, a.res)}>
                {a.label}
              </a>
              <span className="text-muted-foreground"> / </span>
            </Group>
          ))}
        </p>
      ) : null}
      <h2 className="mb-1 text-lg font-semibold">{d.label}</h2>
      <div className="flex flex-wrap items-center gap-2 [&_button]:whitespace-nowrap">
        <ClassBadge link={linked} title={d.class_doc ? firstSentence(d.class_doc) : d.class_iri} onClick={() => linked && app.define(d.class_iri)} onContextMenu={(e) => (e.preventDefault(), app.objectMenu(d.res, "page"))}>
          {d.class}
        </ClassBadge>
        {!d.class_known ? (
          <>
            <span className="text-destructive" title="This class is not part of the standard: a vendor extension or a typo.">
              not in {st.opened?.summary.schema}
            </span>
            <Hint text="Define the class in a project of your own, from how this model uses it">
              <Button variant="outline" size="xs" onClick={() => app.defineOne(d.class_iri)}>
                Define…
              </Button>
            </Hint>
          </>
        ) : null}
        {/* An object without a name goes by its mRID, which the heading then shows already. */}
        {d.label !== d.id ? (
          <code className="cursor-copy font-mono text-[12px] whitespace-nowrap text-muted-foreground" title="Click to copy" onClick={() => app.copy(d.id)}>
            {d.id}
          </code>
        ) : null}
        <span className="flex-1" />
        {st.places.map((x) => {
          const place = pageOf(x.key)?.place;
          return place ? (
            <Hint key={x.key} text={x.places.length > 1 ? `${place.hint}: ${x.places.map((p) => p.name).slice(0, 4).join(", ")}` : place.hint}>
              <Button variant="outline" size="sm" onClick={() => app.pointOut(x.key, x.places)}>
                {place.button}
              </Button>
            </Hint>
          ) : null;
        })}
        <Hint text="Everything that can be done with this object: show it in the hierarchy or as XML, list its contents or its class, copy, duplicate, delete. The same menu opens with a right-click on the object anywhere.">
          <Button variant="outline" size="sm" onClick={() => app.objectMenu(d.res, "page")}>
            Actions
            <ChevronDown />
          </Button>
        </Hint>
      </div>
      {d.problems.length > 0 ? (
        <ul className="mt-3 max-h-[180px] list-none overflow-auto rounded-md border bg-muted px-2.5 py-1.5">
          {d.problems.map((p, i) => (
            <li key={i} className="py-0.5" title={`${p.title}\n\n${p.doc}`}>
              <Level level={p.level} />
              <a className={LINK} onClick={() => linked && app.define(p.iri)}>
                {p.subject}
              </a>{" "}
              {p.message}
            </li>
          ))}
        </ul>
      ) : null}
      {d.fragments
        .filter((f) => app.profileOn(f.profiles))
        .map((f, i) => (
          <Group key={`${f.file}:${i}`}>
            <h3 className={H3}>
              {f.profiles.map((p) => (
                <Pill key={p}>{p}</Pill>
              ))}
              {f.file}
              <span className="font-normal text-muted-foreground">
                {" "}
                · {f.props.length} {f.props.length === 1 ? "attribute" : "attributes"}
              </span>
            </h3>
            <table className="w-full border-collapse">
              <tbody>
                {i === 0 && d.implied_mrid ? <ImpliedRow d={d} m={d.implied_mrid} /> : null}
                {f.props.map((p) => (
                  <PropRow key={p.prop} p={p} linked={linked} editing={st.editing === p.prop} error={st.editError?.prop === p.prop ? st.editError.text : null} />
                ))}
              </tbody>
            </table>
          </Group>
        ))}
      {unset.length > 0 ? (
        <>
          <h3 className={cn(H3, "flex cursor-pointer items-center gap-0.5 select-none")} onClick={app.toggleUnset}>
            <Twisty open={st.showUnset} />
            Defined by the standard but not set
            <span className="font-normal whitespace-pre text-muted-foreground">
              {" "}
              · {unset.length}
              {unset.some((m) => m.required) ? `, ${unset.filter((m) => m.required).length} of them required` : ""}
            </span>
          </h3>
          {st.showUnset ? (
            <table className="w-full border-collapse">
              <tbody>
                {unset.map((m) => (
                  <UnsetRow key={m.iri} m={m} adding={st.adding?.iri === m.iri ? st.adding : null} />
                ))}
              </tbody>
            </table>
          ) : null}
        </>
      ) : null}
      {extensions
        .flatMap((x) => (x.panels ?? []).map((panel) => ({ panel, plugin: x.plugin })))
        .filter((x) => x.panel.when?.(object) ?? true)
        .map((x, i) => (
          <Group key={`${x.plugin}:${i}:${object.id}`}>
            {x.panel.title ? <h3 className={H3}>{x.panel.title}</h3> : null}
            <x.panel.component host={app.hostOf(x.plugin)} object={object} edits={st.epoch} />
          </Group>
        ))}
      {d.incoming.length > 0 ? (
        <>
          <h3 className={H3}>Referenced by</h3>
          {d.incoming.map((g) => (
            <IncomingGroup key={`${d.res}:${g.name}`} g={g} />
          ))}
        </>
      ) : null}
    </article>
  );
}

function ImpliedRow({ d, m }: { d: Detail; m: Missing }) {
  return (
    <tr onContextMenu={(e) => app.popup(e, [{ label: app.SHOW_ATTRIBUTE, run: () => app.define(m.iri) }])}>
      <th className={cn(TH, "group/link cursor-pointer hover:text-primary")} title={m.iri} onClick={() => app.define(m.iri)}>
        <PropName name={m.name} />
      </th>
      <td className={cn(TD, VALUE.literal)}>
        {d.id}
        <span className="font-sans text-muted-foreground" title="The file does not write this attribute; the object's rdf:ID stands in for it.">
          {" "}
          implied by rdf:ID
        </span>
      </td>
      <td className={SPEC}>{m.dtype}</td>
      <td className={cn(MULT, m.required ? "text-foreground" : "text-muted-foreground")}>{m.mult}</td>
    </tr>
  );
}

function PropRow({ p, linked, editing, error }: { p: Prop; linked: boolean; editing: boolean; error: string | null }) {
  const link = linked && p.known;
  const issues = app.problemsOf(p.iri);
  const text = app.editText(p);
  const draft = app.draft(p);
  const local = (value: string) => value.slice(value.lastIndexOf("#") + 1);
  const failed = error ? <div className="mt-1 font-sans text-xs whitespace-normal text-destructive">{error}</div> : null;
  return (
    <tr className="group/row" onContextMenu={(e) => app.propMenu(e, p)}>
      <th className={cn(TH, link && "group/link cursor-pointer hover:text-primary")} title={p.doc ? `${plain(p.doc)}\n\n${p.iri}` : p.iri} onClick={() => link && app.define(p.iri)}>
        <PropName name={p.name} />
        {issues[0] ? <Level level={issues[0].level} className="mr-0 ml-1.5" title={issues.map((i) => i.message).join("\n")} /> : null}
      </th>
      <td className={cn(TD, VALUE[p.kind], p.editable && "cursor-text", p.was != null && "pl-1.5 shadow-[inset_2px_0_0_var(--primary)]")}>
        {editing && p.choices.length > 0 ? (
          <>
            <NativeSelect className="w-full border-primary font-sans" autoFocus defaultValue={text} onKeyDown={(e) => (e.stopPropagation(), e.key === "Escape" && app.stopEdit())} onChange={(e) => app.commit(p, e.currentTarget.value)} onBlur={() => useApp.getState().editing === p.prop && app.stopEdit()}>
              {/* What the file holds stays on offer, also where the type does not have it. */}
              {!p.choices.some(([, value]) => local(value) === text) ? (
                <NativeSelectOption value={text}>
                  {text} (not a value of {p.dtype})
                </NativeSelectOption>
              ) : null}
              {p.choices.map(([name, value]) => (
                <NativeSelectOption key={value} value={local(value)}>
                  {name}
                </NativeSelectOption>
              ))}
            </NativeSelect>
            {failed}
          </>
        ) : null}
        {editing && p.choices.length === 0 ? (
          <>
            {draft.includes("\n") ? (
              <Hint text={`${shortcut("mod+Enter")} to apply, Escape to cancel`}>
                <Textarea
                  className={cn(EDIT, "min-h-0 resize-y font-[inherit] text-[length:inherit]")}
                  rows={Math.min(12, draft.split("\n").length + 1)}
                  autoFocus
                  defaultValue={draft}
                  onKeyDown={(e) => {
                    e.stopPropagation();
                    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) app.commit(p, e.currentTarget.value);
                    else if (e.key === "Escape") app.stopEdit();
                  }}
                  onBlur={(e) => app.commit(p, e.currentTarget.value)}
                />
              </Hint>
            ) : (
              <Input
                className={cn(EDIT, "font-[inherit] text-[length:inherit]")}
                defaultValue={draft}
                ref={(el) => void (el && document.activeElement !== el && (el.focus(), el.select()))}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (e.key === "Enter") app.commit(p, e.currentTarget.value);
                  else if (e.key === "Escape") app.stopEdit();
                }}
                onBlur={(e) => app.commit(p, e.currentTarget.value)}
              />
            )}
            {failed}
          </>
        ) : null}
        {!editing ? p.kind === "ref" && p.target != null ? <RefLink res={p.target} label={p.value} tag={p.tag} /> : p.value : null}
        {p.kind === "ref" || p.kind === "dangling" ? <Pen hint="Point this reference at another object" onClick={() => app.setRefAt(p)} /> : null}
        {p.editable && !editing ? <Pen hint="Edit this value" onClick={() => app.startEdit(p.prop)} /> : null}
        {p.was != null && !editing ? (
          <span className="ml-2.5 font-sans text-xs text-muted-foreground line-through" title="The value in the file. Right-click the row to revert to it.">
            {p.was === "" ? "(empty)" : p.was}
          </span>
        ) : null}
        {p.unit && p.kind === "literal" ? <span className="font-sans text-muted-foreground"> {p.unit}</span> : null}
        {p.kind === "dangling" ? <span className="font-sans text-destructive"> not in the loaded files</span> : null}
        {p.mismatch ? <span className="font-sans text-destructive"> differs from the rdf:ID</span> : null}
      </td>
      {linked ? (
        p.known ? (
          <>
            <td className={SPEC} title={p.dtype}>
              {p.kind === "ref" || p.kind === "dangling" ? "" : p.dtype}
            </td>
            <td className={cn(MULT, p.mult.startsWith("1") ? "text-foreground" : "text-muted-foreground")}>{p.mult}</td>
          </>
        ) : (
          <td className={cn(SPEC, "w-auto max-w-none")} colSpan={2}>
            <span className="text-destructive">not in the standard</span>{" "}
            <Hint text="Define the attribute in a project of your own, from the values this model gives it">
              <Button variant="outline" size="xs" className="text-foreground" onClick={() => app.defineOne(p.iri)}>
                Define…
              </Button>
            </Hint>
          </td>
        )
      ) : null}
    </tr>
  );
}

/** An attribute the standard defines and no file sets: a click gives it a value, or points it at an object. */
function UnsetRow({ m, adding }: { m: Missing; adding: { draft: string; error: string } | null }) {
  const isAdding = () => useApp.getState().adding?.iri === m.iri;
  return (
    <tr
      className="group/row"
      onContextMenu={(e) =>
        app.popup(e, [
          { label: m.kind === "ref" ? "Point at an Object…" : "Set a Value", run: () => app.startAdd(m) },
          { label: app.SHOW_ATTRIBUTE, divider: true, run: () => app.define(m.iri) },
        ])
      }
    >
      <th className={cn(TH, "group/link cursor-pointer hover:text-primary")} onClick={() => app.define(m.iri)} title={m.doc ? `${plain(m.doc)}\n\n${m.iri}` : m.iri}>
        <PropName name={m.name} />
      </th>
      <td className={cn(TD, "cursor-pointer text-muted-foreground hover:text-foreground")} onClick={() => !isAdding() && app.startAdd(m)} title={adding ? undefined : m.kind === "ref" ? "Click to point it at an object" : "Click to give it a value"}>
        {adding ? (
          <>
            {m.choices.length > 0 ? (
              <NativeSelect
                className="w-full border-primary text-foreground"
                autoFocus
                defaultValue=""
                onClick={(e) => e.stopPropagation()}
                onKeyDown={(e) => (e.stopPropagation(), e.key === "Escape" && app.setAdding(null))}
                onChange={(e) => app.commitAdd(m, e.currentTarget.value)}
                onBlur={() => isAdding() && app.setAdding(null)}
              >
                <NativeSelectOption value="">Choose a value…</NativeSelectOption>
                {m.choices.map(([name, value]) => (
                  <NativeSelectOption key={value} value={value}>
                    {name}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            ) : (
              <Input
                className={cn(EDIT, "text-foreground")}
                defaultValue={adding.draft}
                placeholder={`${m.dtype || "Value"}${m.unit ? ` in ${m.unit}` : ""}: Enter to set, Escape to leave it unset`}
                autoFocus
                onClick={(e) => e.stopPropagation()}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (e.key === "Enter") app.commitAdd(m, e.currentTarget.value);
                  else if (e.key === "Escape") app.setAdding(null);
                }}
                onBlur={(e) => (e.currentTarget.value === useApp.getState().adding?.draft ? isAdding() && app.setAdding(null) : app.commitAdd(m, e.currentTarget.value))}
              />
            )}
            {adding.error ? <div className="mt-1 text-xs whitespace-normal text-destructive">{adding.error}</div> : null}
          </>
        ) : (
          <>
            {m.profiles.map((p) => (
              <Pill key={p}>{p}</Pill>
            ))}
            {m.assoc ? "association " : ""}not set
            <Pen add hint={m.kind === "ref" ? "Point it at an object" : "Give it a value"} />
          </>
        )}
      </td>
      <td className={SPEC} title={m.dtype}>
        {m.dtype}
        {m.unit ? <span> {m.unit}</span> : null}
      </td>
      <td className={cn(MULT, m.required ? "text-foreground" : "text-muted-foreground")}>{m.mult}</td>
    </tr>
  );
}

/** The objects that refer to the one on show by one attribute; a long list starts folded. */
function IncomingGroup({ g }: { g: Incoming }) {
  const [open, setOpen] = useState(g.total <= 12);
  return (
    <div className="border-t py-[3px]">
      <div className="flex cursor-pointer items-center gap-1 select-none" onClick={() => setOpen(!open)}>
        <Twisty open={open} />
        <span>
          <PropName name={g.name} />
        </span>
        <span className="ml-auto flex-none pl-2 text-xs text-muted-foreground tabular-nums">{g.total.toLocaleString()}</span>
      </div>
      {open ? (
        <div className="flex flex-col gap-0.5 pt-1 pb-1.5 pl-5">
          {g.items.map((r) => (
            <RefLink key={r.res} res={r.res} label={r.label} tag={r.tag} menu />
          ))}
          {g.total > g.items.length ? <span className="text-muted-foreground">and {(g.total - g.items.length).toLocaleString()} more</span> : null}
        </div>
      ) : null}
    </div>
  );
}
