import { useRef, useState, type KeyboardEvent } from "react";
import { Dialog as DialogPrimitive } from "radix-ui";
import { invoke } from "@tauri-apps/api/core";
import { Mark, markTip, type Row } from "./VirtualList";
import { shortcut } from "./keys";
import { item } from "@/components/bits";
import { Hint } from "@/components/hint";
import { Button } from "@/components/ui/button";
import { useLatest } from "@/lib/hooks";
import { cn } from "@/lib/utils";

/**
 * Jump palette: type part of a name or paste an mRID, Enter goes to the object
 * and reveals it in the hierarchy. Results carry their container path because
 * equipment names repeat across substations. Classes and attributes of the
 * schema are found by name too and open their definition; a class the model
 * has objects of opens their table, with the definition as the other choice.
 *
 * Enter does what belongs to the side one is on: in the studio a class opens its
 * definition and the table is the other choice, and what the schema defines is
 * listed before the objects.
 */
export default function Palette(props: { studio?: boolean; onClose: () => void; onPick: (res: number) => void; onDefine: (iri: string) => void; onTable: (name: string) => void }) {
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [rows, setRows] = useState<Row[]>([]);
  const [total, setTotal] = useState(0);
  const [index, setIndex] = useState(0);
  const [typed, setTyped] = useState(false);
  const seq = useRef(0);
  const studio = useLatest(props.studio);

  const run = async (text: string) => {
    const mine = ++seq.current;
    setTyped(text.trim().length > 0);
    const found = await invoke<{ total: number }>("search", { viewId: "quick", query: text, class: null, within: null, profiles: null });
    const page = await invoke<{ rows: Row[] }>("rows", { viewId: "quick", offset: 0, limit: 50 });
    if (mine !== seq.current) return;
    setTotal(found.total);
    // In the studio the definitions come first; the order within each kind stays.
    setRows(studio.current ? [...page.rows.filter((r) => r.def), ...page.rows.filter((r) => !r.def)] : page.rows);
    setIndex(0);
    if (list.current) list.current.scrollTop = 0;
  };

  const move = (by: number) => {
    const next = Math.max(0, Math.min(rows.length - 1, index + by));
    setIndex(next);
    list.current?.children[next]?.scrollIntoView({ block: "nearest" });
  };

  /** A class of the schema that the model has objects of: it has a table as well as a definition. */
  const hasTable = (row: Row | undefined) => !!row?.def && row.tag === "class" && /objects?$/.test(row.path);
  /** A class the model has objects of and the schema does not know: a table and nothing else. */
  const tableOnly = (row: Row | undefined) => !!row && row.res == null && !row.def;

  /** `other` asks for the choice Enter does not make: the definition in the data, the table in the studio. */
  const pick = (row: Row | undefined, other = false) => {
    if (row?.res != null) props.onPick(row.res);
    else if (tableOnly(row)) props.onTable(row!.label);
    else if (hasTable(row) && other === !!props.studio) props.onTable(row!.label);
    else if (row?.def) props.onDefine(row.def);
  };
  const names = props.studio ? ["Definition", "Table", "definition", "table"] : ["Table", "Definition", "table", "definition"];

  // Escape, and a click beside the palette, are the dialog's: both close it.
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "ArrowDown") move(1);
    else if (e.key === "ArrowUp") move(-1);
    else if (e.key === "Enter") pick(rows[index], e.altKey);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && props.onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-50 bg-black/25" />
        {/* The palette grows downwards as matches come in, so it hangs from a fixed place. */}
        <DialogPrimitive.Content
          aria-describedby={undefined}
          className="fixed top-[12vh] left-1/2 z-50 w-[min(760px,90vw)] -translate-x-1/2 overflow-hidden rounded-[10px] border bg-background shadow-[0_18px_50px_rgba(0,0,0,0.35)] outline-none"
          onKeyDown={onKey}
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            input.current?.focus();
          }}
        >
          <DialogPrimitive.Title className="sr-only">Go to</DialogPrimitive.Title>
          <input
            ref={input}
            type="text"
            className="w-full border-0 border-b border-border bg-transparent px-3.5 py-3 text-base outline-none select-text placeholder:text-muted-foreground"
            placeholder={props.studio ? "Go to class or attribute of the schema, or to an object: name or mRID" : "Go to object, class or attribute: name or mRID"}
            spellCheck={false}
            autoComplete="off"
            onChange={(e) => run(e.currentTarget.value)}
          />
          <div className="max-h-[50vh] overflow-auto px-1.5 py-1" ref={list}>
            {rows.map((row, i) => (
              <div key={i} className={item(i === index)} onPointerMove={() => i !== index && setIndex(i)} onClick={(e) => pick(row, e.altKey)}>
                <span className="max-w-[55%] min-w-0 flex-[0_1_auto] overflow-hidden text-ellipsis">{row.label}</span>
                {row.res == null ? <Mark mark={row.mark} what={row.label} /> : null}
                <span
                  className={cn("max-w-[30%] min-w-0 flex-[0_1_auto] overflow-hidden text-xs text-ellipsis text-muted-foreground", row.res != null && row.mark === "own" && "text-own", row.res != null && row.mark === "unknown" && "text-destructive")}
                  title={row.res != null && row.mark ? markTip(row.mark, row.tag) : row.tag}
                >
                  {row.tag}
                  {row.res != null ? <Mark mark={row.mark} what={row.tag} /> : null}
                </span>
                {/* Takes only the room the name leaves, and loses its outer end first; text that starts with a number keeps its reading order. */}
                <span className="min-w-0 flex-[1_1_0] overflow-hidden pl-3 text-right text-xs text-ellipsis text-muted-foreground [direction:rtl] [unicode-bidi:plaintext]">{row.path}</span>
                {hasTable(row) && i === index ? (
                  <>
                    <Hint text={`Open the ${names[2]} (${shortcut("Enter")})`}>
                      <Button variant="outline" size="xs" className="flex-none self-center font-normal" onClick={(e) => (e.stopPropagation(), pick(row))}>
                        {names[0]} <kbd className="font-sans text-muted-foreground">{shortcut("Enter")}</kbd>
                      </Button>
                    </Hint>
                    <Hint text={`Open the ${names[3]} (${shortcut("alt+Enter")})`}>
                      <Button variant="outline" size="xs" className="flex-none self-center font-normal" onClick={(e) => (e.stopPropagation(), pick(row, true))}>
                        {names[1]} <kbd className="font-sans text-muted-foreground">{shortcut("alt+Enter")}</kbd>
                      </Button>
                    </Hint>
                  </>
                ) : null}
              </div>
            ))}
          </div>
          <div className="flex gap-3 border-t px-3.5 py-1.5 text-xs text-muted-foreground [&_code]:font-mono">
            {typed ? (
              <span>
                {total.toLocaleString()} matches{total > rows.length ? `, first ${rows.length} shown` : ""}
              </span>
            ) : (
              <span>
                Several words narrow the match · <code>:breaker</code> limits to a class · pasted mRIDs work with or without <code>_</code> or <code>urn:uuid:</code>
              </span>
            )}
            <span className="flex-1" />
            <span>{hasTable(rows[index]) ? `↑↓ choose · ${shortcut("Enter")} ${names[2]} · ${shortcut("alt+Enter")} ${names[3]} · Esc close` : `↑↓ choose · ${shortcut("Enter")} go and reveal, or open the definition · Esc close`}</span>
          </div>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}
