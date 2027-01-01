import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent } from "react";
import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { message, save } from "@tauri-apps/plugin-dialog";
import { basicSetup } from "codemirror";
import { EditorView, keymap } from "@codemirror/view";
import { Prec } from "@codemirror/state";
import { autocompletion } from "@codemirror/autocomplete";
import { linter, type Diagnostic } from "@codemirror/lint";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { redo, undo } from "@codemirror/commands";
import { tags } from "@lezer/highlight";
import { sparql } from "codemirror-lang-sparql";
import { ChevronDown } from "lucide-react";
import { Hint } from "@/components/hint";
import { Segmented } from "@/components/segmented";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useEvent, useLatest } from "@/lib/hooks";
import { cn } from "@/lib/utils";
import Builder from "./Builder";
import { shortcut } from "./keys";
import { popupMenu } from "./nativeMenu";
import { type Build, compile, EMPTY, partsOf, withParts } from "./queryBuilder";
import { complete, type Vocabulary } from "./queryComplete";

type Answer = { columns: string[]; total: number; more: boolean; micros: number };
type Cell = { text: string; target: number | null; kind: "object" | "iri" | "value" | "" };
type Fault = { message: string; line: number; column: number };
type Kept = { name: string; text: string };
type Win = { start: number; rows: Cell[][] };

const ROW = 24;
const OVERSCAN = 12;

const EXAMPLES: { label: string; text: string }[] = [
  {
    label: "Objects per class",
    text: "SELECT ?class (COUNT(*) AS ?objects)\nWHERE { ?x a ?class }\nGROUP BY ?class\nORDER BY DESC(?objects)",
  },
  {
    label: "Lines by resistance",
    text: "SELECT ?line ?r ?x\nWHERE {\n  ?line a cim:ACLineSegment ;\n        cim:ACLineSegment.r ?r ;\n        cim:ACLineSegment.x ?x .\n}\nORDER BY DESC(?r)\nLIMIT 100",
  },
  {
    label: "Open switches and where they are",
    text: 'SELECT ?switch ?class ?container\nWHERE {\n  ?switch cim:Switch.open ?open ;\n          a ?class ;\n          cim:Equipment.EquipmentContainer ?container .\n  FILTER(STR(?open) = "true")\n}',
  },
  {
    label: "Names used more than once",
    text: "SELECT ?name (COUNT(?x) AS ?times)\nWHERE { ?x cim:IdentifiedObject.name ?name }\nGROUP BY ?name\nHAVING (COUNT(?x) > 1)\nORDER BY DESC(?times)",
  },
  {
    label: "Value contains a text",
    text: 'SELECT ?object ?attribute ?value\nWHERE {\n  ?object ?attribute ?value .\n  FILTER(isLiteral(?value) && CONTAINS(LCASE(STR(?value)), "north"))\n}\nLIMIT 1000',
  },
  {
    label: "Statements per file",
    text: "# Every file is a graph, named by its model header.\nSELECT ?model ?profile (COUNT(*) AS ?statements)\nWHERE {\n  GRAPH ?model { ?s ?p ?o }\n  ?model md:Model.profile ?profile .\n}\nGROUP BY ?model ?profile\nORDER BY ?profile",
  },
];

const START = `# The model's prefixes (cim:, md:, rdf:, xsd: ...) need no PREFIX lines.\n# Objects are <urn:uuid:mRID>. Ctrl+Space completes classes and attributes; Ctrl/Cmd+Enter runs.\n${EXAMPLES[0].text}\n`;

type Note = { text: string; bad: boolean };
type Mode = "builder" | "code";

/**
 * What the page holds lives with the window, not the component: opening a row of the answer and coming back
 * finds it as it was. `refine` and `queryHistory` reach it from outside, whether the page is on show or not.
 */
