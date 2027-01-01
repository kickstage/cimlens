import type { KeyboardEvent, ReactNode } from "react";
import { X } from "lucide-react";
import { Hint } from "@/components/hint";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { cn } from "@/lib/utils";
import { plain } from "./Markup";
import type { Vocabulary } from "./queryComplete";
import { type Build, type Cond, local, OPS, type Op, propsOf } from "./queryBuilder";

/** What heads a row of fields. */
const Head = (props: { className?: string; children: ReactNode }) => <span className={cn("leading-7 whitespace-nowrap text-muted-foreground", props.className)}>{props.children}</span>;
const ROWS = "flex min-h-7 min-w-0 items-center gap-2";
const PICK = "max-w-[280px]";
/** Something chosen that a click takes away again: the container filter, a column. */
const CHIP = "max-w-[260px] border-transparent bg-selected text-primary shadow-none hover:bg-selected hover:text-primary dark:border-transparent dark:bg-selected dark:hover:bg-selected";

/**
 * A query put together from parts: what the list filter takes, then
 * conditions on attributes and the attributes to show as columns.
 */
export default function Builder(props: { build: Build; vocabulary: Vocabulary | null; problems: string[]; onChange: (next: Build) => void; onRun: () => void }) {
  const b = props.build;
  const set = (part: Partial<Build>) => props.onChange({ ...b, ...part });
  const offered = props.vocabulary ? propsOf(props.vocabulary, b.klass) : [];
  const info = (name: string) => props.vocabulary?.props.find((p) => p.name === name);
  const cond = (i: number, part: Partial<Cond>) => set({ conds: b.conds.map((c, j) => (j === i ? { ...c, ...part } : c)) });
  const enter = (e: KeyboardEvent) => e.key === "Enter" && props.onRun();
  /** An attribute chosen before the class was changed stays on offer, so that it still shows as chosen. */
  const options = (chosen: string) => (chosen && !offered.includes(chosen) ? [chosen, ...offered] : offered);
  const classes = props.vocabulary?.classes ?? [];

  return (
    <div className="grid max-h-[60%] flex-none grid-cols-[max-content_1fr] items-start gap-x-3 gap-y-2 overflow-auto border-b px-3.5 py-3">
      <Head>Find</Head>
      <div className={ROWS}>
        <Hint text="The class of the objects to find">
          <NativeSelect className={PICK} value={b.klass} onChange={(e) => set({ klass: e.currentTarget.value })}>
            <NativeSelectOption value="">All classes</NativeSelectOption>
            {/* The classes may arrive after the choice is known: until then the choice is an option of its own. */}
            {b.klass && !classes.some((c) => local(c.name) === b.klass) && <NativeSelectOption value={b.klass}>{b.klass}</NativeSelectOption>}
            {classes.map((c) => (
              <NativeSelectOption key={c.name} value={local(c.name)}>
                {local(c.name)} ({c.count.toLocaleString()})
              </NativeSelectOption>
            ))}
          </NativeSelect>
        </Hint>
        <Hint text={'As in the list filter: several words narrow the match, text in "double quotes" is looked for in every value, :part narrows the class.'}>
          <Input
            className="max-w-[460px] flex-1"
            type="search"
            autoCorrect="off"
            spellCheck={false}
            placeholder='Name, description or mRID; "text" in any value'
            value={b.text}
            onChange={(e) => set({ text: e.currentTarget.value })}
            onKeyDown={enter}
          />
        </Hint>
        {b.within && (
          <Hint text="Remove the container filter">
            <Button variant="outline" size="sm" className={CHIP} onClick={() => set({ within: null })}>
              <span className="truncate">in {b.within.label}</span>
              <X />
            </Button>
          </Hint>
        )}
      </div>

      <Head>Where</Head>
      <div className="flex min-w-0 flex-col gap-1.5">
        {/* By place, not by value: a row must outlive the typing into it. */}
        {b.conds.map((c, i) => (
          <div key={i} className={ROWS}>
            <Hint text={plain(info(c.prop)?.doc)}>
              <NativeSelect className={PICK} value={c.prop} onChange={(e) => cond(i, { prop: e.currentTarget.value })}>
                <NativeSelectOption value="">Attribute…</NativeSelectOption>
                {options(c.prop).map((name) => (
                  <NativeSelectOption key={name} value={name}>
                    {local(name)}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            </Hint>
            <NativeSelect className={PICK} value={c.op} onChange={(e) => cond(i, { op: e.currentTarget.value as Op })}>
              {OPS.map((o) => (
                <NativeSelectOption key={o.id} value={o.id}>
                  {o.label}
                </NativeSelectOption>
              ))}
            </NativeSelect>
            {OPS.find((o) => o.id === c.op)?.value && (
              <Input
                className="w-[220px]"
                autoCorrect="off"
                spellCheck={false}
                placeholder={info(c.prop)?.reference ? "name of what it points at" : info(c.prop)?.range || "value"}
                value={c.value}
                onChange={(e) => cond(i, { value: e.currentTarget.value })}
                onKeyDown={enter}
              />
            )}
            <Hint text="Remove the condition">
              <Button variant="ghost" size="icon-sm" onClick={() => set({ conds: b.conds.filter((_, j) => j !== i) })}>
                <X />
              </Button>
            </Hint>
          </div>
        ))}
        <div className={ROWS}>
          <Button variant="outline" size="xs" disabled={!props.vocabulary} onClick={() => set({ conds: [...b.conds, { prop: "", op: "contains", value: "" }] })}>
            + Condition
          </Button>
        </div>
      </div>

      <Head>Show</Head>
      <div className={cn(ROWS, "flex-wrap")}>
        <span className="text-muted-foreground">object{b.klass ? "" : ", class"}</span>
        {b.columns.map((name) => (
          <Hint key={name} text={`${plain(info(name)?.doc)}\nClick to remove the column`.trim()}>
            <Button variant="outline" size="sm" className={CHIP} onClick={() => set({ columns: b.columns.filter((c) => c !== name), sort: b.sort === name ? "name" : b.sort })}>
              <span className="truncate">{local(name)}</span>
              <X />
            </Button>
          </Hint>
        ))}
        <Hint text="Show an attribute as a column">
          {/* Always on its first line: choosing is the command, nothing stays chosen. */}
          <NativeSelect
            className="max-w-[130px] text-muted-foreground"
            disabled={!props.vocabulary}
            value=""
            onChange={(e) => {
              const name = e.currentTarget.value;
              if (name && !b.columns.includes(name)) set({ columns: [...b.columns, name] });
            }}
          >
            <NativeSelectOption value="">+ Column…</NativeSelectOption>
            {offered
              .filter((name) => !b.columns.includes(name))
              .map((name) => (
                <NativeSelectOption key={name} value={name}>
                  {local(name)}
                </NativeSelectOption>
              ))}
          </NativeSelect>
        </Hint>
      </div>

      <Head>Sort by</Head>
      <div className={ROWS}>
        <NativeSelect className={PICK} value={b.sort} onChange={(e) => set({ sort: e.currentTarget.value })}>
          <NativeSelectOption value="">Nothing</NativeSelectOption>
          <NativeSelectOption value="name">Name</NativeSelectOption>
          {b.columns.map((name) => (
            <NativeSelectOption key={name} value={name}>
              {local(name)}
            </NativeSelectOption>
          ))}
        </NativeSelect>
        {b.sort && (
          <Hint text="Turn the order around">
            <Button variant="outline" size="xs" onClick={() => set({ descending: !b.descending })}>
              {b.descending ? "↓ descending" : "↑ ascending"}
            </Button>
          </Hint>
        )}
        <Head className="ml-3.5">Limit</Head>
        <Input className="w-[70px]" inputMode="numeric" placeholder="none" value={b.limit} onChange={(e) => set({ limit: e.currentTarget.value })} onKeyDown={enter} />
        {props.problems.map((p) => (
          <span key={p} className="text-destructive">
            {p}
          </span>
        ))}
      </div>
    </div>
  );
}
