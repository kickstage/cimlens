import { useEffect, useRef, useState } from "react";
import Dialog, { DialogBody, DialogError } from "./Dialog";
import { popupMenu, rowMenu } from "./nativeMenu";
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Xml } from "./Xml";
import { Button } from "@/components/ui/button";
import { Hint } from "@/components/hint";
import { Segmented } from "@/components/segmented";
import { useLatest } from "@/lib/hooks";

/** What the dialog does as it opens. */
export type ChangesStart = "import" | "export-files" | "export-differences";
export type EditState = { changes: number; can_undo: boolean; can_redo: boolean };
type Change = {
  prop: number;
  res: number;
  label: string;
  class: string;
  attribute: string;
  iri: string;
  file: string;
  kind: "literal" | "enum";
  before: string;
  after: string;
};
type FileOut = { name: string; source: string; text: string };
type ImportReport = {
  statements: number;
  applied: number;
  unchanged: number;
  conflicts: string[];
  skipped: string[];
  skipped_total: number;
};

/**
 * What was edited since the model was loaded: every changed value with the
 * file's value beside it, and the difference models an export would write.
 * From here the changes are exported, taken back, or added to by applying a
 * difference model from elsewhere.
 */
type StructRow = { id: string; label: string; class: string; res: number | null; values: { attribute: string; here: string | null; there: string | null }[] };
type Structure = { added: StructRow[]; deleted: StructRow[]; changed: StructRow[] };

/** The tables stand one under the other, a file each: fixed columns keep them in line. */
const TABLE = "w-full table-fixed border-collapse [&_td]:border-t [&_td]:py-[3px] [&_td]:pr-2 [&_td]:text-left [&_td]:align-top [&_td]:[overflow-wrap:anywhere]";
const HEAD = "mt-3.5 mb-0 font-semibold";
const DIM = "text-muted-foreground";
const GONE = "text-muted-foreground line-through";
const REF = "cursor-pointer text-primary hover:underline";
const LITERAL = "font-mono text-[12px] break-words whitespace-pre-wrap select-text";

