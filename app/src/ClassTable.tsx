import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type PointerEvent as ReactPointerEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { message, save } from "@tauri-apps/plugin-dialog";
import { Pill } from "@/components/bits";
import { Hint } from "@/components/hint";
import { Button } from "@/components/ui/button";
import { useEvent } from "@/lib/hooks";
import { cn } from "@/lib/utils";
import { markTip } from "./VirtualList";
import { popupMenu } from "./nativeMenu";

export type TableInfo = { class: string; mark: "unknown" | "own" | null; class_iri: string; total: number; /** Rows are the findings of the problems list, not the objects of a class. */ problems: boolean; /** Tells one opening of a table from the next. */ nonce?: number; columns: { name: string; iri: string; unit: string; numeric: boolean; chars: number }[] };
type Cell = { text: string; target: number | null };
type TableRow = { res: number | null; cells: Cell[] };
type Win = { start: number; rows: TableRow[] };

const ROW = 24;
const OVERSCAN = 12;
const MIN_WIDTH = 48;
/** Widest a column starts out; dragging its edge takes it further. */
const MAX_AUTO = 360;
/** Left and right padding of a cell, and room for the sort arrow in a head. */
const PAD = 22;
const ARROW = 14;

/**
 * The look of the grid. The widths of the columns are the variable `--cols` on what scrolls, so that
 * dragging an edge writes one style and the rows are not drawn again.
 */
const COLS = "sticky top-0 z-2 grid w-(--full) grid-cols-(--cols) border-b bg-muted";
const COL = "relative flex h-[30px] cursor-pointer items-center gap-[5px] border-r bg-muted px-2.5 text-left text-xs leading-4 font-semibold whitespace-nowrap first:sticky first:left-0 first:z-1";
const GRIP = "absolute top-0 -right-1 z-3 h-full w-2 cursor-col-resize hover:bg-[linear-gradient(to_right,transparent_3px,var(--primary)_3px,var(--primary)_5px,transparent_5px)]";
const LINE = "group/row absolute left-0 grid h-6 grid-cols-(--cols) items-center";
const CELL = "h-6 truncate px-2.5 leading-6 select-text group-hover/row:bg-accent";
const REF = "cursor-pointer text-primary hover:underline";

let ruler: CanvasRenderingContext2D | null = null;
/** Width of a text on screen, in the font of `like`. */
const textWidth = (text: string, like: Element) => {
  ruler ??= document.createElement("canvas").getContext("2d");
  if (!ruler) return text.length * 7.5;
  const style = getComputedStyle(like);
  ruler.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
  return ruler.measureText(text).width;
};

/** The rows on screen. They are drawn again when other rows are fetched, not when a column is resized. */
const Rows = memo(function Rows(props: { win: Win; columns: TableInfo["columns"]; onSelect: (res: number) => void; onMenu: (res: number, text: string) => void }) {
  const last = props.columns.length - 1;
  /** The look of a cell by its column, on an even and on an odd row. */
  const looks = useMemo(
    () =>
      props.columns.map((c, i) =>
        ["bg-background", "bg-muted"].map((ground) => cn(CELL, ground, c.numeric && "text-right font-mono tabular-nums", i === 0 && "sticky left-0 z-1 border-r", i === last && "font-mono text-muted-foreground")),
      ),
    [props.columns, last],
  );
  return props.win.rows.map((row, r) => {
    const at = props.win.start + r;
    return (
      <div key={at} data-row="" className={LINE} style={{ top: at * ROW }}>
        {row.cells.map((cell, i) => (
          <span key={i} className={looks[i][at % 2]} title={cell.text} onContextMenu={(e) => (e.preventDefault(), (cell.target ?? row.res) != null && props.onMenu((cell.target ?? row.res)!, cell.text))}>
            {(i === 0 && row.res != null) || cell.target != null ? (
              <a className={REF} onClick={() => props.onSelect(i === 0 ? row.res! : cell.target!)}>
                {cell.text}
              </a>
            ) : (
              cell.text
            )}
          </span>
        ))}
      </div>
    );
  });
});

/**
 * All objects of a class as a table that lives in the backend: an object a
 * row, an attribute a column. Only the rows on screen are fetched. A click on
 * a column head sorts by it; names and references lead to their objects.
 * The table is of one class for as long as it stands: the parent gives it a `key` by class.
 */
