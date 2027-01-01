import { useState, type KeyboardEvent } from "react";
import Dialog from "./Dialog";
import { invoke } from "@tauri-apps/api/core";
import { item } from "@/components/bits";
import { Input } from "@/components/ui/input";
import { useResource } from "@/lib/hooks";
import { cn } from "@/lib/utils";

type Candidate = { res: number; label: string; tag: string };

/** Choose the object a reference points at: those of the class the association takes, narrowed by typing. */
export default function RefPicker(props: { prop?: number; /** For an association the object does not set yet: its IRI. */ iri?: string; attribute: string; current: number | null; onPick: (res: number) => void; onClose: () => void }) {
  const [query, setQuery] = useState("");
  const found = useResource(
    () => (props.iri ? invoke<Candidate[]>("attribute_candidates", { iri: props.iri, query }) : invoke<Candidate[]>("reference_candidates", { prop: props.prop, query })),
    [query],
  );
  const [at, setAt] = useState(0);
  const list = found.data ?? [];
  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "ArrowDown") setAt((i) => Math.min(i + 1, list.length - 1));
    else if (e.key === "ArrowUp") setAt((i) => Math.max(i - 1, 0));
    else if (e.key === "Enter" && list[at]) props.onPick(list[at].res);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <Dialog title={<>Point {props.attribute} at</>} className="max-h-[70vh] w-[min(560px,92vw)]" onClose={props.onClose} dismiss="Cancel" onKeyDown={key}>
      <Input
        type="search"
        autoFocus
        className="mx-3.5 mt-2.5 mb-1.5 w-auto flex-none"
        placeholder="Name, description or mRID"
        value={query}
        onChange={(e) => (setAt(0), setQuery(e.currentTarget.value))}
      />
      <div className="min-h-[120px] flex-1 overflow-auto px-2 pb-2.5">
        {list.map((c, i) => (
          <div key={c.res} className={cn(item(i === at), "justify-between")} onMouseEnter={() => setAt(i)} onClick={() => props.onPick(c.res)}>
            <span className={cn("overflow-hidden text-ellipsis", c.res === props.current && "font-semibold")}>{c.label}</span>
            <span className="text-muted-foreground">{c.res === props.current ? "current" : c.tag}</span>
          </div>
        ))}
        {!found.loading && list.length === 0 ? <p className="mt-0.5 mb-1.5 text-muted-foreground">No object of a fitting class matches.</p> : null}
      </div>
    </Dialog>
  );
}