const usePage = create<{
  text: string;
  answer: Answer | null;
  /** Column widths of the answer on show; kept here so that they outlive a visit to another page or tab. */
  widths: number[];
  note: Note | null;
  running: boolean;
  /** The page builds a query from parts or takes it as written. */
  mode: Mode;
  build: Build;
  /** The kept query on show, by name. */
  current: string;
}>(() => ({
  text: localStorage.getItem("cimlens.sparql") || START,
  answer: null,
  widths: [],
  note: null,
  running: false,
  mode: localStorage.getItem("cimlens.querymode") === "code" ? "code" : "builder",
  build: (() => {
    try {
      return { ...EMPTY, ...JSON.parse(localStorage.getItem("cimlens.builder") || "{}") };
    } catch {
      return EMPTY;
    }
  })(),
  current: "",
}));
const page = usePage.getState;
const put = usePage.setState;
let editor: EditorView | null = null;

const setMode = (mode: Mode) => {
  put({ mode });
  localStorage.setItem("cimlens.querymode", mode);
};
const setBuild = (build: Build) => {
  put({ build });
  localStorage.setItem("cimlens.builder", JSON.stringify(build));
};
/** The query the builder last put into the editor. While the editor still holds it, replacing it loses nothing typed. */
let derived = localStorage.getItem("cimlens.sparql.built") ?? "";
const blank = (b: Build) => !b.klass && !b.text.trim() && !b.within && !b.conds.some((c) => c.prop);
const written = () => editor?.state.doc.toString() ?? page().text;
const replace = (next: string) => {
  if (!editor) return;
  editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: next } });
  editor.focus();
};

const sure = async (text: string, title: string, yes: string, no: string) => {
  const answer = await message(text, { title, kind: "warning", buttons: { ok: yes, cancel: no } });
  return answer === yes || answer === "Ok";
};

/** Take what the list filter holds into the builder, to go on from there. */
export function refine(parts: Partial<Build>) {
  setBuild({ ...EMPTY, ...parts });
  put({ current: "" });
  setMode("builder");
}

/** Take a query an AI client handed over, for the user to look at and run. Nothing is run here. */
export function handed(sparql: string, about: string | null) {
  put({ text: sparql, answer: null, widths: [], current: "", note: { text: about ? `From an AI client: ${about}` : "From an AI client. Look at the query, then run it.", bad: false } });
  localStorage.setItem("cimlens.sparql", sparql);
  setMode("code");
  if (editor?.dom.isConnected) editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: sparql } });
}

/** Undo or redo in the query, when that is where the cursor is. The application menu asks before it turns to the model. */
export function queryHistory(back: boolean): boolean {
  if (!editor?.hasFocus) return false;
  (back ? undo : redo)(editor);
  return true;
}

const colors = HighlightStyle.define([
  { tag: [tags.keyword, tags.operatorKeyword, tags.modifier], color: "var(--x-attr)" },
  { tag: [tags.variableName, tags.special(tags.variableName)], color: "var(--x-tag)" },
  { tag: [tags.string, tags.number, tags.bool, tags.literal], color: "var(--x-value)" },
  { tag: [tags.comment, tags.lineComment], color: "var(--muted-foreground)", fontStyle: "italic" },
  { tag: [tags.namespace], color: "var(--muted-foreground)" },
  { tag: [tags.function(tags.variableName)], color: "var(--primary)" },
]);

const look = EditorView.theme({
  "&": { height: "100%", fontSize: "13px", backgroundColor: "var(--background)", color: "var(--foreground)" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "1.5" },
  ".cm-content": { caretColor: "var(--foreground)" },
  ".cm-cursor": { borderLeftColor: "var(--foreground)" },
  ".cm-gutters": { backgroundColor: "var(--muted)", color: "var(--muted-foreground)", border: "none", borderRight: "1px solid var(--border)" },
  ".cm-activeLine": { backgroundColor: "transparent" },
  ".cm-activeLineGutter": { backgroundColor: "var(--accent)" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "var(--selected)" },
  ".cm-tooltip": { backgroundColor: "var(--background)", color: "var(--foreground)", border: "1px solid var(--border)", borderRadius: "6px", boxShadow: "0 6px 24px rgba(0,0,0,.18)" },
  ".cm-tooltip-autocomplete > ul": { fontFamily: "var(--font-mono)", fontSize: "12px", maxHeight: "16em" },
  ".cm-tooltip-autocomplete > ul > li[aria-selected]": { backgroundColor: "var(--selected)", color: "var(--foreground)" },
  ".cm-completionDetail": { color: "var(--muted-foreground)", fontStyle: "normal", marginLeft: "1em" },
  ".cm-completionInfo": { maxWidth: "360px", padding: "6px 10px", fontFamily: "inherit" },
  ".cm-panels": { backgroundColor: "var(--muted)", color: "var(--foreground)" },
});

