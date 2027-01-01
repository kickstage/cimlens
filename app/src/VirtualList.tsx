import { memo, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Level, Twisty } from "@/components/bits";
import { useLatest } from "@/lib/hooks";
import { cn } from "@/lib/utils";

export type Row = {
  depth: number;
  label: string;
  tag: string;
  kids: number;
  open: boolean;
  res: number | null;
  path: string;
  /** Schema rows: the IRI of the definition they stand for. */
  def: string | null;
  /** Rows of the problems list: "error" or "warning". */
  level: string | null;
  /** Where the row's class stands with the schema, when that is worth saying. */
  mark: "unknown" | "own" | null;
};

/** What a mark says, for hovering it. `what` is the class or definition it is about. */
export const markTip = (mark: Row["mark"], what: string) =>
  mark === "unknown" ? `${what} is not defined in the schema this model is read against: a vendor extension or a typo. It can be defined in the Studio.` : mark === "own" ? `${what} is defined by a project of yours, not by the standard.` : undefined;

/** The sign that goes with a class the schema does not have, or one of the user's own. */
export function Mark(props: { mark: Row["mark"]; what: string }) {
  if (!props.mark) return null;
  return (
    <span
      className={cn(
        "ml-[5px] flex-none cursor-help leading-none font-semibold",
        props.mark === "own" ? "text-[10px] text-own" : "inline-flex size-3 items-center justify-center rounded-full border border-current text-[9px] text-destructive",
      )}
      title={markTip(props.mark, props.what)}
    >
      {props.mark === "own" ? "◆" : "?"}
    </span>
  );
}

const ROW = 24;
/** Lists whose rows end in a column of their own: where it is found, how many there are, what is wrong. A row with nothing to say there keeps the column, so the others stay in line. */
const TRAILING = new Set(["search", "schema", "problems"]);
const OVERSCAN = 12;

const firstAt = (scrollTop: number) => Math.max(0, Math.floor(scrollTop / ROW) - OVERSCAN);
const countFor = (height: number) => Math.ceil(height / ROW) + 2 * OVERSCAN;

/**
 * A window onto a list that lives in the backend. Only the rows on screen are
 * fetched; expanding a node asks the backend to splice in its children.
 */