export default function Changes(props: {
  state: EditState;
  start?: ChangesStart;
  onClose: () => void;
  /** The model changed: values were reverted or a difference was applied. */
  onChanged: (state: EditState) => void;
  /** Objects were put back as well: the model was read again. */
  onRestructured: (move: { state: EditState; res: number | null }) => void;
  onGoTo: (res: number) => void;
}) {
  const [changes, setChanges] = useState<Change[]>([]);
  const [structure, setStructure] = useState<Structure>({ added: [], deleted: [], changed: [] });
  const structural = structure.added.length + structure.deleted.length + structure.changed.length;
  const [files, setFiles] = useState<FileOut[]>([]);
  const [asXml, setAsXml] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [written, setWritten] = useState<string[]>([]);
  const [report, setReport] = useState<ImportReport | null>(null);
  // What runs after an answer came reads these as they are then.
  const xmlNow = useRef(false);
  const working = useRef(false);
  const latest = useLatest(props);

  const load = async () => {
    setChanges(await invoke<Change[]>("edit_changes"));
    setStructure(await invoke<Structure>("structure_changes"));
    setFiles(xmlNow.current ? await invoke<FileOut[]>("difference_preview") : []);
  };
  const show = (xml: boolean) => {
    xmlNow.current = xml;
    setAsXml(xml);
    load();
  };

  /** Run something that may fail, with the buttons held meanwhile. */
  const run = async (work: () => Promise<void>) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(String(e));
    } finally {
      working.current = false;
      setBusy(false);
    }
  };

  const revert = (which: number[]) =>
    run(async () => {
      await latest.current.onChanged(await invoke<EditState>("edit_revert", { props: which }));
      setWritten([]);
      await load();
    });

  /** Everything back to what the files say: values, and objects added, deleted or pointed elsewhere. */
  const revertAll = () =>
    run(async () => {
      const move = await invoke<{ state: EditState; res: number | null; rebuilt: boolean }>("edit_revert_all");
      if (move.rebuilt) await latest.current.onRestructured(move);
      else await latest.current.onChanged(move.state);
      setWritten([]);
      await load();
    });

  /** `asked` is given where the dialog was opened for this alone: backing out of the choice then closes it again. */
  const exportTo = (full: boolean, asked?: boolean) =>
    run(async () => {
      const dir = await openDialog({ directory: true, title: full ? "Folder for the changed files" : "Folder for the difference models" });
      if (typeof dir !== "string") return void (asked && latest.current.onClose());
      setWritten(await invoke<string[]>("export_changes", { dir, full }));
    });

  const importFrom = (asked?: boolean) =>
    run(async () => {
      const picked = await openDialog({ multiple: true, title: "Difference models to apply", filters: [{ name: "CIMXML", extensions: ["xml", "zip", "rdf"] }] });
      const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
      if (paths.length === 0) return void (asked && latest.current.onClose());
      const [result, state] = await invoke<[ImportReport, EditState]>("import_difference", { paths });
      setReport(result);
      await latest.current.onChanged(state);
      await load();
    });

  useEffect(() => {
    let live = true;
    load().then(() => {
      // Asked once, also where the dialog is set up twice.
      if (!live) return;
      const start = latest.current.start;
      if (start === "import") importFrom(true);
      else if (start) exportTo(start === "export-files", true);
    });
    return () => {
      live = false;
    };
  }, []);

  const byFile = () => {
    const groups: { file: string; items: Change[] }[] = [];
    for (const c of changes) {
      const last = groups.at(-1);
      if (last && last.file === c.file) last.items.push(c);
      else groups.push({ file: c.file, items: [c] });
    }
    return groups;
  };
  const objects = [...structure.added.map((r) => ({ kind: "Added", r })), ...structure.deleted.map((r) => ({ kind: "Deleted", r })), ...structure.changed.map((r) => ({ kind: "Changed", r }))].slice(0, 500);
  const none = changes.length + structural === 0;
  const unchanged = props.state.changes === 0;

  return (
    <Dialog
      title="Changes"
      subtitle={
        none
          ? "none"
          : [changes.length > 0 ? `${changes.length} ${changes.length === 1 ? "value" : "values"}` : "", structural > 0 ? `${structural} ${structural === 1 ? "object" : "objects"}` : ""].filter(Boolean).join(" and ") +
            (changes.length + structural === 1 ? " differs from the files" : " differ from the files")
      }
      size="wide"
      onClose={props.onClose}
      tools={
        none ? null : (
          <Segmented
            value={asXml ? "xml" : "values"}
            onChange={(v) => show(v === "xml")}
            options={[
              { value: "values", label: "Values" },
              { value: "xml", label: "Difference model", hint: "The difference models as they would be exported" },
            ]}
          />
        )
      }
      actions={
        <>
          <Hint text="Put everything back to what the files say: values and objects. Redo brings the changes back.">
            <Button variant="outline" disabled={busy || unchanged} onClick={revertAll}>
              Revert all
            </Button>
          </Hint>
          <Hint text="Apply a difference model (IEC 61970-552) to the loaded model. The result can be undone as one step.">
            <Button variant="outline" onClick={() => importFrom()} disabled={busy}>
              Apply difference model…
            </Button>
          </Hint>
        </>
      }
      note={written.length > 0 ? `Written: ${written.join(", ")}` : undefined}
      primary={
        <>
          <Hint text="The files that have changes, in full, with the new values in place">
            <Button variant="outline" disabled={busy || unchanged} onClick={() => exportTo(true)}>
              Export changed files…
            </Button>
          </Hint>
          <Hint text="One difference model per file that has changes">
            <Button disabled={busy || unchanged} onClick={() => exportTo(false)}>
              Export difference models…
            </Button>
          </Hint>
        </>
      }
    >
      {error ? <DialogError>{error}</DialogError> : null}
      <DialogBody>
        {report ? (
          <div className="mt-2.5 rounded-md border px-2.5 py-2 [&_p]:mt-0 [&_p]:mb-1 [&_ul]:mt-0 [&_ul]:mb-1.5 [&_ul]:list-disc [&_ul]:pl-[18px] [&_ul]:select-text">
            <p>
              Applied {report.applied} of {report.statements} statements
              {report.unchanged > 0 ? <>; {report.unchanged} already held in the model</> : null}
              {report.skipped_total > 0 ? <>; {report.skipped_total} left out</> : null}.
            </p>
            {report.conflicts.length > 0 ? (
              <>
                <p className="text-destructive">Applied although the model did not have the value the difference replaces:</p>
                <ul>
                  {report.conflicts.map((line, i) => (
                    <li key={i}>{line}</li>
                  ))}
                </ul>
              </>
            ) : null}
            {report.skipped.length > 0 ? (
              <>
                <p className={DIM}>Left out. Only values the model already has can be changed; objects and attributes are not added or removed.</p>
                <ul className={DIM}>
                  {report.skipped.map((line, i) => (
                    <li key={i}>{line}</li>
                  ))}
                  {report.skipped_total > report.skipped.length ? <li>and {report.skipped_total - report.skipped.length} more</li> : null}
                </ul>
              </>
            ) : null}
          </div>
        ) : null}
        {none ? <p className="mt-0.5 mb-1.5 text-muted-foreground">Nothing has been changed. Use the pen beside a value in an object's attribute list to edit it, or apply a difference model.</p> : null}
        {!asXml && structural > 0 ? (
          <>
            <h3 className={HEAD}>
              Objects
              <span className={DIM}> · {structural}</span>
            </h3>
            <table className={TABLE}>
              <tbody>
                {objects.map((row, i) => (
                  <tr key={i}>
                    <td className="w-[70px] text-muted-foreground">{row.kind}</td>
                    <td className="w-[30%]">
                      {row.r.res != null ? (
                        <a className={REF} onClick={() => (props.onGoTo(row.r.res!), props.onClose())} onContextMenu={(e) => (e.preventDefault(), popupMenu(rowMenu(row.r.label, null, () => (props.onGoTo(row.r.res!), props.onClose()))))}>
                          {row.r.label}
                        </a>
                      ) : (
                        <span className={GONE}>{row.r.label}</span>
                      )}
                      <span className={DIM}> {row.r.class}</span>
                    </td>
                    <td className={LITERAL}>
                      {row.r.values.map((v, j) => (
                        <div key={j}>
                          <span className={DIM}>{v.attribute} </span>
                          <span className={GONE}>{v.here ?? "not set"}</span>
                          <span className={DIM}> → </span>
                          {v.there ?? "taken out"}
                        </div>
                      ))}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            {structural > 500 ? <p className="mt-0.5 mb-1.5 text-muted-foreground">and {(structural - 500).toLocaleString()} more</p> : null}
          </>
        ) : null}
        {!asXml
          ? byFile().map((g, i) => (
              <div key={i}>
                <h3 className={HEAD}>
                  {g.file}
                  <span className={DIM}> · {g.items.length}</span>
                </h3>
                <table className={TABLE}>
                  <tbody>
                    {g.items.map((c) => (
                      <tr key={c.prop}>
                        <td className="w-[70px] text-muted-foreground" />
                        <td className="w-[30%]">
                          <a className={REF} onClick={() => (props.onGoTo(c.res), props.onClose())} onContextMenu={(e) => (e.preventDefault(), popupMenu(rowMenu(c.label, null, () => (props.onGoTo(c.res), props.onClose()))))}>
                            {c.label}
                          </a>
                          <span className={DIM}> {c.class}</span>
                        </td>
                        <td className="w-[24%]" title={c.iri}>
                          {c.attribute}
                        </td>
                        <td className={LITERAL}>
                          <span className={GONE}>{c.before === "" ? "(empty)" : c.before}</span>
                          <span className={DIM}> → </span>
                          {c.after === "" ? "(empty)" : c.after}
                        </td>
                        <td className="w-[76px] !pr-0 text-right text-xs whitespace-nowrap text-muted-foreground">
                          <Hint text="Back to the file's value">
                            <Button variant="outline" size="xs" disabled={busy} onClick={() => revert([c.prop])}>
                              Revert
                            </Button>
                          </Hint>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ))
          : null}
        {asXml
          ? files.map((f) => (
              <div key={f.name}>
                <h3 className={HEAD}>
                  {f.name}
                  <span className={DIM}> · for {f.source}</span>
                </h3>
                <Xml text={f.text} />
              </div>
            ))
          : null}
      </DialogBody>
    </Dialog>
  );
}