/**
 * The look of the answer's grid. The widths of the columns are the variable `--cols` on what scrolls, so that
 * dragging an edge writes one style and the rows are not drawn again.
 */
const COLS = "sticky top-0 z-2 grid w-(--full) grid-cols-(--cols) border-b bg-muted";
const COL = "relative flex h-[30px] cursor-default items-center gap-[5px] border-r bg-muted px-2.5 text-left text-xs leading-4 font-semibold whitespace-nowrap first:sticky first:left-0 first:z-1";
const GRIP = "absolute top-0 -right-1 z-3 h-full w-2 cursor-col-resize hover:bg-[linear-gradient(to_right,transparent_3px,var(--primary)_3px,var(--primary)_5px,transparent_5px)]";
const LINE = "group/row absolute left-0 grid h-6 grid-cols-(--cols) items-center";
const CELL = "h-6 truncate px-2.5 leading-6 select-text group-hover/row:bg-accent";
const NUM = " text-right font-mono tabular-nums";
const IRI = " font-mono text-muted-foreground";
const REF = "cursor-pointer text-primary hover:underline";

const numeric = (c: Cell) => c.kind === "value" && c.text !== "" && !Number.isNaN(Number(c.text));

type OnMenu = (e: ReactMouseEvent | MouseEvent, res: number, label: string) => void;