function VirtualList(props: {
  view: string;
  /** Changes whenever the backend replaced this view's rows. */
  epoch: number;
  selected: number | null;
  /** IRI of the schema definition on show, to mark its row. */
  selectedDef?: string | null;
  onSelect: (res: number) => void;
  onDefine?: (iri: string) => void;
  /** A row that stands for an object was right-clicked. */
  onMenu?: (res: number, label: string, tag: string) => void;
  /** A top-level heading was clicked: its label. */
  onGroup?: (label: string) => void;
  /** A right-click on a heading: a class in the Classes list, a rule or an attribute in the problems. */
  onGroupMenu?: (label: string, depth: number) => void;
  /** A right-click on a definition of the schema; `kind` is what the row says it is: class, enumeration, attribute. */
  onDefMenu?: (iri: string, label: string, kind: string) => void;
  empty: string;
  /** Scroll to this row and put the cursor on it; `nonce` makes repeats count. */
  jump?: { index: number; nonce: number };
}) {
  const box = useRef<HTMLDivElement>(null);
  // Where the window of rows starts and how many it holds: they change a row at a time, not with every pixel scrolled.
  const [first, setFirst] = useState(0);
  const [count, setCount] = useState(countFor(600));
  const height = useRef(600);
  const [total, setTotal] = useState(0);
  const [win, setWin] = useState<{ start: number; rows: Row[] }>({ start: 0, rows: [] });
  const [cursor, setCursor] = useState(-1);
  const [local, setLocal] = useState(0);
  const request = useRef(0);
  const pendingJump = useRef<number | null>(null);
  const pendingPick = useRef<number | null>(null);
  const latest = useLatest(props);

  const scrolled = () => box.current && setFirst(firstAt(box.current.scrollTop));

  useEffect(() => {
    const el = box.current!;
    const measure = () => {
      height.current = el.clientHeight;
      setCount(countFor(el.clientHeight));
    };
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // A new model or a new search starts at the top.
  const showing = useRef({ view: props.view, epoch: props.epoch });
  useEffect(() => {
    if (showing.current.view === props.view && showing.current.epoch === props.epoch) return;
    showing.current = { view: props.view, epoch: props.epoch };
    box.current!.scrollTop = 0;
    setFirst(0);
    setCursor(-1);
  }, [props.view, props.epoch]);

  const activate = (row: Row) => {
    if (row.res != null) latest.current.onSelect(row.res);
    else if (row.def != null) latest.current.onDefine?.(row.def);
  };

  useEffect(() => {
    const offset = first;
    const mine = ++request.current;
    invoke<{ total: number; rows: Row[] }>("rows", { viewId: props.view, offset, limit: count }).then((r) => {
      if (mine !== request.current) return;
      setTotal(r.total);
      setWin({ start: offset, rows: r.rows });
      if (pendingPick.current != null) {
        // The cursor moved onto a row that had not been fetched yet.
        const row = r.rows[pendingPick.current - offset];
        if (row) {
          pendingPick.current = null;
          activate(row);
        }
      }
      if (pendingJump.current != null) {
        // The list only becomes tall enough to scroll there once the new total is rendered.
        const target = pendingJump.current;
        pendingJump.current = null;
        requestAnimationFrame(() => {
          const el = box.current;
          if (!el) return;
          el.scrollTop = Math.max(0, target * ROW - el.clientHeight / 2 + ROW);
          setFirst(firstAt(el.scrollTop));
        });
      }
    });
    // An answer that arrives after the list has gone, or has asked again, is dropped.
    return () => {
      request.current++;
    };
  }, [props.view, props.epoch, first, count, local]);

  const jumped = useRef(props.jump?.nonce);
  useEffect(() => {
    if (jumped.current === props.jump?.nonce) return;
    jumped.current = props.jump?.nonce;
    if (!props.jump) return;
    pendingJump.current = props.jump.index;
    pendingPick.current = null;
    setCursor(props.jump.index);
    setLocal((v) => v + 1);
  }, [props.jump?.nonce]);

  const rowAt = (i: number) => (i >= win.start && i < win.start + win.rows.length ? win.rows[i - win.start] : undefined);

  const toggle = async (i: number) => {
    await invoke("toggle", { viewId: props.view, index: i });
    setLocal((v) => v + 1);
  };

  const pick = (i: number) => {
    setCursor(i);
    const row = rowAt(i);
    pendingPick.current = row ? null : i;
    if (row) activate(row);
  };

  const reveal = (i: number) => {
    const el = box.current!;
    if (i * ROW < el.scrollTop) el.scrollTop = i * ROW;
    else if ((i + 1) * ROW > el.scrollTop + el.clientHeight) el.scrollTop = (i + 1) * ROW - el.clientHeight;
  };

  const onKey = (e: KeyboardEvent) => {
    const i = cursor;
    const row = rowAt(i);
    const page = Math.max(1, Math.floor(height.current / ROW) - 1);
    let next = i;
    if (e.key === "ArrowDown") next = i + 1;
    else if (e.key === "ArrowUp") next = i - 1;
    else if (e.key === "PageDown") next = i + page;
    else if (e.key === "PageUp") next = i - page;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = total - 1;
    else if (e.key === "ArrowRight" && row && row.kids > 0 && !row.open) toggle(i);
    else if (e.key === "ArrowLeft" && row?.open) toggle(i);
    else if (e.key === "Enter" && row && row.kids > 0) toggle(i);
    else return;
    e.preventDefault();
    next = Math.max(0, Math.min(total - 1, next));
    if (next !== i && total > 0) {
      reveal(next);
      pick(next);
    }
  };

  /*
   * The columns of a list stand at the same place in every row: the name takes what is left over,
   * every other column has a width of its own, and a cell with nothing in it keeps its place.
   */
  const view = props.view;
  // A group has the row to itself; only the rows under a problem keep the name to a column, so that the messages line up.
  const labelClass = (group: boolean) => cn("min-w-0 overflow-hidden text-ellipsis", view === "problems" && !group ? "flex-[0_0_30%]" : "flex-[1_1_0]");
  // Class names stand in a column of their own, so that they line up whatever the length of the names before them.
  const tagClass = cn(
    "min-w-0 overflow-hidden text-xs text-ellipsis text-muted-foreground",
    // In a tree the class takes the room its name needs and stands at the end of the row; a wide column of its own would cut the names short.
    view === "search" ? "max-w-[45%] flex-[0_1_auto] pl-2" : view === "schema" ? "max-w-[40%] flex-[0_1_auto] pl-2" : view === "problems" ? "max-w-[120px] flex-[0_1_auto] pl-2" : "max-w-[138px] flex-[0_1_auto] pl-2 text-right",
  );
  const pathClass = cn(
    "min-w-0 overflow-hidden text-xs text-ellipsis text-muted-foreground [unicode-bidi:plaintext]",
    view === "schema"
      ? "flex-[0_0_92px] text-right tabular-nums [direction:ltr]"
      : view === "problems"
        ? "flex-[1_1_0] pl-3 text-left [direction:ltr]"
        : // Loses its outer end first; text that starts with a number keeps its reading order.
          "flex-[0_0_26%] pl-3 text-right [direction:rtl]",
  );

  return (
    <div className="group/list flex-1 overflow-auto pt-1 outline-none [contain:strict]" ref={box} tabIndex={0} onScroll={scrolled} onKeyDown={onKey}>
      {total > 0 ? (
        <div style={{ height: `${total * ROW}px`, position: "relative" }}>
          {win.rows.map((row, n) => {
            const index = win.start + n;
            const group = row.res == null && row.def == null;
            const on = (row.res != null && row.res === props.selected) || (row.def != null && row.def === props.selectedDef);
            // Where rows end in a column of their own, only the groups count what is in them: their count stands at the same edge.
            const counted = !(view === "search" || view === "problems" || (view === "schema" && !group));
            return (
              <div
                key={index}
                className={cn(
                  "absolute inset-x-0 flex h-(--row) cursor-pointer items-center gap-1.5 pr-2 whitespace-nowrap hover:bg-accent",
                  on && "bg-selected hover:bg-selected",
                  index === cursor && "group-focus/list:shadow-[inset_2px_0_0_var(--primary)]",
                )}
                style={{ top: `${index * ROW}px`, paddingLeft: `${6 + row.depth * 16}px` }}
                onClick={() => {
                  if (row.res != null || row.def != null) {
                    // A click shows the row and what is under it: a collapsed one opens, an open one stays so.
                    if (row.kids > 0 && !row.open) toggle(index);
                    return pick(index);
                  }
                  if (row.depth === 0) props.onGroup?.(row.label);
                  toggle(index);
                }}
                onContextMenu={(e) => {
                  if (row.res == null && row.def != null) {
                    if (!props.onDefMenu) return;
                    e.preventDefault();
                    return props.onDefMenu(row.def, row.label, row.tag);
                  }
                  if (row.res == null) {
                    if (!props.onGroupMenu) return;
                    e.preventDefault();
                    return props.onGroupMenu(row.label, row.depth);
                  }
                  if (!props.onMenu) return;
                  e.preventDefault();
                  props.onMenu(row.res, row.label, row.tag);
                }}
              >
                <span
                  className="flex flex-none self-stretch"
                  onClick={(e) => {
                    if (row.kids === 0) return;
                    e.stopPropagation();
                    toggle(index);
                  }}
                >
                  <Twisty open={row.open} leaf={row.kids === 0} />
                </span>
                {row.level && <Level level={row.level} />}
                <span className={cn(labelClass(group), group && "font-semibold")}>{row.label}</span>
                {/* On a class or a definition the mark is about the row itself; on an object, about its class. */}
                {row.res == null && <Mark mark={row.mark} what={row.label} />}
                {(row.tag || !group) && !(view === "classes" && !group && !row.mark) && (
                  <span className={cn(tagClass, row.res != null && row.mark === "own" && "text-own", row.res != null && row.mark === "unknown" && "text-destructive")} title={row.res != null && row.mark ? markTip(row.mark, row.tag) : row.tag}>
                    {row.tag}
                    {row.res != null && <Mark mark={row.mark} what={row.tag} />}
                  </span>
                )}
                {(row.path || (TRAILING.has(view) && !group)) && (
                  <span className={pathClass} title={view === "problems" ? row.path : undefined}>
                    {row.path}
                  </span>
                )}
                {counted && <span className="min-w-[38px] flex-none text-right text-xs text-muted-foreground tabular-nums">{row.kids > 0 ? row.kids.toLocaleString() : ""}</span>}
              </div>
            );
          })}
        </div>
      ) : (
        <div className="p-6 text-muted-foreground">{props.empty}</div>
      )}
    </div>
  );
}

export default memo(VirtualList);