export default function ClassTable(props: {
  info: TableInfo;
  onSelect: (res: number) => void;
  onDefine?: (iri: string) => void;
  /** Define a class the schema does not have, from how the model uses it. */
  onDefineNew?: (iri: string) => void;
  /** A cell was right-clicked: the object it leads to, or the row's, and what the cell says. */
  onMenu?: (res: number, text: string) => void;
  /** Counts up when the application menu asks for the export. */
  exportNonce: number;
}) {
  const { info } = props;
  const box = useRef<HTMLDivElement>(null);
  const heads = useRef<HTMLDivElement>(null);
  /** The first row to fetch and how many: they change by the row scrolled, not by the pixel. */
  const [first, setFirst] = useState(0);
  const [height, setHeight] = useState(600);
  const [win, setWin] = useState<Win>({ start: 0, rows: [] });
  // The problems come in the order of their list, by rule; a class by the names of its objects.
  const [sort, setSort] = useState({ column: info.problems ? -1 : 0, descending: false });
  const [epoch, setEpoch] = useState(0);
  const [note, setNote] = useState<{ text: string; bad: boolean } | null>(null);
  const request = useRef(0);

  const last = info.columns.length - 1;
  /** The attribute without the class it comes from: "r" of "ACLineSegment.r". */
  const short = (name: string) => name.slice(name.indexOf(".") + 1);
  const headText = (i: number) => short(info.columns[i].name) + (info.columns[i].unit ? ` ${info.columns[i].unit}` : "");
  // Until the head is on screen to be measured, a guess by the number of characters.
  const [widths, setWidths] = useState<number[]>(() => info.columns.map((c) => Math.min(MAX_AUTO, Math.max(MIN_WIDTH, c.chars * 7.5 + PAD))));
  const setWidth = (i: number, w: number) => setWidths((all) => all.map((old, at) => (at === i ? Math.max(MIN_WIDTH, Math.round(w)) : old)));
  const fullWidth = widths.reduce((sum, w) => sum + w, 0);
  const sizes = useMemo(() => ({ "--cols": widths.map((w) => `${w}px`).join(" "), "--full": `${fullWidth}px` }) as CSSProperties, [widths, fullWidth]);

  /**
   * The width a column needs: its head in full, the rows on screen as
   * measured, and for the rows not fetched the backend's count of characters.
   */
  const fit = (i: number) => {
    const scroller = box.current!;
    const head = heads.current!.children[i];
    const cellLike = scroller.querySelector(`[data-row] > :nth-child(${i + 1})`) ?? scroller;
    const column = info.columns[i];
    const measured = Math.max(0, ...win.rows.map((r) => textWidth(r.cells[i].text, cellLike)));
    // Digits are as wide as each other; in running text the wide letters need some allowance.
    const guessed = textWidth("0".repeat(column.chars), cellLike) * (column.numeric || i === last ? 1 : 1.08);
    return Math.ceil(Math.max(textWidth(headText(i), head) + ARROW, measured, guessed) + PAD);
  };
  /** Columns get their widths once, when the first rows are there to measure. */
  const sized = useRef(false);
  useLayoutEffect(() => {
    if (sized.current || win.rows.length === 0) return;
    sized.current = true;
    setWidths(info.columns.map((_, i) => Math.min(MAX_AUTO, Math.max(MIN_WIDTH, fit(i)))));
    // Once, with the first rows: `fit` is the one of the render that drew them.
  }, [win]);

  /** Drag the right edge of a head to resize its column; a double click fits it to what is on screen. */
  const resize = (e: ReactPointerEvent, i: number) => {
    e.preventDefault();
    e.stopPropagation();
    const startX = e.clientX;
    const startW = widths[i];
    const move = (m: PointerEvent) => setWidth(i, startW + m.clientX - startX);
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const count = Math.ceil(height / ROW) + 2 * OVERSCAN;

  useEffect(() => {
    const scroller = box.current!;
    const ro = new ResizeObserver(() => setHeight(scroller.clientHeight));
    ro.observe(scroller);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    const mine = ++request.current;
    invoke<TableRow[]>("table_rows", { offset: first, limit: count }).then((rows) => {
      if (mine !== request.current) return;
      setWin({ start: first, rows });
    });
    return () => {
      // What was asked for is no longer wanted.
      request.current++;
    };
  }, [first, count, epoch]);

  const sortBy = async (column: number) => {
    const next = { column, descending: sort.column === column && !sort.descending };
    await invoke("table_sort", next);
    setSort(next);
    if (box.current) box.current.scrollTop = 0;
    setFirst(0);
    setEpoch((e) => e + 1);
  };

  const exportCsv = useEvent(async () => {
    const path = await save({ title: `Export ${info.class} as CSV`, defaultPath: `${info.class}.csv`, filters: [{ name: "CSV", extensions: ["csv"] }] });
    if (!path) return;
    try {
      const rows = await invoke<number>("table_export", { path });
      setNote({ text: `Wrote ${rows.toLocaleString()} rows to ${path}`, bad: false });
    } catch (e) {
      message(String(e), { title: "The table could not be exported", kind: "error" });
    }
  });
  // Not when the table comes up: only when the menu asks after that.
  const asked = useRef(props.exportNonce);
  useEffect(() => {
    if (asked.current === props.exportNonce) return;
    asked.current = props.exportNonce;
    exportCsv();
  }, [props.exportNonce, exportCsv]);

  const onSelect = useEvent(props.onSelect);
  const onMenu = useEvent((res: number, text: string) => props.onMenu?.(res, text));
  const defined = !!props.onDefine && info.mark !== "unknown";

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-baseline gap-3 px-[18px] pt-3 pb-2.5">
        <h2
          className={cn("m-0 text-lg font-semibold", defined && !!info.class_iri && "cursor-pointer hover:text-primary")}
          title={defined ? "Show the definition of the class" : undefined}
          onClick={() => info.mark !== "unknown" && info.class_iri && props.onDefine?.(info.class_iri)}
        >
          {info.class}
        </h2>
        {info.mark && (
          <>
            <Pill variant={info.mark === "unknown" ? "bad" : "own"} title={markTip(info.mark, info.class)}>
              {info.mark === "own" ? "your extension" : "not in the schema"}
            </Pill>
            {info.mark === "unknown" && props.onDefineNew && (
              <Hint text="Define the class in a project of your own, from how this model uses it">
                <Button variant="outline" size="xs" onClick={() => props.onDefineNew!(info.class_iri)}>
                  Define…
                </Button>
              </Hint>
            )}
          </>
        )}
        <span className="text-muted-foreground">
          {info.problems
            ? `${info.total.toLocaleString()} ${info.total === 1 ? "finding" : "findings"}, as the filter of the Problems list leaves them`
            : `${info.total.toLocaleString()} ${info.total === 1 ? "object" : "objects"} · ${info.columns.length - 2} attributes`}
        </span>
        {note && <span className={cn("select-text", note.bad ? "text-destructive" : "text-muted-foreground")}>{note.text}</span>}
        <span className="flex-1" />
        <Hint text="Write all rows, in the order shown, to a CSV file">
          <Button variant="outline" size="sm" onClick={exportCsv}>
            Export CSV…
          </Button>
        </Hint>
      </header>
      <div
        className="min-h-0 flex-1 overflow-auto border-t"
        ref={box}
        style={sizes}
        onScroll={(e) => setFirst(Math.max(0, Math.floor(e.currentTarget.scrollTop / ROW) - OVERSCAN))}
      >
        <div className={COLS} ref={heads}>
          {info.columns.map((c, i) => (
            <button
              key={i}
              className={cn(COL, c.numeric && "justify-end")}
              title={`${c.name}${c.unit ? ` (${c.unit})` : ""}\nClick to sort; drag the right edge to resize, double-click it to fit`}
              onClick={() => sortBy(i)}
              onContextMenu={(e) => c.iri && props.onDefine && (e.preventDefault(), popupMenu([{ label: "Show Attribute in Studio", run: () => props.onDefine!(c.iri) }]))}
            >
              <span className="min-w-0 truncate">{short(c.name)}</span>
              {c.unit && <span className="font-normal text-muted-foreground">{c.unit}</span>}
              {sort.column === i && <span className="flex-none text-[8px] text-primary">{sort.descending ? "▼" : "▲"}</span>}
              <span className={GRIP} onPointerDown={(e) => resize(e, i)} onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => (e.stopPropagation(), setWidth(i, fit(i)))} />
            </button>
          ))}
        </div>
        <div className="relative w-(--full)" style={{ height: info.total * ROW }}>
          <Rows win={win} columns={info.columns} onSelect={onSelect} onMenu={onMenu} />
        </div>
      </div>
    </div>
  );
}