/** The rows on screen. They are drawn again when other rows are fetched, not when a column is resized. */
const Rows = memo(function Rows(props: { win: Win; onSelect: (res: number) => void; onMenu: OnMenu | null }) {
  return props.win.rows.map((row, r) => {
    const at = props.win.start + r;
    const ground = at % 2 === 1 ? " bg-muted" : " bg-background";
    return (
      <div key={at} className={LINE} style={{ top: at * ROW }}>
        {row.map((cell, i) => (
          <span key={i} className={CELL + ground + (numeric(cell) ? NUM : "") + (cell.kind === "iri" ? IRI : "")} title={cell.text}>
            {cell.target != null ? (
              <a className={REF} onClick={() => props.onSelect(cell.target!)} onContextMenu={(e) => props.onMenu && (e.preventDefault(), props.onMenu(e, cell.target!, cell.text))}>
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
 * SPARQL on the loaded model: a query above, its answer below as a table
 * that lives in the backend. Objects in the answer lead to their pages.
 */
export default function Query(props: {
  /** Counts up when the model changes: an answer given before is not shown as if it still held. */
  epoch: string;
  onSelect: (res: number) => void;
  onMenu?: OnMenu;
  /** Counts up when the application menu asks for the export. */
  exportNonce: number;
}) {
  const host = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  // Not the text: the editor holds it, and typing must not draw the page again.
  const answer = usePage((s) => s.answer);
  const widths = usePage((s) => s.widths);
  const note = usePage((s) => s.note);
  const running = usePage((s) => s.running);
  const mode = usePage((s) => s.mode);
  const build = usePage((s) => s.build);
  const current = usePage((s) => s.current);
  const [vocabulary, setVocabulary] = useState<Vocabulary | null>(null);
  const vocab = useLatest(vocabulary);
  /** The first row to fetch: it changes by the row scrolled, not by the pixel. */
  const [first, setFirst] = useState(0);
  const [height, setHeight] = useState(400);
  const [win, setWin] = useState<Win>({ start: 0, rows: [] });
  const request = useRef(0);
  const [kept, setKept] = useState<Kept[]>([]);
  /** The name being typed for the query to keep, while it is asked for. */
  const [naming, setNaming] = useState<string | null>(null);
  const nameField = useRef<HTMLInputElement>(null);
  const built = useMemo(() => (vocabulary ? compile(build, vocabulary) : null), [build, vocabulary]);
  /** The same for what runs later: from what the page holds by then. */
  const builtNow = () => (vocab.current ? compile(page().build, vocab.current) : null);
  /** A change came while a query was at work: it is stopped and the new one run. */
  const again = useRef(false);

  const run = useEvent(async () => {
    if (page().running) {
      again.current = true;
      invoke("sparql_stop");
      return;
    }
    const query = page().mode === "builder" ? (builtNow()?.text ?? "") : written();
    if (!query.trim()) return;
    put({ running: true, note: null });
    try {
      const a = await invoke<Answer>("sparql_run", { text: query });
      put({ widths: [], answer: a });
      box.current?.scrollTo(0, 0);
      setFirst(0);
    } catch (e) {
      put({ answer: null, note: { text: String(e), bad: String(e) !== "Stopped" } });
    } finally {
      put({ running: false });
      if (again.current) {
        again.current = false;
        run();
      }
    }
  });

  // What is built is run as it changes, like the list filter. Everything of a model is only listed when asked for.
  useEffect(() => {
    if (mode !== "builder" || !vocabulary) return;
    if (blank(build)) return put({ answer: null, note: null });
    const soon = setTimeout(run, 300);
    return () => clearTimeout(soon);
  }, [build, mode, vocabulary, props.epoch, run]);

  /** Go on in code from what is built. A query written by hand is not replaced without asking. */
  const toCode = async () => {
    const b = builtNow();
    const now = written();
    if (b && !blank(page().build) && now !== b.text) {
      const mine = now.trim() !== "" && now !== derived && now !== START;
      if (!mine || (await sure("The editor holds a query that was written or changed by hand.", "Replace it with the query built here?", "Replace", "Keep"))) {
        derived = b.text;
        localStorage.setItem("cimlens.sparql.built", derived);
        replace(b.text);
      }
    }
    setMode("code");
    // The editor is on show once the page is drawn in its new mode.
    requestAnimationFrame(() => {
      editor?.requestMeasure();
      editor?.focus();
    });
  };

  const list = useEvent(() => invoke<Kept[]>("queries_list").then(setKept));
  useEffect(() => {
    list();
  }, [list]);
  const keep = async () => {
    const name = (naming ?? "").trim();
    if (!name) return;
    try {
      const text = page().mode === "builder" ? withParts(page().build, builtNow()?.text ?? "") : written();
      const folder = await invoke<string>("query_keep", { name, text });
      put({ current: name, note: { text: `Saved as ${name}.rq in ${folder}`, bad: false } });
      setNaming(null);
      list();
    } catch (e) {
      message(String(e), { title: "The query could not be saved", kind: "error" });
    }
  };
  const fetch = (name: string) => {
    const k = kept.find((q) => q.name === name);
    if (!k) return;
    put({ current: name });
    const parts = partsOf(k.text);
    if (parts) {
      setBuild(parts);
      setMode("builder");
    } else {
      setMode("code");
      replace(k.text);
      requestAnimationFrame(() => editor?.requestMeasure());
      run();
    }
  };
  const drop = async () => {
    const name = page().current;
    if (!name || !(await sure(`“${name}” is removed from the saved queries.`, "Delete the saved query?", "Delete", "Cancel"))) return;
    try {
      await invoke("query_drop", { name });
      put({ current: "" });
      list();
    } catch (e) {
      message(String(e), { title: "The saved query could not be deleted", kind: "error" });
    }
  };

  const exportAs = useEvent(async (excel: boolean) => {
    if (!page().answer) return;
    const stem = page().current || "query";
    const path = excel
      ? await save({ title: "Export the answer as an Excel workbook", defaultPath: `${stem}.xlsx`, filters: [{ name: "Excel workbook", extensions: ["xlsx"] }] })
      : await save({ title: "Export the answer as CSV", defaultPath: `${stem}.csv`, filters: [{ name: "CSV", extensions: ["csv"] }] });
    if (!path) return;
    try {
      const rows = await invoke<number>("sparql_export", { path });
      put({ note: { text: `Wrote ${rows.toLocaleString()} rows to ${path}`, bad: false } });
    } catch (e) {
      message(String(e), { title: "The answer could not be exported", kind: "error" });
    }
  });
  // Not when the page comes up: only when the menu asks after that.
  const asked = useRef(props.exportNonce);
  useEffect(() => {
    if (asked.current === props.exportNonce) return;
    asked.current = props.exportNonce;
    exportAs(false);
  }, [props.exportNonce, exportAs]);

  useEffect(() => {
    let live = true;
    invoke<Vocabulary | null>("sparql_vocabulary").then((v) => live && setVocabulary(v));
    return () => {
      live = false;
    };
  }, [props.epoch]);
  // The same: only a model that changes while the page is on show.
  const seen = useRef(props.epoch);
  useEffect(() => {
    if (seen.current === props.epoch) return;
    seen.current = props.epoch;
    if (page().answer && page().mode === "code") put({ answer: null, note: { text: "The model changed. Run the query again.", bad: false } });
  }, [props.epoch]);

  useEffect(() => {
    const check = linter(
      async (view): Promise<Diagnostic[]> => {
        const doc = view.state.doc;
        if (!doc.toString().trim()) return [];
        const fault = await invoke<Fault | null>("sparql_check", { text: doc.toString() });
        if (!fault) return [];
        const line = doc.line(Math.min(Math.max(fault.line, 1), doc.lines));
        const from = Math.min(line.from + Math.max(fault.column - 1, 0), line.to);
        return [{ from, to: Math.min(from + 1, doc.length), severity: "error", message: fault.message }];
      },
      { delay: 400 },
    );
    const view = new EditorView({
      doc: page().text,
      parent: host.current!,
      extensions: [
        Prec.highest(keymap.of([{ key: "Mod-Enter", run: () => (run(), true) }])),
        basicSetup,
        sparql(),
        syntaxHighlighting(colors),
        look,
        autocompletion({ override: [complete(() => vocab.current)], icons: false }),
        check,
        EditorView.updateListener.of((u) => {
          if (!u.docChanged) return;
          const now = u.state.doc.toString();
          put({ text: now });
          localStorage.setItem("cimlens.sparql", now);
        }),
      ],
    });
    editor = view;
    view.focus();
    // Line heights are measured once the page is laid out; ask again in case that was not yet so.
    const measure = setTimeout(() => view.requestMeasure(), 150);
    return () => {
      clearTimeout(measure);
      view.destroy();
      if (editor === view) editor = null;
    };
  }, [run, vocab]);

  useEffect(() => {
    const scroller = box.current!;
    const ro = new ResizeObserver(() => setHeight(scroller.clientHeight));
    ro.observe(scroller);
    return () => ro.disconnect();
  }, []);

  const count = Math.ceil(height / ROW) + 2 * OVERSCAN;
  useEffect(() => {
    if (!answer) return setWin({ start: 0, rows: [] });
    const mine = ++request.current;
    invoke<Cell[][]>("sparql_rows", { offset: first, limit: count }).then((rows) => {
      if (mine !== request.current) return;
      setWin({ start: first, rows });
      if (page().widths.length === 0 && rows.length > 0) {
        put({ widths: answer.columns.map((name, i) => Math.min(420, Math.max(70, 22 + 7.6 * Math.max(name.length + 1, ...rows.map((r) => r[i]?.text.length ?? 0))))) });
      }
    });
    return () => {
      // What was asked for is no longer wanted.
      request.current++;
    };
  }, [answer, first, count]);

  const columns = answer?.columns ?? [];
  const width = (i: number) => widths[i] ?? 160;
  const setWidth = (i: number, w: number) => put((s) => ({ widths: (s.answer?.columns ?? []).map((_, at) => (at === i ? Math.max(48, Math.round(w)) : (s.widths[at] ?? 160))) }));
  /** Drag the right edge of a head to resize its column; a double click fits it to the rows on screen. */
  const resize = (e: ReactPointerEvent, i: number) => {
    e.preventDefault();
    e.stopPropagation();
    const startX = e.clientX;
    const startW = width(i);
    const move = (m: PointerEvent) => setWidth(i, startW + m.clientX - startX);
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const fit = (i: number) => setWidth(i, 22 + 7.6 * Math.max((columns[i]?.length ?? 0) + 1, ...win.rows.map((r) => r[i]?.text.length ?? 0)));
  const sizes = useMemo(() => {
    const all = (answer?.columns ?? []).map((_, i) => widths[i] ?? 160);
    return { "--cols": all.map((w) => `${w}px`).join(" "), "--full": `${all.reduce((sum, w) => sum + w, 0)}px` } as CSSProperties;
  }, [answer, widths]);

  const onSelect = useEvent(props.onSelect);
  const menu = useEvent<Parameters<OnMenu>, void>((e, res, label) => props.onMenu?.(e, res, label));
  const isNaming = naming != null;
  useEffect(() => {
    if (!isNaming) return;
    nameField.current?.focus();
    nameField.current?.select();
  }, [isNaming]);
  const taken = kept.some((k) => k.name === (naming ?? "").trim());
  const modeHint = "Put the query together from parts, or write it as SPARQL. The code view goes on from what is built.";

  return (
    <div className="flex h-full flex-col">
      {mode === "builder" && <Builder build={build} vocabulary={vocabulary} problems={built?.problems ?? []} onChange={setBuild} onRun={run} />}
      <div className="h-[230px] max-h-[70%] min-h-[90px] flex-none resize-y overflow-hidden border-b" ref={host} style={{ display: mode === "code" ? undefined : "none" }} />
      <header className="flex items-center gap-2.5 px-3.5 py-2">
        {running ? (
          <Hint text="Stop the query at work">
            <Button variant="outline" size="sm" onClick={() => invoke("sparql_stop")}>
              Stop
            </Button>
          </Hint>
        ) : (
          <Hint text={`Run the query (${shortcut("mod+Enter")})`}>
            <Button size="sm" className="px-4 font-semibold" onClick={run}>
              Run
            </Button>
          </Hint>
        )}
        <Segmented
          value={mode}
          options={[
            { value: "builder", label: "Builder", hint: modeHint },
            { value: "code", label: "Code", hint: modeHint },
          ]}
          onChange={(to) => (to === "builder" ? setMode("builder") : mode === "builder" && toCode())}
        />
        <Select
          value={current || "/none"}
          onValueChange={(pick) => {
            // No kept query has a name with a slash in it.
            if (pick === "/delete") drop();
            else if (pick === "/none") put({ current: "" });
            else fetch(pick);
          }}
        >
          <Hint text="Open a saved query">
            <SelectTrigger size="sm" className="max-w-[130px]">
              <SelectValue />
            </SelectTrigger>
          </Hint>
          {/* A query taken into the editor leaves the cursor there. */}
          <SelectContent onCloseAutoFocus={(e) => page().mode === "code" && editor && (e.preventDefault(), editor.focus())}>
            <SelectItem value="/none">Saved…</SelectItem>
            {/* The saved queries may arrive after the one on show is known. */}
            {current && !kept.some((k) => k.name === current) && <SelectItem value={current}>{current}</SelectItem>}
            {kept.map((k) => (
              <SelectItem key={k.name} value={k.name}>
                {k.name}
              </SelectItem>
            ))}
            {current && <SelectItem value="/delete">Delete “{current}”…</SelectItem>}
          </SelectContent>
        </Select>
        {naming == null ? (
          <Hint text="Keep this query under a name, for any model">
            <Button variant="outline" size="sm" onClick={() => setNaming(current)}>
              Save…
            </Button>
          </Hint>
        ) : (
          <>
            <Input
              ref={nameField}
              className="h-6 w-[180px] max-w-[280px]"
              placeholder="Name of the query"
              value={naming}
              onChange={(e) => setNaming(e.currentTarget.value)}
              onKeyDown={(e) => (e.key === "Enter" ? keep() : e.key === "Escape" && setNaming(null))}
            />
            <Hint text={taken ? "Replaces the query saved under this name" : undefined}>
              <Button size="sm" onClick={keep} disabled={!naming.trim()}>
                {taken ? "Replace" : "Save"}
              </Button>
            </Hint>
            <Button variant="outline" size="sm" onClick={() => setNaming(null)}>
              Cancel
            </Button>
          </>
        )}
        {mode === "code" && (
          // Always on its first line: choosing is the command, nothing stays chosen.
          <Select
            value=""
            onValueChange={(at) => {
              const pick = EXAMPLES[Number(at)];
              if (pick) replace(`${pick.text}\n`);
            }}
          >
            <Hint text="Replace the query with an example">
              <SelectTrigger size="sm" className="max-w-[130px] data-[placeholder]:text-foreground">
                <SelectValue placeholder="Examples…" />
              </SelectTrigger>
            </Hint>
            <SelectContent onCloseAutoFocus={(e) => editor && (e.preventDefault(), editor.focus())}>
              {EXAMPLES.map((ex, i) => (
                <SelectItem key={i} value={String(i)}>
                  {ex.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        {running && <span className="text-muted-foreground">Running…</span>}
        {!running && answer && (
          <span className="whitespace-nowrap text-muted-foreground">
            {answer.total.toLocaleString()}
            {answer.more ? "+" : ""} {answer.total === 1 ? "row" : "rows"} in {answer.micros < 10_000 ? (answer.micros / 1000).toFixed(1) : Math.round(answer.micros / 1000).toLocaleString()} ms
            {answer.more ? " · only the first million are kept" : ""}
          </span>
        )}
        {note && (
          <span className={cn("min-w-0 truncate select-text", note.bad ? "text-destructive" : "text-muted-foreground")} title={note.text}>
            {note.text}
          </span>
        )}
        <span className="flex-1" />
        <Hint text="Write the rows of the answer to a CSV file or an Excel workbook; objects with their mRID, the workbook with the query on a second sheet">
          <Button
            variant="outline"
            size="sm"
            disabled={!answer || running}
            onClick={() =>
              popupMenu([
                { label: "As CSV…", run: () => exportAs(false) },
                { label: "As Excel Workbook…", run: () => exportAs(true) },
              ])
            }
          >
            Export
            <ChevronDown />
          </Button>
        </Hint>
      </header>
      <div
        className="min-h-0 flex-1 overflow-auto border-t"
        ref={box}
        style={sizes}
        onScroll={(e) => setFirst(Math.max(0, Math.floor(e.currentTarget.scrollTop / ROW) - OVERSCAN))}
      >
        {answer ? (
          <>
            <div className={COLS}>
              {columns.map((name, i) => (
                <span key={i} className={COL} title={`?${name}\nDrag the right edge to resize, double-click it to fit`}>
                  <span className="min-w-0 truncate">{name}</span>
                  <span className={GRIP} onPointerDown={(e) => resize(e, i)} onDoubleClick={(e) => (e.stopPropagation(), fit(i))} />
                </span>
              ))}
            </div>
            <div className="relative w-(--full)" style={{ height: answer.total * ROW }}>
              <Rows win={win} onSelect={onSelect} onMenu={props.onMenu ? menu : null} />
            </div>
          </>
        ) : (
          <p className="m-[18px] text-muted-foreground">{running ? "" : mode === "builder" ? "Choose a class, type a text or add a condition to see what is found here." : "Run the query to see its answer here."}</p>
        )}
      </div>
    </div>
  );
}
