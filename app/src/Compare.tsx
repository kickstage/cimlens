import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import Dialog, { DialogError } from "./Dialog";
import { save } from "@tauri-apps/plugin-dialog";
import { popupMenu, rowMenu } from "./nativeMenu";
import { Button } from "@/components/ui/button";
import { Hint } from "@/components/hint";
import { Segmented } from "@/components/segmented";
import { item } from "@/components/bits";
import { cn } from "@/lib/utils";

type ClassCount = { class: string; added: number; removed: number; changed: number };
export type Comparison = { name: string; added: number; removed: number; changed: number; values: number; classes: ClassCount[] };
type Value = { attribute: string; here: string | null; there: string | null };
type DiffRow = { id: string; label: string; class: string; res: number | null; values: Value[] };
type Kind = "changed" | "added" | "removed";

const PAGE = 200;

const total = (kind: Kind, c: { added: number; removed: number; changed: number }) => c[kind];
const count = "text-xs text-muted-foreground tabular-nums";

/**
 * The loaded model against another: which objects only one of them has, and
 * where they say different things about the same object. Classes on the left
 * narrow the list; the whole of it can be written as a difference model.
 */
export default function Compare(props: { result: Comparison; onClose: () => void; onGoTo: (res: number) => void }) {
  const { result } = props;
  const [kind, setKind] = useState<Kind>(() => (result.changed > 0 ? "changed" : result.added > 0 ? "added" : "removed"));
  const [klass, setKlass] = useState<string | null>(null);
  const [rows, setRows] = useState<DiffRow[]>([]);
  const [left, setLeft] = useState(0);
  const [note, setNote] = useState<{ text: string; bad: boolean } | null>(null);
  const request = useRef(0);

  const same = result.added + result.removed + result.changed === 0;
  const classes = result.classes.filter((c) => total(kind, c) > 0);

  const load = async (offset: number) => {
    const mine = ++request.current;
    const page = await invoke<{ total: number; rows: DiffRow[] } | null>("compare_rows", { kind, class: klass, offset, limit: PAGE });
    if (mine !== request.current || !page) return;
    setLeft(page.total);
    setRows((before) => (offset === 0 ? page.rows : [...before, ...page.rows]));
  };
  useEffect(() => {
    load(0);
    return () => {
      // An answer for what was chosen before is not shown.
      request.current++;
    };
  }, [kind, klass]);

  const pickKind = (k: Kind) => {
    // A class that has nothing of the new kind would leave the list empty.
    if (klass && total(k, result.classes.find((c) => c.class === klass) ?? { added: 0, removed: 0, changed: 0 }) === 0) setKlass(null);
    setKind(k);
  };

  const exportDiff = async () => {
    const path = await save({ title: "Export the comparison as a difference model", defaultPath: "comparison_DIFF.xml", filters: [{ name: "CIMXML", extensions: ["xml"] }] });
    if (!path) return;
    try {
      await invoke("compare_export", { path });
      setNote({ text: `Written: ${path}`, bad: false });
    } catch (e) {
      setNote({ text: String(e), bad: true });
    }
  };

  const KINDS: { id: Kind; label: string; title: string }[] = [
    { id: "changed", label: "Different", title: "Objects both models have, with attributes they disagree on" },
    { id: "added", label: `Only in ${result.name}`, title: "Objects the other model has and this one lacks" },
    { id: "removed", label: "Only in this model", title: "Objects this model has and the other lacks" },
  ];

  return (
    <Dialog
      title="Compare"
      subtitle={<>this model with {result.name}</>}
      size="wide"
      className="h-[76vh]"
      onClose={props.onClose}
      primary={
        <Hint text="A difference model (IEC 61970-552) that turns this model into the other">
          <Button disabled={same} onClick={exportDiff}>
            Export difference model…
          </Button>
        </Hint>
      }
    >
      {same ? (
        <p className="m-0 flex-1 px-3.5 py-7 text-center text-muted-foreground">The two models say the same about the same objects.</p>
      ) : (
        <>
          <div className="flex flex-none items-center gap-3 border-b px-3.5 py-2">
            <Segmented
              value={kind}
              onChange={pickKind}
              options={KINDS.map((k) => ({
                value: k.id,
                hint: k.title,
                disabled: total(k.id, result) === 0,
                label: (
                  <>
                    {k.label}&nbsp;<span className="text-muted-foreground">{total(k.id, result).toLocaleString()}</span>
                  </>
                ),
              }))}
            />
            {kind === "changed" ? <span className="text-muted-foreground">{result.values.toLocaleString()} values differ</span> : null}
            {note?.bad ? <DialogError className="m-0 min-w-0">{note.text}</DialogError> : note ? <span className="min-w-0 text-muted-foreground select-text [overflow-wrap:anywhere]">{note.text}</span> : null}
          </div>
          <div className="flex min-h-0 flex-1">
            <nav className="flex-[0_0_250px] overflow-auto border-r p-1.5">
              <div className={cn(item(klass === null), "justify-between")} onClick={() => setKlass(null)}>
                <span>All classes</span>
                <span className={count}>{total(kind, result).toLocaleString()}</span>
              </div>
              {classes.map((c) => (
                <div key={c.class} className={cn(item(klass === c.class), "justify-between")} onClick={() => setKlass(c.class)}>
                  <span>{c.class}</span>
                  <span className={count}>{total(kind, c).toLocaleString()}</span>
                </div>
              ))}
            </nav>
            <div className="min-w-0 flex-1 overflow-auto px-3.5 pt-1 pb-3 select-text">
              {rows.map((r, i) => (
                <div key={`${i}:${r.id}`} className="border-b py-[5px]">
                  <div className="flex items-baseline gap-2 whitespace-nowrap">
                    {r.res != null ? (
                      <a
                        className="cursor-pointer font-semibold text-primary hover:underline"
                        title="Show this object"
                        onClick={() => props.onGoTo(r.res!)}
                        onContextMenu={(e) => (e.preventDefault(), popupMenu(rowMenu(r.label, r.id, () => props.onGoTo(r.res!))))}
                      >
                        {r.label}
                      </a>
                    ) : (
                      <span className="font-semibold">{r.label}</span>
                    )}
                    <span className="flex-none text-xs text-muted-foreground">{r.class}</span>
                    <span className="ml-auto font-mono text-xs text-muted-foreground">{r.id}</span>
                  </div>
                  {r.values.map((v, j) => (
                    <div key={j} className="grid grid-cols-[minmax(180px,32%)_minmax(0,1fr)_auto_minmax(0,1fr)] gap-2 pl-3.5 [&>span]:truncate">
                      <span className="text-muted-foreground">{v.attribute}</span>
                      <span className={cn("text-muted-foreground", v.here != null && "text-xs line-through")}>{v.here ?? "not set"}</span>
                      <span className="text-muted-foreground">→</span>
                      <span className={cn(v.there == null && "text-muted-foreground")}>{v.there ?? "not set"}</span>
                    </div>
                  ))}
                </div>
              ))}
              {rows.length < left ? (
                <Button variant="outline" className="mt-2.5" onClick={() => load(rows.length)}>
                  Show more ({(left - rows.length).toLocaleString()} left)
                </Button>
              ) : null}
            </div>
          </div>
        </>
      )}
    </Dialog>
  );
}
